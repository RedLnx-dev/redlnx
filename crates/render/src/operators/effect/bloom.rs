// File - bloom.rs - highlight glow (Levels-gated, blurred, screened) on the encoded scene-linear buffer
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
// Ported from darktable's bloom.c (GPL-3.0+, https://github.com/darktable-org/darktable).
// Adapted to Rust with tweaks by Daniele D. ~ RedLnx
// Algorithm credit: darktable developers. (Ty brothers) ~ RedLnx code: AGPL-3.0.
//
// The classic layer glow: select the highlights, Gaussian-blur them, put the
// layer in Screen, lower its opacity.
//   glow = light_layer(blur(levels_black(Y_e, threshold)))
//   out  = screen(e, strength * glow)       e = encoded pixel, on R/G/B alike
// darktable's bloom.c screens L in Lab the same way; here the screen runs on
// the encoded RGB of `recipe`, never darkens, and lets super-whites through.
//
// X-Trans: the glow plane is a low-pass of luminance, screened by the same
// scalar on R/G/B, so it cannot phase-lock to the 6x6 lattice nor inject chroma.

use rayon::prelude::*;
use redlnx_common::BloomSettings;

use crate::color::luma_linear;
use crate::filters::gaussian_blur;
use crate::operators::effect::glow_common::glow_sigma;
use crate::operators::effect::recipe;
use crate::pipeline::LinearImage;

/// Fraction of highlight chroma kept in Bloom's glow (the remaining 25% mixes
/// toward a luminous white core so bright coloured lights radiate naturally
/// instead of washing out to chalky grey-white). Shared with GPU `glow.rs`.
pub(crate) const BLOOM_CHROMA_KEEP: f32 = 0.75;

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the fast path below returns on.
pub fn is_identity(p: &BloomSettings) -> bool {
    !p.enabled || (p.strength * 0.01).clamp(0.0, 1.0) <= 0.0
}

/// Bloom glow on the scene-linear buffer, in place; only adds light.
pub fn apply(image: &mut LinearImage, p: &BloomSettings) {
    apply_in(image, p, (image.width, image.height), 0.0);
}

/// [`apply`] on a buffer cut from a larger `canvas` (the glow is sized on it),
/// evaluating the threshold, chromatic highlight gather and Screen blend at the
/// photo's `exposure_ev`.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    p: &BloomSettings,
    canvas: (u32, u32),
    exposure_ev: f32,
) {
    let strength = (p.strength * 0.01).clamp(0.0, 1.0);
    if is_identity(p) {
        return; // identity no-op fast path
    }
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    let gain = recipe::ev_gain(exposure_ev);
    let inv_gain = 1.0 / gain;
    let thr = p.threshold.clamp(0.0, 100.0) * 0.01;
    let sigma = glow_sigma(canvas, p.size);
    let source: Vec<[f32; 3]> = image
        .pixels
        .par_iter()
        .map(|px| {
            let e = px.map(|c| recipe::encode(c) * gain);
            let y = luma_linear(e).max(0.0);
            let excess = recipe::levels_black(y, thr);
            let gate = excess / y.max(1e-6);
            e.map(|c| (y + (c - y) * BLOOM_CHROMA_KEEP).max(0.0) * gate)
        })
        .collect();
    let glow: [Vec<f32>; 3] = std::array::from_fn(|c| {
        let plane: Vec<f32> = source.iter().map(|px| px[c]).collect();
        gaussian_blur(&plane, w, h, sigma)
    });
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        for c in 0..3 {
            let layer = recipe::light_layer(glow[c][i]) * strength;
            px[c] = recipe::decode(recipe::screen(recipe::encode(px[c]) * gain, layer) * inv_gain);
        }
    });
}
