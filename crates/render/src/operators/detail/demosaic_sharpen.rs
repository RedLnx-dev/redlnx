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
// Sharpen Demosaic port from darktable's diffuse.c (GPL-3.0-or-later).
// Source package: archive-5e19ac61eeb745c0fc90dd41a6ba226065defb8f.
// Algorithm credit: darktable developers. RedLnx code: AGPL-3.0-only.

use rayon::prelude::*;

use super::DetailScale;
use crate::pipeline::LinearImage;
use crate::wavelet;

const B_SPLINE_SIGMA: f32 = 1.055_365_1;
pub(crate) const PRESET_RADIUS: f32 = 8.0;
const PRESET_SPEED: f32 = -0.25;
const KAPPA: f32 = 0.25;
const PRESET_REGULARIZATION: f32 = 9.0;
const PRESET_VARIANCE_THRESHOLD: f32 = 1.0;

#[derive(Clone, Copy)]
struct Kernel([f32; 9]);

/// Everything one PDE step needs beyond its two input planes and its output.
#[derive(Clone, Copy)]
struct StepParams {
    width: usize,
    height: usize,
    scale: usize,
    detail_scale: DetailScale,
}

/// The reviewed darktable AA preset at strength 100, on post-demosaic RGB.
pub fn apply_cancellable(
    image: &mut LinearImage,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    if should_abort() {
        return false;
    }
    if image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return true;
    }

    let width = image.width as usize;
    let height = image.height as usize;
    debug_assert_eq!(image.pixels.len(), width * height);

    let final_radius = PRESET_RADIUS * 2.0 * scale.factor();
    let scales = scale_count(final_radius);

    // One scratch plane for the whole operator instead of one per PDE step: the
    // cascade ping-pongs between it and the working plane, and every step writes
    // each output pixel unconditionally, so carrying stale contents is safe.
    let mut scratch = vec![0.0_f32; width * height];

    for channel in 0..3 {
        if should_abort() {
            return false;
        }
        let plane: Vec<f32> = image
            .pixels
            .par_iter()
            .map(|pixel| pixel[channel])
            .collect();
        let pyramid = wavelet::decompose(&plane, width, height, scales, None);
        let mut current = pyramid.residual;
        for wavelet_scale in (0..scales).rev() {
            if should_abort() {
                return false;
            }
            pde_step(
                &pyramid.details[wavelet_scale],
                &current,
                &mut scratch,
                StepParams {
                    width,
                    height,
                    scale: wavelet_scale,
                    detail_scale: scale,
                },
            );
            std::mem::swap(&mut current, &mut scratch);
        }
        image
            .pixels
            .par_iter_mut()
            .zip(current.par_iter())
            .for_each(|(pixel, value)| pixel[channel] = *value);
    }
    !should_abort()
}

pub(crate) fn scale_count(final_radius: f32) -> usize {
    let mut scale = 0usize;
    let mut radius = B_SPLINE_SIGMA;
    while radius < final_radius {
        scale += 1;
        let step_sigma = (1usize << scale) as f32 * B_SPLINE_SIGMA;
        radius = (radius * radius + step_sigma * step_sigma).sqrt();
    }
    scale + 1
}

pub(crate) fn equivalent_sigma(scale: usize) -> f32 {
    let mut radius = B_SPLINE_SIGMA;
    for step in 1..=scale {
        let step_sigma = (1usize << step) as f32 * B_SPLINE_SIGMA;
        radius = (radius * radius + step_sigma * step_sigma).sqrt();
    }
    radius
}

fn pde_step(high_frequency: &[f32], low_frequency: &[f32], output: &mut [f32], params: StepParams) {
    let StepParams {
        width,
        height,
        scale,
        detail_scale,
    } = params;
    let step = 1usize << scale;
    let (coefficient, regularization_factor) = coefficients(scale, detail_scale);

    output
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            let y0 = y.saturating_sub(step);
            let y2 = y.saturating_add(step).min(height - 1);
            for (x, out) in row.iter_mut().enumerate() {
                let x0 = x.saturating_sub(step);
                let x2 = x.saturating_add(step).min(width - 1);
                let xs = [x0, x, x2];
                let ys = [y0, y, y2];
                let mut hf = [0.0_f32; 9];
                let mut lf = [0.0_f32; 9];
                for (ny, sy) in ys.into_iter().enumerate() {
                    for (nx, sx) in xs.into_iter().enumerate() {
                        let source = sy * width + sx;
                        let target = ny * 3 + nx;
                        hf[target] = high_frequency[source];
                        lf[target] = low_frequency[source];
                    }
                }

                let grad_y = (lf[7] - lf[1]) * 0.5;
                let grad_x = (lf[5] - lf[3]) * 0.5;
                let grad_kernel = isophote_kernel(grad_y, grad_x);

                let lapl_y = (hf[7] - hf[1]) * 0.5;
                let lapl_x = (hf[5] - hf[3]) * 0.5;
                let lapl_kernel = isophote_kernel(lapl_y, lapl_x);

                let derivatives = [
                    convolve(&lf, grad_kernel),
                    convolve(&lf, lapl_kernel),
                    convolve(&hf, grad_kernel),
                    convolve(&hf, lapl_kernel),
                ];
                let mut variance = 0.0_f32;
                for value in hf {
                    variance += value * value;
                }
                variance = PRESET_VARIANCE_THRESHOLD + variance * regularization_factor;

                let mut update = 0.0_f32;
                for derivative in derivatives {
                    update += derivative * coefficient;
                }
                let center = y * width + x;
                // Signed, like the GPU PDE: a per-channel clamp to zero here would
                // rectify the noise of a saturated light's out-of-gamut lobe before
                // the Output Transform's AP1 clamp, which owns that gamut.
                *out = high_frequency[center] + low_frequency[center] + update / variance;
            }
        });
}

fn isophote_kernel(dy: f32, dx: f32) -> Kernel {
    let magnitude = (dy * dy + dx * dx).sqrt();
    let (cos_theta, sin_theta) = if magnitude != 0.0 {
        (dy / magnitude, dx / magnitude)
    } else {
        (1.0, 0.0)
    };
    let c2 = (-magnitude).exp();
    let cos2 = cos_theta * cos_theta;
    let sin2 = sin_theta * sin_theta;
    let cross = cos_theta * sin_theta;
    let a00 = cos2 + c2 * sin2;
    let a11 = c2 * cos2 + sin2;
    let a01 = (c2 - 1.0) * cross;
    let half = a01 * 0.5;
    Kernel([
        half,
        a11,
        -half,
        a00,
        -2.0 * (a00 + a11),
        a00,
        -half,
        a11,
        half,
    ])
}

fn convolve(neighbours: &[f32; 9], kernel: Kernel) -> f32 {
    let mut result = 0.0_f32;
    for (value, weight) in neighbours.iter().zip(kernel.0) {
        result += value * weight;
    }
    result
}

/// RGB mosaics only: an already developed RGB image or LUT is not a sensor.
pub fn supports(frame: &redlnx_core::RawLinearFrame) -> bool {
    frame
        .cfa()
        .is_some_and(|cfa| cfa.is_rgb() && matches!((cfa.width, cfa.height), (2, 2) | (6, 6)))
}

/// On by default for X-Trans only; Bayer runs it only when set explicitly.
pub fn enabled_by_default(frame: &redlnx_core::RawLinearFrame) -> bool {
    frame
        .cfa()
        .is_some_and(|cfa| cfa.is_rgb() && (cfa.width, cfa.height) == (6, 6))
}

/// The X-Trans preset, off when the AI denoiser rebuilt the mosaic: its output
/// carries none of the interpolation softness the preset compensates, and on a
/// noisy flat the preset sharpens the model's residual texture (dark
/// background: fine texture +28%).
pub fn enabled_for(frame: &redlnx_core::RawLinearFrame, ai_denoised: bool) -> bool {
    enabled_by_default(frame) && !ai_denoised
}

pub(crate) fn coefficients(level: usize, scale: DetailScale) -> (f32, f32) {
    let radius = equivalent_sigma(level);
    let real_radius = radius / scale.factor();
    let coefficient = PRESET_SPEED
        * KAPPA
        * (-(real_radius * real_radius) / (PRESET_RADIUS * PRESET_RADIUS)).exp();
    (coefficient, PRESET_REGULARIZATION * radius * radius / 9.0)
}
