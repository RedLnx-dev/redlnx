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
// JPEG encoder. Quality 1..=100 is the `image` crate's libjpeg-style scale. The
// output profile's ICC is embedded (sRGB: the bundled static asset; wider
// profiles: the generated matrix profile from `crate::icc`).

use std::path::Path;

use crate::Result;
use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::encoders::metadata;
use crate::pipeline::{LinearImage, to_output_u8_dithered};
use crate::{ExportMetadata, PhysicalResolutionDpi};

pub fn encode(
    image: &LinearImage,
    output_path: &Path,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<EncodeTimings> {
    let (encoded, mut timings) =
        encode_to_vec(image, quality, profile, export_metadata, resolution_dpi)?;
    let started = std::time::Instant::now();
    std::fs::write(output_path, encoded)?;
    // Fold the file write into codec_write_us: same aggregation the encoder
    // reported before the RAM-sink split, so product logs stay comparable.
    timings.codec_write_us += started.elapsed().as_micros() as u64;
    Ok(timings)
}

/// Audit-only RAM sink: the encoded bytes are returned instead of written, so
/// a benchmark runner can time codec and physical I/O separately.
pub fn encode_to_vec(
    image: &LinearImage,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let encoded = super::jpeg_bands::encode(
        buffer.as_raw(),
        buffer.width(),
        buffer.height(),
        quality.clamp(1, 100),
        &crate::icc::icc_bytes(profile),
        metadata::exif_payload(export_metadata),
        resolution_dpi,
    )?;
    let encoded =
        metadata::inject_jpeg_xmp(encoded, metadata::xmp_packet(export_metadata).as_deref());
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

/// Highest-quality JPEG fitting within `max_bytes`, dithering and building
/// metadata once across the binary search.
pub fn encode_to_vec_fitting(
    image: &LinearImage,
    max_bytes: u64,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let icc = crate::icc::icc_bytes(profile);
    let exif = metadata::exif_payload(export_metadata);
    let xmp = metadata::xmp_packet(export_metadata);
    let encoded = super::fit_quality(max_bytes, |quality| {
        let jpeg = super::jpeg_bands::encode(
            buffer.as_raw(),
            buffer.width(),
            buffer.height(),
            quality,
            &icc,
            exif.clone(),
            resolution_dpi,
        )?;
        Ok(metadata::inject_jpeg_xmp(jpeg, xmp.as_deref()))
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
