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
//! Small numeric + size helpers shared across the local-laplacian modules.

use super::LocalContrastError;

#[inline(always)]
pub(super) fn finite_nonnegative(x: f32) -> f32 {
    if x.is_finite() { x.max(0.0) } else { 0.0 }
}

#[inline(always)]
pub(super) fn finite_or(x: f32, fallback: f32) -> f32 {
    if x.is_finite() { x } else { fallback }
}

#[inline(always)]
pub(super) fn sane_positive(x: f32) -> f32 {
    finite_or(x, 1.0).max(1.0e-12)
}

#[inline(always)]
// manual min/max chain preserves f32 NaN semantics (clamp differs on NaN)
#[allow(clippy::manual_clamp)]
pub(super) fn clamp01(x: f32) -> f32 {
    if x.is_finite() {
        x.max(0.0).min(1.0)
    } else {
        0.0
    }
}

#[inline]
pub(super) fn checked_len(width: usize, height: usize) -> Result<usize, LocalContrastError> {
    if width == 0 || height == 0 {
        return Err(LocalContrastError::InvalidDimensions);
    }
    width
        .checked_mul(height)
        .ok_or(LocalContrastError::DimensionsOverflow)
}

#[inline]
pub(super) fn floor_log2_usize(x: usize) -> usize {
    (usize::BITS as usize - 1) - x.leading_zeros() as usize
}

#[inline]
pub(super) fn downsampled_size(mut size: usize, level: usize) -> usize {
    for _ in 0..level {
        size = (size - 1) / 2 + 1;
    }
    size
}
