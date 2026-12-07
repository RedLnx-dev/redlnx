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
// Anamorphic glow on the encoded scene-linear buffer: Bloom's highlight
// gather, screened twice.
//   light  = levels_black(Y_e, threshold)
//   glow   = blur(light)
//   streak = blur_rows(max(light - glow, 0) * gain)
//   out    = screen(screen(e, strength * glow * tint), strength * streak * tint)
// The streak is the horizontal flare an anamorphic lens pulls through a light.
// Its source is the light less its own glow, so a small light keeps all of it
// and a bright surface only its rim: a window or a sky does not throw a band
// across the frame. A blur along the rows spreads a light of width `w` to
// `w / (sqrt(2π)·sigma)` of itself; the gain undoes that for a light of
// [`STREAK_LIGHT`], which draws a full streak, a smaller one a fainter streak.
//
// X-Trans: both planes are low-passes of luminance screened by a constant
// per-channel tint, as Bloom and Halation, so neither can phase-lock to the
// 6x6 lattice.

use rayon::prelude::*;
use redlnx_common::AnamorphicSettings;

use crate::filters::{extract_luma, gaussian_blur, gaussian_blur_rows};
use crate::operators::effect::{glow_common, recipe};
use crate::pipeline::LinearImage;

/// Streak blur sigma at Streak 0 and 100, as fractions of the canvas diagonal.
const STREAK_SIGMA: (f32, f32) = (0.03, 0.12);

/// Width of the light whose streak peaks at white, as a fraction of the
/// canvas diagonal: a street lamp or a headlight in a wide frame.
const STREAK_LIGHT: f32 = 0.004;

/// The controls resolved once, for the CPU kernel and the GPU payload alike.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Terms {
    pub strength: f32,
    pub size: f32,
    pub threshold: f32,
    /// `0..=1`; no streak at 0.
    pub streak: f32,
    pub tint: [f32; 3],
}

pub fn is_identity(p: &AnamorphicSettings) -> bool {
    !p.enabled || p.strength <= 0.0
}

pub(crate) fn resolve(p: &AnamorphicSettings) -> Option<Terms> {
    (!is_identity(p)).then(|| Terms {
        strength: (p.strength * 0.01).clamp(0.0, 1.0),
        size: p.size,
        threshold: p.threshold,
        streak: (p.streak * 0.01).clamp(0.0, 1.0),
        tint: tint(p.warmth),
    })
}

/// Per-channel factors of the light: white at 0, the far channel down to 15%
/// at either end (blue below zero, amber above).
fn tint(warmth: f32) -> [f32; 3] {
    let w = (warmth * 0.01).clamp(-1.0, 1.0);
    let (near, far) = (1.0 - 0.45 * w.abs(), 1.0 - 0.85 * w.abs());
    if w >= 0.0 {
        [1.0, near, far]
    } else {
        [far, near, 1.0]
    }
}

fn streak_fraction(streak: f32) -> f32 {
    STREAK_SIGMA.0 + (STREAK_SIGMA.1 - STREAK_SIGMA.0) * streak
}

/// The streak's blur sigma on `canvas`.
pub(crate) fn streak_sigma(canvas: (u32, u32), streak: f32) -> f32 {
    (canvas.0 as f32).hypot(canvas.1 as f32) * streak_fraction(streak)
}

/// What brings the streak of a [`STREAK_LIGHT`] wide light back to white.
pub(crate) fn streak_gain(streak: f32) -> f32 {
    std::f32::consts::TAU.sqrt() * streak_fraction(streak) / STREAK_LIGHT
}

/// Apply the glow on a buffer cut from `canvas` (the blurs are sized on it),
/// evaluating thresholds and Screen blends at the photo's `exposure_ev`.
/// Only ever adds light.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    p: &AnamorphicSettings,
    canvas: (u32, u32),
    exposure_ev: f32,
) {
    let Some(terms) = resolve(p) else {
        return;
    };
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 {
        return;
    }
    let gain = recipe::ev_gain(exposure_ev);
    let inv_gain = 1.0 / gain;
    let light = glow_common::highlight_light(&extract_luma(image), terms.threshold, exposure_ev);
    let glow = gaussian_blur(&light, w, h, glow_common::glow_sigma(canvas, terms.size));
    let streak = (terms.streak > 0.0).then(|| {
        let gain = streak_gain(terms.streak);
        let small: Vec<f32> = light
            .par_iter()
            .zip(glow.par_iter())
            .map(|(&l, &g)| (l - g).max(0.0) * gain)
            .collect();
        gaussian_blur_rows(&small, w, h, streak_sigma(canvas, terms.streak))
    });
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let round = recipe::light_layer(glow[i]) * terms.strength;
        let line = streak.as_ref().map_or(0.0, |plane| {
            recipe::light_layer(plane[i]) * terms.strength * terms.streak
        });
        for (value, tint) in px.iter_mut().zip(terms.tint) {
            let e = recipe::screen(recipe::encode(*value) * gain, round * tint);
            *value = recipe::decode(recipe::screen(e, line * tint) * inv_gain);
        }
    });
}
