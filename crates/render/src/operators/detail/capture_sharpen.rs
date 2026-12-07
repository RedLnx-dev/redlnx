// File - capture_sharpen.rs - Richardson-Lucy capture-sharpening (deconvolution) on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: Richardson-Lucy deconvolution capture-sharpening — recover real
// detail lost to the lens + AA-filter point-spread, by iteratively inverting a
// symmetric gaussian PSF, not a contrast boost like the USM in sharpening.rs.
// Richardson-Lucy is a published algorithm (Richardson 1972; Lucy 1974). This is
// an original RedLnx implementation; inspired by RawTherapee's
// rtengine/capturesharpening.cc CaptureDeconvSharpening() (GPL-3.0+,
// https://github.com/RawTherapee/RawTherapee) as the "capture-sharpen by
// deconvolution" idea only — no RawTherapee code is copied (paper + ex-novo).
// RedLnx code: AGPL-3.0.
//
// The RL update for a symmetric PSF `p` (so pᵀ = p = the same gaussian_blur):
//
//     est₀     = observed
//     estₙ₊₁   = estₙ · blur( observed / blur(estₙ) )
//
// The outer blur (correlation with pᵀ) is required: without it the update
// rings and diverges. `+EPS` in the denominator and the ratio clamp keep deep
// shadows and single pixels from running away.
//
// Works on scene-linear luma like sharpening.rs; the kick is added equally to
// R/G/B, so chroma and hue are invariant. `edge_mask` gates it to structure:
// flats keep their noise and the X-Trans maze in bokeh is not deconvolved into
// worms. The output
// delta is clamped to a multiple of the local contrast against ringing.

use rayon::prelude::*;

use super::DetailScale;
use crate::filters::{
    edge_mask, extract_luma, gaussian_blur, gaussian_blur_exact_into, gaussian_kernel_for_sigma,
};
use crate::pipeline::LinearImage;

/// Denominator guard for `observed / blur(est)`: no NaN/Inf where blur(est) → 0.
pub(crate) const EPS: f32 = 1.0e-4;
/// Per-pixel ratio clamp `[0, RATIO_CAP]` (damped Richardson-Lucy): trims
/// near-singular spikes; the correction is a blur of ratios, so sane inputs
/// converge unchanged.
pub(crate) const RATIO_CAP: f32 = 4.0;
/// Anti-ringing clamp: the recovered delta is bounded to
/// `RING_K · |luma - blur(luma)|`, so hard edges re-steepen cleanly while flat
/// surroundings stay ripple-free.
pub(crate) const RING_K: f32 = 1.2;
/// Edge-mask smoothing sigma (px): washes the sub-px maze ripple out of the
/// mask. Same as sharpening.rs (≤ 3 takes the exact gaussian path).
pub(crate) const MASK_SIGMA: f32 = 2.0;
/// PSF sigma clamp (px): a ~3·sigma kernel stays in the 3..13 px of a lens/AA
/// blur; larger turns into unsharp-mask halos.
pub(crate) const SIGMA_MIN: f32 = 0.5;
pub(crate) const SIGMA_MAX: f32 = 2.4;
/// Iteration cap.
pub(crate) const MAX_ITER: u32 = 20;

/// Parameters of Richardson-Lucy capture sharpening.
#[derive(Debug, Clone, Copy)]
pub struct CaptureSharpenParams {
    /// Blend strength in `[0, 1]` (the final `lerp(observed, deconvolved, …)`
    /// weight). `0` = identity no-op.
    pub amount: f32,
    /// PSF gaussian sigma in px (clamped to `[SIGMA_MIN, SIGMA_MAX]`).
    pub sigma: f32,
    /// Number of RL iterations (few; `0` = identity no-op; capped at `MAX_ITER`).
    pub iterations: u32,
}

impl CaptureSharpenParams {
    /// From [`redlnx_common::CaptureSharpenSettings`] (amount 0-100, px sigma,
    /// iterations). `sigma` is clamped in [`apply`], `iterations` at [`MAX_ITER`].
    pub fn from_settings(s: &redlnx_common::CaptureSharpenSettings) -> Self {
        Self {
            amount: (s.amount.clamp(0, 100) as f32) / 100.0,
            sigma: s.sigma,
            iterations: s.iterations.clamp(0, MAX_ITER as i32) as u32,
        }
    }
}

impl Default for CaptureSharpenParams {
    fn default() -> Self {
        // Sigma and iterations are starting points tuned by eye.
        Self {
            amount: 0.0,
            sigma: 0.7,
            iterations: 10,
        }
    }
}

/// Richardson-Lucy deconvolution of one plane against a gaussian PSF of `sigma`,
/// without masking or blending.
///
/// `estₙ₊₁ = estₙ · blur( observed / (blur(estₙ) + EPS) )`, ratio damped to
/// `[0, RATIO_CAP]`, estimate kept non-negative. `iterations == 0` returns the
/// observed plane unchanged.
fn rl_deconv(observed: &[f32], w: usize, h: usize, sigma: f32, iterations: u32) -> Vec<f32> {
    let mut est = observed.to_vec();
    if iterations == 0 || w == 0 || h == 0 {
        return est;
    }
    // Match gaussian_blur's dispatcher, including NaN taking the exact path.
    let kernel = if sigma > 10.0 {
        None
    } else {
        Some(gaussian_kernel_for_sigma(sigma))
    };
    let mut tmp = vec![0.0; if kernel.is_some() { observed.len() } else { 0 }];
    let mut ratio = vec![0.0; observed.len()];
    let mut correction = vec![0.0; observed.len()];
    for _ in 0..iterations {
        // blur(estₙ) = PSF ⊛ estₙ.
        if let Some((kernel, radius)) = &kernel {
            gaussian_blur_exact_into(&est, w, h, kernel, *radius, &mut tmp, &mut ratio);
        } else {
            ratio = gaussian_blur(&est, w, h, sigma);
        }
        // ratio = observed / (PSF ⊛ estₙ), guarded + damped.
        ratio
            .par_iter_mut()
            .zip(observed.par_iter())
            .for_each(|(b, &o)| *b = (o / (*b + EPS)).clamp(0.0, RATIO_CAP));
        // correction = PSFᵀ ⊛ ratio = PSF ⊛ ratio (the required outer blur).
        if let Some((kernel, radius)) = &kernel {
            gaussian_blur_exact_into(&ratio, w, h, kernel, *radius, &mut tmp, &mut correction);
        } else {
            correction = gaussian_blur(&ratio, w, h, sigma);
        }
        est.par_iter_mut()
            .zip(correction.par_iter())
            .for_each(|(e, &c)| *e = (*e * c).max(0.0));
    }
    est
}

/// [`apply_scaled`] at native resolution (`scale = 1.0`).
pub fn apply(image: &mut LinearImage, params: &CaptureSharpenParams) {
    apply_scaled(image, params, DetailScale::NATIVE);
}

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the fast path below returns on.
pub fn is_identity(params: &CaptureSharpenParams) -> bool {
    params.amount <= 0.0 || params.iterations.min(MAX_ITER) == 0
}

/// Richardson-Lucy capture sharpening on the scene-linear Rec.2020 buffer:
/// deconvolve the luma, then `lerp(observed, deconvolved, amount · edge_mask)`
/// as an equal-RGB kick, delta clamped to `RING_K · |local contrast|`.
///
/// `scale` (see [`DetailScale`]) scales the PSF and edge-mask sigmas; the
/// iteration count is not scaled: with the PSF fixed relative to the grid,
/// the same count reaches the same fixpoint at every resolution. At preview
/// scale the sigma is sub-pixel and RL is near-identity.
pub fn apply_scaled(image: &mut LinearImage, params: &CaptureSharpenParams, scale: DetailScale) {
    let iterations = params.iterations.min(MAX_ITER);
    if is_identity(params) {
        return; // identity no-op fast path
    }
    let amount = params.amount.clamp(0.0, 1.0);
    // Clamp on the slider value, then scale with the pipe.
    let sigma = params.sigma.clamp(SIGMA_MIN, SIGMA_MAX);
    let eff_sigma = scale.px(sigma);
    let eff_mask_sigma = scale.px(MASK_SIGMA);

    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    let luma = extract_luma(image);
    let deconv = rl_deconv(&luma, w, h, eff_sigma, iterations);
    // Anti-artefact mask (flats / X-Trans maze protected) + local-contrast
    // reference for the anti-ringing clamp.
    let mask = edge_mask(&luma, w, h, eff_mask_sigma);
    let blur_obs = gaussian_blur(&luma, w, h, eff_sigma);

    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let weight = amount * mask[i];
        if weight <= 0.0 {
            return;
        }
        // Anti-ringing: delta bounded by the local contrast.
        let cap = RING_K * (luma[i] - blur_obs[i]).abs();
        let delta = (deconv[i] - luma[i]).clamp(-cap, cap);
        let kick = delta * weight;
        *px = crate::color::add_luma_delta(*px, kick);
    });
}
