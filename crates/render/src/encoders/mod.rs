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
pub mod metadata;
pub mod png;
pub mod tiff;
pub mod webp;

use std::path::Path;

use crate::pipeline::LinearImage;
use crate::{OutputFormat, RenderOptions, Result};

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

/// A non-sRGB output must be ICC-tagged or colour-managed apps read it as sRGB.
/// Only JPEG, PNG, lossless WebP and TIFF can embed one; the rest are refused.
/// Tiff32Float is always self-tagged scene-linear Rec.2020, so exempt.
fn check_profile_supported(options: &RenderOptions) -> Result<()> {
    let profile = options.output_profile;
    if !profile.is_srgb()
        && !matches!(
            options.format,
            OutputFormat::Jpeg
                | OutputFormat::Png
                | OutputFormat::Png16
                | OutputFormat::WebpLossless
                | OutputFormat::Tiff16
                | OutputFormat::Tiff32Float
        )
    {
        return Err(crate::RenderError::Encode(format!(
            "output profile '{}' can only be exported to JPEG, PNG, PNG16, TIFF or \
             lossless WebP (no ICC embedding for {:?} yet)",
            profile.token(),
            options.format
        )));
    }
    Ok(())
}

pub fn encode(
    image: &LinearImage,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    let profile = options.output_profile;
    check_profile_supported(options)?;
    let mut timings = match options.format {
        OutputFormat::Jpeg => jpeg::encode(
            image,
            output_path,
            options.quality,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Webp => webp::encode_lossy(image, output_path, options.quality),
        OutputFormat::WebpLossless => webp::encode_lossless(image, output_path, profile),
        OutputFormat::Avif => avif::encode(image, output_path, options.quality),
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
    check_profile_supported(options)?;
    let (bytes, mut timings) = match options.format {
        OutputFormat::Jpeg => jpeg::encode_to_vec(
            image,
            options.quality,
            profile,
            options.metadata.as_ref(),
            options.resolution_dpi,
        ),
        OutputFormat::Webp => webp::encode_lossy_to_vec(image, options.quality),
        OutputFormat::WebpLossless => webp::encode_lossless_to_vec(image, profile),
        OutputFormat::Avif => avif::encode_to_vec(image, options.quality),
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
    }?;
    timings.dispatch_overhead_us =
        (started.elapsed().as_micros() as u64).saturating_sub(timings.measured_us());
    Ok((bytes, timings))
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
