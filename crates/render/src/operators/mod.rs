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
// Render pipeline operators, in two layouts: flat files at this level, and
// one subfolder per develop panel. New ports go in the panel subfolders.

use std::borrow::Cow;

use redlnx_core::RawLinearFrame;

// -- Panel subfolders --
pub mod basic;
pub mod colour;
pub mod curve;
pub mod dcp;
pub mod detail;
pub mod effect;
pub mod geometry;
pub mod pipeline_core;
#[path = "retouch/spot_retouch.rs"]
pub mod retouch;

// -- 3D LUT cubes: look LUTs applied by the render, and the chain bake. See
// lut3d/mod.rs.
pub mod lut3d;

// -- Flat operators --
//
// `lens` is the only implementation of manual lens vignette.
pub mod ai_denoise;
pub mod ai_denoise_bayer;
#[cfg(feature = "ai-denoise")]
pub(crate) mod ai_denoise_provider;
pub(crate) mod crop_rect;
pub mod demosaic;
pub mod demosaic_bayer_dual;
pub mod demosaic_bayer_rcd;
pub mod demosaic_bayer_vng;
pub mod demosaic_dual;
pub mod demosaic_xtrans_dt;
pub mod film_looks;
pub mod film_simulation;
pub mod highlights;
pub mod hotpixels;
pub mod lens;
pub mod lens_blur;
pub mod masks;
pub mod masks_brush;
pub mod masks_combined;
pub mod masks_depth;
pub mod masks_edge;
pub(crate) mod masks_geometry;
pub mod masks_local_ops;
pub mod masks_range;
pub mod masks_refinement;
#[cfg(test)]
mod masks_refinement_goldens;
#[cfg(test)]
mod masks_refinement_tests;
pub mod masks_semantic;
pub mod orientation;
pub mod output_sharpen;

/// A pre-demosaic CFA mutator (highlight reconstruction,
/// [`highlights::would_mutate`]) is active, so the frame must be cloned before
/// the seam; otherwise the demosaic borrows the caller's frame. Shared by the
/// export (`pipeline::render_core`) and preview
/// (`preview::prepare_preview_base_hl`) prologues.
pub(crate) fn pre_demosaic_needs_owned(mode: highlights::HlReconMode) -> bool {
    highlights::would_mutate(mode)
}

pub(crate) fn apply_hotpixels_copy_on_write(frame: &mut Cow<'_, RawLinearFrame>) -> usize {
    let fixes = hotpixels::detect(frame.as_ref());
    let count = fixes.len();
    if !fixes.is_empty() {
        hotpixels::apply_fixes(frame.to_mut(), &fixes);
    }
    count
}
