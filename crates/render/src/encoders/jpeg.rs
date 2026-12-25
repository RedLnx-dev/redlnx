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
// JPEG encoder on libjpeg-turbo (`turbojpeg`). High-quality uncapped exports
// (quality >= 80) preserve 4:4:4 chroma and encode in parallel bands; low
// quality (< 80) and size-capped exports (`max_file_size_bytes`) use 4:2:0
// with optimal Huffman tables for higher visual quality per byte. The output
// profile's ICC is embedded (compact ~1 KB v2 matrix profile for sRGB;
// generated matrix profile for wider profiles).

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

/// Below this uncapped quality, switch from 4:4:4 to 4:2:0 + optimal Huffman so
/// low-bitrate web exports keep luma detail instead of starving it for chroma.
const FULL_CHROMA_MIN_QUALITY: u8 = 80;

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
    let quality = quality.clamp(1, 100);
    let (subsamp, optimize) = if quality >= FULL_CHROMA_MIN_QUALITY {
        (turbojpeg::Subsamp::None, false)
    } else {
        (turbojpeg::Subsamp::Sub2x2, true)
    };
    let icc = metadata::export_icc(Some(profile), export_metadata);
    let exif = metadata::exif_payload(export_metadata);
    let encoded = super::jpeg_bands::encode(
        buffer.as_raw(),
        buffer.width(),
        buffer.height(),
        &super::jpeg_bands::JpegOptions {
            quality,
            subsamp,
            optimize,
            icc: &icc,
            exif: exif.as_deref(),
            resolution_dpi,
        },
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
/// metadata once across the binary search. Uses 4:2:0 + optimal Huffman tables
/// across the search for smooth monotonicity and minimal blocking at web caps.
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
    let icc = metadata::export_icc(Some(profile), export_metadata);
    let exif = metadata::exif_payload(export_metadata);
    let xmp = metadata::xmp_packet(export_metadata);
    let encoded = super::fit_quality(max_bytes, |quality| {
        let jpeg = super::jpeg_bands::encode(
            buffer.as_raw(),
            buffer.width(),
            buffer.height(),
            &super::jpeg_bands::JpegOptions {
                quality,
                subsamp: turbojpeg::Subsamp::Sub2x2,
                optimize: true,
                icc: &icc,
                exif: exif.as_deref(),
                resolution_dpi,
            },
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
