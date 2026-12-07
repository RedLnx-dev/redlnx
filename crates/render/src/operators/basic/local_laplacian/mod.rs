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

// SPDX-License-Identifier: GPL-3.0-or-later
//
// Fast luma-only local contrast for scene-linear RAW pipelines.
//
// This is a Rust adaptation of the local-laplacian path used by darktable's
// "local contrast" module (common/locallaplacian.c + iop/bilat.c). The original
// files are GPL-3.0+, so this port keeps the same license requirement. The port
// is validated bit-faithfully against darktable's scalar code.
//
// Differences from the darktable C implementation:
// - input/output are a single f32 luma plane, not Lab/RGB/RGBA;
// - no Lab L* 0..100 scaling;
// - intended for D65 / Rec.2020 scene-linear luma;
// - optional log working domain, useful for RAW/HDR scene-linear values;
// - scratch buffers are reusable through LocalContrastLuma;
// - pyramid radius is capped by default to keep memory and runtime bounded.

mod api;
mod boundary;
mod curve;
mod domain;
mod params;
mod process;
mod pyramid;
mod util;

pub use api::{estimated_scratch_bytes, process_luma};
pub use domain::WorkingDomain;
pub use params::{LocalContrastError, LocalContrastParams, REC2020_D65_LUMA, rec2020_luma};
pub use process::LocalContrastLuma;

/// Maximum number of Gaussian/Laplacian pyramid levels.
const MAX_LEVELS: usize = 30;
/// Number of segments for the piecewise-linear gamma interpolation.
pub(crate) const NUM_GAMMA: usize = 6;
/// Evenly-sampled brightness pivots `(k + 0.5) / num_gamma`, matching darktable.
pub(crate) const GAMMA: [f32; NUM_GAMMA] = [
    0.5 / NUM_GAMMA as f32,
    1.5 / NUM_GAMMA as f32,
    2.5 / NUM_GAMMA as f32,
    3.5 / NUM_GAMMA as f32,
    4.5 / NUM_GAMMA as f32,
    5.5 / NUM_GAMMA as f32,
];

#[derive(Clone, Debug)]
pub(crate) struct ResolvedPlan {
    pub params: LocalContrastParams,
    pub max_support: usize,
    pub widths: Vec<usize>,
    pub heights: Vec<usize>,
}

pub(crate) fn resolve_plan(
    width: usize,
    height: usize,
    params: LocalContrastParams,
) -> Result<Option<ResolvedPlan>, LocalContrastError> {
    let _ = util::checked_len(width, height)?;
    if width <= 1 || height <= 1 {
        return Ok(None);
    }
    let params = params.sanitized();
    let (last_level, max_support) = pyramid::choose_last_level(width, height, params);
    if last_level == 0 {
        return Ok(None);
    }
    let padded_w = width
        .checked_add(max_support)
        .and_then(|value| value.checked_add(max_support))
        .ok_or(LocalContrastError::DimensionsOverflow)?;
    let padded_h = height
        .checked_add(max_support)
        .and_then(|value| value.checked_add(max_support))
        .ok_or(LocalContrastError::DimensionsOverflow)?;
    let mut widths = Vec::with_capacity(last_level + 1);
    let mut heights = Vec::with_capacity(last_level + 1);
    for level in 0..=last_level {
        widths.push(util::downsampled_size(padded_w, level));
        heights.push(util::downsampled_size(padded_h, level));
    }
    Ok(Some(ResolvedPlan {
        params,
        max_support,
        widths,
        heights,
    }))
}
