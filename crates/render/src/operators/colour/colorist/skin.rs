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
// Skin likelihood from colour alone, no detection: an Oklab hue window, times
// a band of chroma relative to lightness, times a lightness ceiling.
//
// Hue and C/L do not change with exposure. In scene-linear Rec.2020 skin sits
// around C/L 0.03 to 0.16 (deeper skin tones and flushed cheeks reach ~0.16)
// and dyed red or orange sits above ~0.25, so the band tells them apart. A
// warm sky, flare or backlit background has the hue and the C/L of skin: only
// its lightness differs, when it is the light source behind the subject. The
// ceiling keeps sunlit highlights on skin (up to Oklab L 1.0 after Exposure,
// rolling off to 1.35) while dropping blown skies and flare; a warm sky as
// dark as the face stays skin to this weight, as do wood or sand of skin
// colour. Constants measured on reference renders at Exposure 0.

use crate::oklab::linear_rgb_to_oklab;

/// Oklab hue window in degrees: centre, half-width at full weight, half-width
/// at zero.
pub(crate) const HUE: [f32; 3] = [48.0, 22.0, 42.0];
/// C/L band: zero below the first value, one between the second and third,
/// zero above the fourth.
pub(crate) const SATURATION_BAND: [f32; 4] = [0.015, 0.035, 0.16, 0.24];
/// Oklab L after Exposure at which the weight starts to fall, and where it is
/// zero.
pub(crate) const LIGHTNESS_CEILING: [f32; 2] = [1.0, 1.35];

fn ramp(lo: f32, hi: f32, value: f32) -> f32 {
    let t = ((value - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0 to 1: how much an Oklab pixel reads as skin. `ceiling` is
/// [`LIGHTNESS_CEILING`] in the same exposure scale as `lab`.
pub(crate) fn likelihood_lab(lab: [f32; 3], ceiling: [f32; 2]) -> f32 {
    let [lightness, a, b] = lab;
    let chroma = a.hypot(b);
    if lightness <= 1e-6 || chroma <= 1e-6 {
        return 0.0;
    }
    let distance = (b.atan2(a).to_degrees() - HUE[0] + 180.0).rem_euclid(360.0) - 180.0;
    let hue = ramp(HUE[2], HUE[1], distance.abs());
    let s = chroma / lightness;
    let [lo0, lo1, hi1, hi0] = SATURATION_BAND;
    let band = ramp(lo0, lo1, s) * (1.0 - ramp(hi1, hi0, s));
    let light = 1.0 - ramp(ceiling[0], ceiling[1], lightness);
    hue * band * light
}

/// 0 to 1: how much a linear Rec.2020 pixel reads as skin. `ceiling` is
/// [`LIGHTNESS_CEILING`] in the pixel's own exposure.
pub(super) fn likelihood(c: [f32; 3], ceiling: [f32; 2]) -> f32 {
    likelihood_lab(linear_rgb_to_oklab(c[0], c[1], c[2]), ceiling)
}

/// Fraction of an operator's move that lands on a pixel with skin `likelihood`,
/// given `skin_fraction` in `[-1, 1]` (positive protects skin, negative keeps
/// the move on skin).
#[inline]
pub(crate) fn keep(skin_fraction: f32, likelihood: f32) -> f32 {
    if skin_fraction >= 0.0 {
        1.0 - skin_fraction * likelihood
    } else {
        1.0 + skin_fraction * (1.0 - likelihood)
    }
}
