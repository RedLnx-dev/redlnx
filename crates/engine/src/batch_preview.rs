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

//! WYSIWYG sample render: the adjustments `commit_batch` writes, translated at
//! the render boundary by the same seam, through the direct render pipeline
//! (`redlnx_render::render_with`; no RenderSession for a one-shot sample). A
//! pre-commit sample and a post-commit render of the same photo must match:
//! byte-identical on the CPU path.
//!
//! Read-only towards the library: no XMP, journal or store writes. The only
//! output is a viewer-tier sample JPEG at a caller-owned cache/temp path,
//! never next to the RAWs.

use std::path::Path;

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;

use crate::lr_seam::{SeamVersion, translate_for_render};

/// Sample tier: viewer size, never export size or full-res.
pub const SAMPLE_MAX_DIM: u32 = redlnx_core::previews::DEFAULT_VIEWER_MAX_DIM;

const SAMPLE_JPEG_QUALITY: u8 = 85;

/// The only sample render path, so pre- and post-commit samples share it:
/// crs-grammar adjustments → seam translation → direct pipeline render at the
/// sample tier → JPEG with empty metadata (comparisons stay about pixels).
/// `post_luts` carries a camera look resolved from the profile (a monochrome
/// film profile is a LUT, not a slider), so the sample shows what the export
/// writes.
pub fn render_sample_to_file(
    frame: &RawLinearFrame,
    exif_orientation: Option<u16>,
    adjustments: &DevelopSettings,
    seam: SeamVersion,
    post_luts: &[redlnx_render::PostLut],
    out_path: &Path,
) -> Result<(), String> {
    let (view, _) = translate_for_render(adjustments, seam);
    let ctx = redlnx_render::RenderContext {
        exif_orientation,
        max_dimension: Some(SAMPLE_MAX_DIM),
        ..Default::default()
    };
    let image = redlnx_render::render_with_profile_luts(
        frame,
        &view,
        &ctx,
        redlnx_render::color::OutputProfile::Srgb,
        post_luts,
    )
    .map_err(|error| format!("sample render failed: {error}"))?;
    let options = redlnx_render::RenderOptions {
        quality: SAMPLE_JPEG_QUALITY,
        metadata: Some(redlnx_render::ExportMetadata::default()),
        ..Default::default()
    };
    redlnx_render::encoders::encode(&image, out_path, &options)
        .map_err(|error| format!("sample encode failed: {error}"))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build adjustments field-by-field
#[path = "batch_preview_tests.rs"]
mod tests;
