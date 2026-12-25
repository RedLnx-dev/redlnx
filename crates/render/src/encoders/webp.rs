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
// WebP encoder. Lossless on image-rs (pure Rust); lossy via the `webp` crate
// (libwebp, quality 0..=100). Both return a simple-format file, put in the
// extended container to carry the ICC profile, EXIF and XMP
// (`metadata::webp_container`).

use std::path::Path;

use image::ImageEncoder;
use image::codecs::webp::WebPEncoder;

use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::encoders::metadata;
use crate::pipeline::{LinearImage, to_output_u8_dithered};
use crate::{ExportMetadata, RenderError, Result};

pub fn encode_lossless(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) = encode_lossless_to_vec(image, profile, export_metadata)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports write the file in [`encode_lossless`].
pub fn encode_lossless_to_vec(
    image: &LinearImage,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let mut simple = Vec::new();
    WebPEncoder::new_lossless(&mut simple)
        .write_image(
            buffer.as_raw(),
            buffer.width(),
            buffer.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| RenderError::Encode(format!("webp lossless: {e}")))?;
    let encoded = with_metadata(simple, &buffer, profile, export_metadata)?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

pub fn encode_lossy(
    image: &LinearImage,
    output_path: &Path,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) = encode_lossy_to_vec(image, quality, profile, export_metadata)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink, lossy sibling of [`encode_lossless_to_vec`].
pub fn encode_lossy_to_vec(
    image: &LinearImage,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let simple = encode_lossy_rgb(&buffer, quality)?.to_vec();
    let encoded = with_metadata(simple, &buffer, profile, export_metadata)?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

/// Highest-quality lossy WebP fitting within `max_bytes`, dithering and
/// building metadata payloads once across the binary search.
pub fn encode_lossy_to_vec_fitting(
    image: &LinearImage,
    max_bytes: u64,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let icc = (!profile.is_srgb()).then(|| metadata::export_icc(Some(profile), export_metadata));
    let exif = metadata::exif_payload(export_metadata);
    let xmp = metadata::xmp_packet(export_metadata);
    let encoded = super::fit_quality(max_bytes, |quality| {
        let simple = encode_lossy_rgb(&buffer, quality)?.to_vec();
        metadata::webp_container(
            simple,
            buffer.width(),
            buffer.height(),
            icc.as_deref(),
            exif.as_deref(),
            xmp.as_deref(),
        )
    })?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

/// sRGB stays untagged, as in PNG; wider profiles carry their ICC.
fn with_metadata(
    simple: Vec<u8>,
    buffer: &image::RgbImage,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<Vec<u8>> {
    let icc = (!profile.is_srgb()).then(|| metadata::export_icc(Some(profile), export_metadata));
    metadata::webp_container(
        simple,
        buffer.width(),
        buffer.height(),
        icc.as_deref(),
        metadata::exif_payload(export_metadata).as_deref(),
        metadata::xmp_packet(export_metadata).as_deref(),
    )
}

/// libwebp's default method 4 spends most of a 40 MP encode in its sequential
/// RD token loop; method 2 skips it, 2-7x faster. Measured on three 40 MP
/// photos at quality 40-95: within 1.1 SSIMULACRA2 on 100% crops and +1.8% size.
/// At 100 method 2 doubles the file, so method 4 stays there.
fn lossy_method(quality: u8) -> i32 {
    if quality == 100 { 4 } else { 2 }
}

fn encode_lossy_rgb(buffer: &image::RgbImage, quality: u8) -> Result<webp::WebPMemory> {
    let quality = quality.clamp(1, 100);
    let mut config = webp::WebPConfig::new()
        .map_err(|_| RenderError::Encode("webp lossy: config init".into()))?;
    config.quality = f32::from(quality);
    config.method = lossy_method(quality);
    webp::Encoder::from_rgb(buffer.as_raw(), buffer.width(), buffer.height())
        .encode_advanced(&config)
        .map_err(|e| RenderError::Encode(format!("webp lossy: {e:?}")))
}
