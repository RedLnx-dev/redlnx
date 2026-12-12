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
// Encoder dispatch: pick the right codec for the requested OutputFormat
// and stream the rendered LinearImage to disk.

pub mod avif;
pub mod jpeg;
mod jpeg_bands;
pub mod jxl;
pub mod metadata;
pub mod png;
pub mod tiff;
pub mod webp;

use std::path::Path;

use crate::pipeline::LinearImage;
use crate::{BYTES_PER_KB, OutputFormat, RenderError, RenderOptions, Result};

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct EncodeTimings {
    pub convert_quantize_us: u64,
    pub codec_write_us: u64,
    pub dispatch_overhead_us: u64,
}

impl EncodeTimings {
    pub fn measured_us(self) -> u64 {
        self.convert_quantize_us
            .saturating_add(self.codec_write_us)
            .saturating_add(self.dispatch_overhead_us)
    }
}

pub fn encode(
    image: &LinearImage,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<EncodeTimings> {
    if options.max_file_size_bytes.is_some_and(|limit| limit > 0)
        && options.format.supports_quality()
    {
        let started = std::time::Instant::now();
        let (encoded, mut timings) = encode_to_memory(image, options)?;
        let write_started = std::time::Instant::now();
        std::fs::write(output_path, encoded)?;
        timings.codec_write_us += write_started.elapsed().as_micros() as u64;
        timings.dispatch_overhead_us =
            (started.elapsed().as_micros() as u64).saturating_sub(timings.measured_us());
        return Ok(timings);
    }
    let started = std::time::Instant::now();
    let profile = options.output_profile;
    let mut timings = match options.format {
        OutputFormat::Jpeg => jpeg::encode(
            image,
            output_path,
            options.quality,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Webp => webp::encode_lossy(
            image,
            output_path,
            options.quality,
            profile,
            options.metadata.as_ref(),
        ),
        OutputFormat::WebpLossless => {
            webp::encode_lossless(image, output_path, profile, options.metadata.as_ref())
        }
        OutputFormat::Avif => avif::encode(
            image,
            output_path,
            options.quality,
            profile,
            options.metadata.as_ref(),
        ),
        OutputFormat::Jxl => jxl::encode(
            image,
            output_path,
            options.quality,
            profile,
            options.metadata.as_ref(),
        ),
        OutputFormat::Png => png::encode_8bit(
            image,
            output_path,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Png16 => png::encode_16bit(
            image,
            output_path,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Tiff16 => tiff::encode_16bit(
            image,
            output_path,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Tiff32Float => tiff::encode_32bit_float(
            image,
            output_path,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
    }?;
    timings.dispatch_overhead_us =
        (started.elapsed().as_micros() as u64).saturating_sub(timings.measured_us());
    Ok(timings)
}

/// Audit-only RAM sink: encode into memory so a benchmark times the codec apart
/// from the file write. Product exports use the file sinks in [`encode`].
pub fn encode_to_memory(
    image: &LinearImage,
    options: &RenderOptions,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let started = std::time::Instant::now();
    let profile = options.output_profile;
    let max_bytes = options
        .max_file_size_bytes
        .filter(|&limit| limit > 0 && options.format.supports_quality());
    let (bytes, mut timings) = if let Some(limit) = max_bytes {
        match options.format {
            OutputFormat::Jpeg => jpeg::encode_to_vec_fitting(
                image,
                limit,
                profile,
                options.metadata.as_ref(),
                options.resolution_dpi,
            ),
            OutputFormat::Webp => {
                webp::encode_lossy_to_vec_fitting(image, limit, profile, options.metadata.as_ref())
            }
            OutputFormat::Avif => {
                avif::encode_to_vec_fitting(image, limit, profile, options.metadata.as_ref())
            }
            OutputFormat::Jxl => {
                jxl::encode_to_vec_fitting(image, limit, profile, options.metadata.as_ref())
            }
            _ => unreachable!("checked supports_quality"),
        }
    } else {
        match options.format {
            OutputFormat::Jpeg => jpeg::encode_to_vec(
                image,
                options.quality,
                profile,
                options.metadata.as_ref(),
                options.resolution_dpi,
            ),
            OutputFormat::Webp => webp::encode_lossy_to_vec(
                image,
                options.quality,
                profile,
                options.metadata.as_ref(),
            ),
            OutputFormat::WebpLossless => {
                webp::encode_lossless_to_vec(image, profile, options.metadata.as_ref())
            }
            OutputFormat::Avif => {
                avif::encode_to_vec(image, options.quality, profile, options.metadata.as_ref())
            }
            OutputFormat::Jxl => {
                jxl::encode_to_vec(image, options.quality, profile, options.metadata.as_ref())
            }
            OutputFormat::Png => png::encode_8bit_to_vec(
                image,
                profile,
                options.metadata.as_ref(),
                options.resolution_dpi,
            ),
            OutputFormat::Png16 => png::encode_16bit_to_vec(
                image,
                profile,
                options.metadata.as_ref(),
                options.resolution_dpi,
            ),
            OutputFormat::Tiff16 => tiff::encode_16bit_audit_to_memory(
                image,
                profile,
                options.metadata.as_ref(),
                options.resolution_dpi,
                tiff::DEFAULT_TIFF_COMPRESSION,
            ),
            OutputFormat::Tiff32Float => tiff::encode_32bit_float_audit_to_memory(
                image,
                options.metadata.as_ref(),
                options.resolution_dpi,
                tiff::DEFAULT_TIFF_COMPRESSION,
            ),
        }
    }?;
    timings.dispatch_overhead_us =
        (started.elapsed().as_micros() as u64).saturating_sub(timings.measured_us());
    Ok((bytes, timings))
}

/// Binary-search the highest quality in `1..=100` whose complete encoded bytes
/// (including container, ICC, EXIF and XMP) fit within `max_bytes`.
pub(super) fn fit_quality(
    max_bytes: u64,
    mut encode_at: impl FnMut(u8) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let cancel = crate::export_cancel::current();
    let check_cancel = || {
        if crate::export_cancel::raised(&cancel) {
            Err(crate::export_cancel::error())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    let top = encode_at(100)?;
    if top.len() as u64 <= max_bytes {
        return Ok(top);
    }
    let mut lo: u8 = 1;
    let mut hi: u8 = 99;
    let mut best: Option<Vec<u8>> = None;
    let mut smallest = top.len() as u64;
    while lo <= hi {
        check_cancel()?;
        let mid = lo + (hi - lo) / 2;
        let candidate = encode_at(mid)?;
        let size = candidate.len() as u64;
        smallest = smallest.min(size);
        if size <= max_bytes {
            best = Some(candidate);
            lo = mid + 1;
        } else {
            if mid == 1 {
                break;
            }
            hi = mid - 1;
        }
    }
    best.ok_or_else(|| {
        RenderError::Encode(format!(
            "cannot fit within {} KB even at lowest quality (minimum was {} KB)",
            max_bytes.div_ceil(BYTES_PER_KB),
            smallest.div_ceil(BYTES_PER_KB),
        ))
    })
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
