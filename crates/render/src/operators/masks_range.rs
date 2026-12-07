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
// Range-mask weight map: selects pixels by content (luminance and/or hue/sat
// inside an interval) and returns a soft per-pixel weight in 0..1.
//
// Selection runs in display-encoded space (sRGB OETF), the values the
// photographer sees, not scene-linear light. Luminance and colour bands
// intersect; each band has a smoothstep falloff, so no hard one-pixel cut.
//
// The weight is pure: no allocation, no image mutation. `operators::masks`
// applies the returned weight through `apply_local_adjustments`, the same path
// the Linear/Radial gradients use.

use redlnx_common::utils::smoothstep;
use redlnx_common::{ColorRange, LuminanceRange};

use crate::color::{luma_linear, rgb_to_hsl, srgb_encode_rgb};

/// Per-pixel selection weight (0..1) for a Range mask.
///
/// `rgb` is scene-linear. Returns 0.0 when neither the colour nor the
/// luminance sub-range is active (an inert mask selects nothing, so an
/// accidental disabled range never alters the render). When both are active
/// the two band weights multiply (intersection).
pub fn range_weight(rgb: [f32; 3], color: &ColorRange, luma: &LuminanceRange) -> f32 {
    if !color.enabled && !luma.enabled {
        return 0.0;
    }
    // Display-encoded RGB: perceptual luma and HSL match the photographer's
    // tonal/colour intuition far better than scene-linear values.
    let enc = srgb_encode_rgb(rgb);

    let mut weight = 1.0;

    if luma.enabled {
        // Rec.709 luma on the encoded channels = video luma (0..100 scale).
        let y = luma_linear(enc).clamp(0.0, 1.0) * 100.0;
        let mut wl = soft_band(y, luma.min, luma.max, luma.feather);
        if luma.invert {
            wl = 1.0 - wl;
        }
        weight *= wl;
    }

    if color.enabled {
        let (h, s, _l) = rgb_to_hsl(enc);
        let wh = hue_weight(
            h * 360.0,
            color.hue_center,
            color.hue_width,
            color.hue_feather,
        );
        let ws = soft_band(s * 100.0, color.sat_min, color.sat_max, color.sat_feather);
        let mut wc = wh * ws;
        if color.invert {
            wc = 1.0 - wc;
        }
        weight *= wc;
    }

    weight.clamp(0.0, 1.0)
}

/// Soft interval membership: 1.0 inside `[lo, hi]`, smoothstep falloff over
/// `feather` units on each side, 0.0 beyond. A zero feather gives a hard edge.
fn soft_band(x: f32, lo: f32, hi: f32, feather: f32) -> f32 {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let f = feather.max(0.0);
    if x >= lo && x <= hi {
        1.0
    } else if x < lo {
        if f <= 1e-6 {
            0.0
        } else {
            smoothstep(0.0, 1.0, (x - (lo - f)) / f)
        }
    } else if f <= 1e-6 {
        0.0
    } else {
        smoothstep(0.0, 1.0, (hi + f - x) / f)
    }
}

/// Circular hue membership (degrees): plateau of `half_width` on each side of
/// `center`, smoothstep falloff over `feather`, wrapping at 360.
fn hue_weight(hue: f32, center: f32, half_width: f32, feather: f32) -> f32 {
    let d = circular_hue_distance(hue, center);
    let hw = half_width.max(0.0);
    let f = feather.max(0.0);
    if d <= hw {
        1.0
    } else if d >= hw + f {
        0.0
    } else {
        smoothstep(0.0, 1.0, (hw + f - d) / f)
    }
}

/// Shortest angular distance between two hues in degrees (0..180).
#[inline]
fn circular_hue_distance(a: f32, b: f32) -> f32 {
    let diff = (a - b).rem_euclid(360.0);
    if diff > 180.0 { 360.0 - diff } else { diff }
}
