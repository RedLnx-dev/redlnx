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
// (libwebp, quality 0..=100).
//
// Only lossless can carry an ICC (`WebPEncoder::set_icc_profile`): `webp`
// 0.3.1 returns a bare VP8 bitstream with no WebPMux/ICCP API. So
// `encoders::encode` refuses a non-sRGB output profile on lossy WebP rather
// than writing untagged wide gamut.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use image::ImageEncoder;
use image::codecs::webp::WebPEncoder;

use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::pipeline::{LinearImage, to_output_u8_dithered};
use crate::{RenderError, Result};

pub fn encode_lossless(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
) -> Result<EncodeTimings> {
    let file = File::create(output_path)?;
    let writer = BufWriter::new(file);
    encode_lossless_into(image, writer, profile)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports stream to file in [`encode_lossless`].
pub fn encode_lossless_to_vec(
    image: &LinearImage,
    profile: OutputProfile,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let mut sink = Vec::new();
    let timings = encode_lossless_into(image, &mut sink, profile)?;
    Ok((sink, timings))
}

fn encode_lossless_into<W: Write>(
    image: &LinearImage,
    sink: W,
    profile: OutputProfile,
) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let mut encoder = WebPEncoder::new_lossless(sink);
    if !profile.is_srgb() {
        encoder
            .set_icc_profile(crate::icc::icc_bytes(profile).into_owned())
            .map_err(|e| RenderError::Encode(format!("webp icc: {e}")))?;
    }
    encoder
        .write_image(
            buffer.as_raw(),
            buffer.width(),
            buffer.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| RenderError::Encode(format!("webp lossless: {e}")))?;
    Ok(EncodeTimings {
        convert_quantize_us,
        codec_write_us: started.elapsed().as_micros() as u64,
        dispatch_overhead_us: 0,
    })
}

pub fn encode_lossy(image: &LinearImage, output_path: &Path, quality: u8) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, OutputProfile::Srgb);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let memory = encode_lossy_rgb(&buffer, quality)?;
    let mut file = File::create(output_path)?;
    file.write_all(&memory)
        .map_err(|e| RenderError::Encode(format!("webp lossy: {e}")))?;
    Ok(EncodeTimings {
        convert_quantize_us,
        codec_write_us: started.elapsed().as_micros() as u64,
        dispatch_overhead_us: 0,
    })
}

/// Audit-only RAM sink, lossy sibling of [`encode_lossless_to_vec`]. The byte
/// copy out of the libwebp-owned buffer happens after the codec timer stops.
pub fn encode_lossy_to_vec(image: &LinearImage, quality: u8) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, OutputProfile::Srgb);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let memory = encode_lossy_rgb(&buffer, quality)?;
    let codec_write_us = started.elapsed().as_micros() as u64;
    Ok((
        memory.to_vec(),
        EncodeTimings {
            convert_quantize_us,
            codec_write_us,
            dispatch_overhead_us: 0,
        },
    ))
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
