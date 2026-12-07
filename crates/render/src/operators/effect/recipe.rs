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
// Layer-recipe primitives for the glow and diffusion effects.
//
// The recipes these effects follow (duplicate layer, Gaussian blur, blend mode,
// opacity, Levels) are written for encoded RGB, not linear light. The effect
// stage is scene-linear, before tone_log and the CAM ODT, so each operator
// carries its pixels to the opRGB (IEC 61966-2-5) power encoding, applies the
// closed-form blend there and decodes back. Scene white 1.0 stays 1.0 and
// mid-grey 0.18 lands at 0.46, where a display encoding puts it; super-whites
// extend the curve instead of clipping. Mirrored by `effect_recipe.wgsl`.

/// opRGB transfer exponent, 563/256.
pub(crate) const GAMMA: f32 = 563.0 / 256.0;

#[inline]
pub(crate) fn encode(v: f32) -> f32 {
    v.abs().powf(1.0 / GAMMA).copysign(v)
}

#[inline]
pub(crate) fn decode(e: f32) -> f32 {
    e.abs().powf(GAMMA).copysign(e)
}

/// Screen `1-(1-a)(1-b)`, written `a + b(1-a)` with `1-a` floored at zero so a
/// super-white base keeps its value instead of folding back.
#[inline]
pub(crate) fn screen(base: f32, layer: f32) -> f32 {
    base + layer * (1.0 - base).max(0.0)
}

/// A blurred light plane as a Screen layer: itself near zero, rolling off to
/// white. The plane of a super-white source runs past 1, where Screen clips to
/// a hard-edged plateau and inverts the hue of the base; rolled off, a brighter
/// source only widens its halo.
#[inline]
pub(crate) fn light_layer(v: f32) -> f32 {
    v / (1.0 + v * v).sqrt()
}

/// Multiply `a·b`; a layer above white multiplies like white.
#[inline]
pub(crate) fn multiply(base: f32, layer: f32) -> f32 {
    base * layer.min(1.0)
}

/// Levels with only the black point moved: `(v - black) / (1 - black)`, floored at 0.
#[inline]
pub(crate) fn levels_black(v: f32, black: f32) -> f32 {
    ((v - black) / (1.0 - black).max(0.05)).max(0.0)
}

/// An exposure change of `ev` stops, as a factor on encoded values (`1` at 0 EV).
#[inline]
pub(crate) fn ev_gain(ev: f32) -> f32 {
    if ev == 0.0 || !ev.is_finite() {
        1.0
    } else {
        (ev.clamp(-8.0, 8.0) / GAMMA).exp2()
    }
}

/// An exposure change of `ev` stops, as a factor in linear light (`1` at 0 EV).
#[inline]
pub(crate) fn linear_ev_gain(ev: f32) -> f32 {
    if ev == 0.0 || !ev.is_finite() {
        1.0
    } else {
        ev.clamp(-8.0, 8.0).exp2()
    }
}
