// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// SPDX-License-Identifier: AGPL-3.0-only
//
// JPEG XL encoder (pure Rust, lossy). Pixels enter as linear floats in the
// output profile; the encoder maps them to XYB using the header's colour
// encoding and decoders render back to that profile. EXIF and XMP ride in the
// container.

use std::path::Path;

use jxl_encoder::{
    CIExy, ColorEncoding, CustomPrimaries, LossyConfig, PixelLayout, Primaries, TransferFunction,
};

use crate::color::OutputProfile;
use crate::encoders::{EncodeTimings, metadata};
use crate::pipeline::LinearImage;
use crate::{ExportMetadata, RenderError, Result};

pub fn encode(
    image: &LinearImage,
    output_path: &Path,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) = encode_to_vec(image, quality, profile, export_metadata)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports write the file in [`encode`].
pub fn encode_to_vec(
    image: &LinearImage,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    // The export quality is on JPEG's scale; the encoder's calibration maps it
    // to the JPEG XL quality of the same SSIMULACRA2.
    let distance =
        jxl_encoder::quality_to_distance(jxl_encoder::calibrated_jxl_quality(f32::from(quality)));
    let config = LossyConfig::new(distance).with_threads(0);
    let codestream = config
        .encode_request(image.width, image.height, PixelLayout::RgbLinearF32)
        .with_color_encoding(header_encoding(profile))
        .encode(bytemuck::cast_slice(&image.pixels))
        .map_err(|e| RenderError::Encode(format!("jxl: {e}")))?;
    let encoded = container(
        codestream,
        metadata::exif_payload(export_metadata).as_deref(),
        metadata::xmp_packet(export_metadata).as_deref(),
    );
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us: 0,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

/// Highest-quality JPEG XL fitting within `max_bytes`, building colour and
/// metadata once across the binary search.
pub fn encode_to_vec_fitting(
    image: &LinearImage,
    max_bytes: u64,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let exif = metadata::exif_payload(export_metadata);
    let xmp = metadata::xmp_packet(export_metadata);
    let pixels: &[u8] = bytemuck::cast_slice(&image.pixels);
    let encoded = super::fit_quality(max_bytes, |quality| {
        let distance = jxl_encoder::quality_to_distance(jxl_encoder::calibrated_jxl_quality(
            f32::from(quality),
        ));
        let codestream = LossyConfig::new(distance)
            .with_threads(0)
            .encode_request(image.width, image.height, PixelLayout::RgbLinearF32)
            .with_color_encoding(header_encoding(profile))
            .encode(pixels)
            .map_err(|e| RenderError::Encode(format!("jxl: {e}")))?;
        Ok(container(codestream, exif.as_deref(), xmp.as_deref()))
    })?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us: 0,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

/// The container with EXIF and XMP ahead of the codestream: the reference
/// decoder refuses a file whose metadata boxes follow it. Without either, the
/// bare codestream.
fn container(codestream: Vec<u8>, exif: Option<&[u8]>, xmp: Option<&[u8]>) -> Vec<u8> {
    if exif.is_none() && xmp.is_none() {
        return codestream;
    }
    let mut file = vec![
        0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
    ];
    file.extend(bmff_box(*b"ftyp", b"jxl \0\0\0\0jxl "));
    if let Some(exif) = exif {
        // The box opens with the offset of the TIFF header inside it.
        file.extend(bmff_box(*b"Exif", &[&[0_u8; 4], exif].concat()));
    }
    if let Some(xmp) = xmp {
        file.extend(bmff_box(*b"xml ", xmp));
    }
    file.extend(bmff_box(*b"jxlc", &codestream));
    file
}

fn bmff_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&kind);
    out.extend_from_slice(body);
    out
}

/// The output profile as a JPEG XL colour encoding, so no ICC is needed.
fn header_encoding(profile: OutputProfile) -> ColorEncoding {
    match profile {
        OutputProfile::Srgb => ColorEncoding::srgb(),
        OutputProfile::DisplayP3 => ColorEncoding::display_p3(),
        OutputProfile::Rec2020 => ColorEncoding {
            primaries: Primaries::Bt2100,
            transfer_function: TransferFunction::Bt709,
            ..ColorEncoding::srgb()
        },
        OutputProfile::AdobeRgb => ColorEncoding {
            // opRGB's gamma, 563/256, as the encoding exponent.
            gamma: Some(256.0 / 563.0),
            ..ColorEncoding::with_custom_primaries(custom_primaries(profile))
        },
        OutputProfile::ProPhoto => ColorEncoding {
            gamma: Some(1.0 / 1.8),
            ..ColorEncoding::with_custom_white_point_and_primaries(
                CIExy::new(0.3457, 0.3585),
                custom_primaries(profile),
            )
        },
    }
}

fn custom_primaries(profile: OutputProfile) -> CustomPrimaries {
    let xy = |[x, y]: [f32; 2]| CIExy::new(f64::from(x), f64::from(y));
    let [red, green, blue] = profile.primaries_xy();
    CustomPrimaries {
        red: xy(red),
        green: xy(green),
        blue: xy(blue),
    }
}
