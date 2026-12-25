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
// PNG encoder (8/16-bit sRGB) with EXIF and XMP sidecar metadata.

use std::path::Path;

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};

use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::encoders::metadata;
use crate::pipeline::{LinearImage, to_output_u8_dithered, to_output_u16};
use crate::{ExportMetadata, PhysicalResolutionDpi};
use crate::{RenderError, Result};

pub fn encode_8bit(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) =
        encode_8bit_to_vec(image, profile, export_metadata, resolution_dpi)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    // Fold the file write into codec_write_us: same aggregation the encoder
    // reported before the RAM-sink split, so product logs stay comparable.
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink: the encoded bytes are returned instead of written, so
/// a benchmark runner can time codec and physical I/O separately.
pub fn encode_8bit_to_vec(
    image: &LinearImage,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let mut encoded = Vec::new();
    let mut encoder =
        PngEncoder::new_with_quality(&mut encoded, CompressionType::Fast, FilterType::Adaptive);
    if let Some(exif) = metadata::exif_payload(export_metadata) {
        encoder
            .set_exif_metadata(exif)
            .map_err(|e| RenderError::Encode(format!("png exif: {e}")))?;
    }
    // sRGB stays untagged; wider profiles embed an iCCP chunk so colour-managed
    // viewers read the gamut correctly.
    if !profile.is_srgb() {
        encoder
            .set_icc_profile(metadata::export_icc(Some(profile), export_metadata).into_owned())
            .map_err(|e| RenderError::Encode(format!("png icc: {e}")))?;
    }
    encoder
        .write_image(
            buffer.as_raw(),
            buffer.width(),
            buffer.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| RenderError::Encode(format!("png: {e}")))?;
    let encoded =
        metadata::inject_png_xmp(encoded, metadata::xmp_packet(export_metadata).as_deref())?;
    let encoded = metadata::inject_png_physical_resolution(encoded, resolution_dpi)?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

pub fn encode_16bit(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) =
        encode_16bit_to_vec(image, profile, export_metadata, resolution_dpi)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink, 16-bit sibling of [`encode_8bit_to_vec`].
pub fn encode_16bit_to_vec(
    image: &LinearImage,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u16(image, profile);
    // `write_image` takes native-endian samples and writes them big-endian.
    let bytes: Vec<u8> = buffer
        .as_raw()
        .iter()
        .flat_map(|v| v.to_ne_bytes())
        .collect();
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let mut encoded = Vec::new();
    let mut encoder =
        PngEncoder::new_with_quality(&mut encoded, CompressionType::Fast, FilterType::Adaptive);
    if let Some(exif) = metadata::exif_payload(export_metadata) {
        encoder
            .set_exif_metadata(exif)
            .map_err(|e| RenderError::Encode(format!("png16 exif: {e}")))?;
    }
    if !profile.is_srgb() {
        encoder
            .set_icc_profile(metadata::export_icc(Some(profile), export_metadata).into_owned())
            .map_err(|e| RenderError::Encode(format!("png16 icc: {e}")))?;
    }
    encoder
        .write_image(
            &bytes,
            buffer.width(),
            buffer.height(),
            image::ExtendedColorType::Rgb16,
        )
        .map_err(|e| RenderError::Encode(format!("png16: {e}")))?;
    let encoded =
        metadata::inject_png_xmp(encoded, metadata::xmp_packet(export_metadata).as_deref())?;
    let encoded = metadata::inject_png_physical_resolution(encoded, resolution_dpi)?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}
