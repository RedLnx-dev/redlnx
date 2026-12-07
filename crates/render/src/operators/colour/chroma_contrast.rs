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
// chroma_contrast.rs — contrast on the CHROMA axis: the pivot-slope gesture of
// `tone_curve_unified::contrast_apply`, moved from luminance to CAM M.
//
// Saturation, Vibrance and `chroma_lever` scale the level of chroma; this
// changes the width of its distribution, moving dull colours away from
// saturated ones. The reference renders have no such axis (their contrast
// slightly compresses the chroma spread: octile-8/octile-1 ratio 0.885 at +100,
// 6 scenes), so the constants are provisional, set by eye.
//
// Invariant: the factor depends only on the pixel's own chroma and this slider,
// never on contrast, exposure, a histogram, hue, tile or zoom. Levers must stay
// orthogonal.
//
// Anchored at the achromatic end, not mid-distribution: right must mean more
// colour on every photograph, and below a mid pivot sat 28 % / 57 % / 96 % of
// pixels on three scenes, so +100 would desaturate most frames.
// `d = log2(1 + M / ANCHOR)` is zero only at M = 0, so a positive throw lifts
// every colour, saturated ones more, and a grey pixel is untouched in both
// directions (the shadow chroma noise floor is never amplified).
//
// Soft limit `H(d) = D * tanh(d / D)` caps the displacement at
// `|gamma - 1| * D` stops, keeps the power law near the anchor, and keeps the
// map monotone: `d(log2 F)/d(log2 M) = 1 + (gamma - 1) * H'(d) * M / (M + ANCHOR)`
// with `0 < H' <= 1`, `0 < M/(M+ANCHOR) < 1`, `|gamma - 1| < 1` stays positive.

/// Chroma scale of the anchoring, in CAM M units: where the response starts to
/// open up (only M = 0 is fixed). Tuned with the two constants below on the
/// decile ladder of three scenes.
///
/// Must stay a constant: an image statistic would break tile independence and
/// preview/export parity.
pub const ANCHOR: f32 = 3.0;
/// Slope authority. `gamma(±1) = 2^±K`. A full positive throw lifts mean
/// chroma ~1.43x on the scene set, comparable to `Chroma +100` (1.45x).
pub const SLOPE_STRENGTH: f32 = 0.35;
/// Displacement budget, in stops of chroma. Caps `|log2 s|` at
/// `|gamma - 1| * DELTA_BUDGET`; the strongest pixel of the scene set reaches
/// 1.79x against a shared ceiling of 3.0, so the clamp never shapes the
/// response.
pub const DELTA_BUDGET: f32 = 4.0;

/// The slope `gamma` a slider value asks for. `gamma(0) = 1` exactly.
#[inline]
pub fn slope(amount: f32) -> f32 {
    (SLOPE_STRENGTH * amount.clamp(-1.0, 1.0)).exp2()
}

/// Bounded, odd, `H(0) = 0`, `H'(0) = 1`, `0 < H' <= 1`.
#[inline]
fn displacement(distance: f32) -> f32 {
    DELTA_BUDGET * (distance / DELTA_BUDGET).tanh()
}

/// The multiplier this axis applies to `chroma` at slider value `amount`.
///
/// Exactly 1 at a neutral slider and at zero (or NaN) chroma, so a grey pixel
/// is untouched.
#[inline]
pub fn factor(chroma: f32, amount: f32) -> f32 {
    if amount == 0.0 {
        return 1.0;
    }
    if chroma <= 0.0 || chroma.is_nan() {
        return 1.0;
    }
    let gamma_minus_one = slope(amount) - 1.0;
    (gamma_minus_one * displacement((1.0 + chroma / ANCHOR).log2())).exp2()
}
