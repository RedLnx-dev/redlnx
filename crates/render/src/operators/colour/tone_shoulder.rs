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
// The RedLnx display-linear highlight shoulder and path-to-white key.
// One C1 curve preserves strict ordering from the 0.75 knee to true white.
// Values below the knee remain bit-identical; values at or above one clamp to one.
// CAM scalar/SIMD and the GPU shader must use the same pre-shoulder coordinate.
// The ACES-canonical path does not call this layer.

use wide::f32x8;

/// Display-linear luminance where the C1 closure starts.
pub(crate) const SHOULDER_KNEE: f32 = 0.75;
const SHOULDER_SPAN_INV: f32 = 1.0 / (1.0 - SHOULDER_KNEE);

#[inline]
fn ramp(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ramp_x8(t: f32x8) -> f32x8 {
    let t = t.max(f32x8::splat(0.0)).min(f32x8::splat(1.0));
    t * t * (f32x8::splat(3.0) - f32x8::splat(2.0) * t)
}

/// Identity through the knee, then one Hermite closure to display white.
#[inline]
pub(crate) fn shoulder_remap(g: f32) -> f32 {
    let s = ramp((g - SHOULDER_KNEE) * SHOULDER_SPAN_INV);
    g + (1.0 - g) * s
}

#[inline]
pub(crate) fn shoulder_remap_x8(g: f32x8) -> f32x8 {
    let s = ramp_x8((g - f32x8::splat(SHOULDER_KNEE)) * f32x8::splat(SHOULDER_SPAN_INV));
    g + (f32x8::splat(1.0) - g) * s
}

/// Path-to-white weight on the pre-shoulder display-linear coordinate.
#[inline]
pub(crate) fn shoulder_ptw_weight(g: f32) -> f32 {
    ramp((g - SHOULDER_KNEE) * SHOULDER_SPAN_INV)
}

#[inline]
pub(crate) fn shoulder_ptw_weight_x8(g: f32x8) -> f32x8 {
    ramp_x8((g - f32x8::splat(SHOULDER_KNEE)) * f32x8::splat(SHOULDER_SPAN_INV))
}

#[cfg(test)]
#[path = "tone_shoulder_tests.rs"]
mod tests;
