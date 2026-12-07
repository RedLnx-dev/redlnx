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
//! Tone-remap curve (darktable `curve_scalar` / `apply_curve`), the gamma-bin
//! lookup, the laplacian sampler, and the per-level collapse blend.

use super::pyramid::expand_gaussian_sample;
use super::util::clamp01;
use super::{GAMMA, LocalContrastParams, NUM_GAMMA};

pub(super) fn apply_curve_plane(
    out: &mut [f32],
    input: &[f32],
    gamma: f32,
    params: LocalContrastParams,
) {
    debug_assert_eq!(out.len(), input.len());
    let sigma = params.midtone.max(1.0e-4);
    let shadows = params.shadows;
    let highlights = params.highlights;
    let clarity = params.clarity;
    let inv_sigma2 = 1.0 / (sigma * sigma);

    for (dst, &src) in out.iter_mut().zip(input.iter()) {
        *dst = curve_scalar(src, gamma, sigma, inv_sigma2, shadows, highlights, clarity);
    }
}

#[inline(always)]
fn curve_scalar(
    x: f32,
    gamma: f32,
    sigma: f32,
    inv_sigma2: f32,
    shadows: f32,
    highlights: f32,
    clarity: f32,
) -> f32 {
    let c = x - gamma;
    let two_sigma = 2.0 * sigma;

    let mut value = if c > two_sigma {
        gamma + sigma + shadows * (c - sigma)
    } else if c < -two_sigma {
        gamma - sigma + highlights * (c + sigma)
    } else if c > 0.0 {
        let t = clamp01(c / two_sigma);
        let t2 = t * t;
        let mt = 1.0 - t;
        gamma + sigma * 2.0 * mt * t + t2 * (sigma + sigma * shadows)
    } else {
        let t = clamp01(-c / two_sigma);
        let t2 = t * t;
        let mt = 1.0 - t;
        gamma - sigma * 2.0 * mt * t + t2 * (-sigma - sigma * highlights)
    };

    // Original exponent: -c*c / (2*sigma*sigma/3) == -1.5*c*c/sigma^2.
    value += clarity * c * (-1.5 * c * c * inv_sigma2).exp();
    value
}

#[inline(always)]
pub(super) fn gamma_pair(v: f32) -> (usize, usize, f32) {
    let mut hi = 1usize;
    while hi < NUM_GAMMA - 1 && GAMMA[hi] <= v {
        hi += 1;
    }
    let lo = hi - 1;
    let a = clamp01((v - GAMMA[lo]) / (GAMMA[hi] - GAMMA[lo]));
    (lo, hi, a)
}

#[inline(always)]
fn laplacian(coarse: &[f32], fine: &[f32], x: usize, y: usize, width: usize, height: usize) -> f32 {
    let coarse_value = if width > 2 && height > 2 {
        let max_x = (((width - 1) & !1usize).saturating_sub(1)).max(1);
        let max_y = (((height - 1) & !1usize).saturating_sub(1)).max(1);
        let sx = x.clamp(1, max_x);
        let sy = y.clamp(1, max_y);
        expand_gaussian_sample(coarse, sx, sy, width)
    } else {
        let coarse_w = (width - 1) / 2 + 1;
        let coarse_x = (x / 2).min(coarse_w - 1);
        let coarse_y = (y / 2).min(((height - 1) / 2 + 1) - 1);
        coarse[coarse_y * coarse_w + coarse_x]
    };

    fine[y * width + x] - coarse_value
}

/// Add the per-pixel interpolated laplacian (darktable's collapse inner loop)
/// onto the already gauss-expanded `fine` level.
pub(super) fn blend_collapse_level(
    fine: &mut [f32],
    input_level: &[f32],
    remap_pyr: &[Vec<Vec<f32>>],
    level: usize,
    pw: usize,
    ph: usize,
) {
    for y in 0..ph {
        let row = y * pw;
        for x in 0..pw {
            let idx = row + x;
            let v = input_level[idx];
            let (lo, hi, a) = gamma_pair(v);

            let l0 = laplacian(
                &remap_pyr[lo][level + 1],
                &remap_pyr[lo][level],
                x,
                y,
                pw,
                ph,
            );
            let l1 = laplacian(
                &remap_pyr[hi][level + 1],
                &remap_pyr[hi][level],
                x,
                y,
                pw,
                ph,
            );

            fine[idx] += l0.mul_add(1.0 - a, l1 * a);
        }
    }
}
