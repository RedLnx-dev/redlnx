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
// 9x9 fast gaussian blur (1-channel) — faithful port of darktable
// src/common/gaussian.c (`_calc_9x9_gauss_coeffs` :90-125,
// `_fast_9x9_kernel_1` :514-585, `dt_gaussian_fast_blur` :750, ch=1),
// Copyright (C) darktable developers, GPL-3.0-or-later; GPL-3 use from an
// AGPL-3.0 work is licence-compatible (AGPL-3.0 §13). Idea/formula
// transcription, not a copy. The interior fast-path summation ORDER
// (grouped by coefficient, gaussian.c:545-558) is replicated exactly:
// f32 addition is non-associative and dual-mask parity depends on it.

use rayon::prelude::*;

/// gaussian.c:90-125 — quadrant coefficients `kern[5*|dr| + |dc|]`,
/// radius² ≤ 4.5² locations only, normalised over the full 9x9.
pub fn gauss_9x9_coeffs(sigma: f32) -> [f32; 25] {
    let range = 4.5f32 * 4.5;
    let temp = -2.0 * sigma * sigma;
    let mut kernel = [[0.0f32; 9]; 9];
    let mut sum = 0.0f32;
    for k in -4i32..5 {
        for j in -4i32..5 {
            let rad = (k * k + j * j) as f32;
            if rad <= range {
                let v = (rad / temp).exp();
                kernel[(k + 4) as usize][(j + 4) as usize] = v;
                sum += v;
            }
        }
    }
    let mut coeffs = [0.0f32; 25];
    for k in 0..5 {
        for j in 0..5 {
            coeffs[5 * k + j] = kernel[k + 4][j + 4] / sum;
        }
    }
    coeffs
}

/// gaussian.c:514-585 — 9x9 convolution, interior fast-path with darktable's
/// exact coefficient-grouped summation, per-sample edge fallback, output
/// clamped to [min, max]. Row-parallel (pure per-pixel map).
pub fn gaussian_9x9_blur_1(
    inp: &[f32],
    out: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    min: f32,
    max: f32,
) {
    let kern = gauss_9x9_coeffs(sigma);
    let w1 = width as isize;
    let (w2, w3, w4) = (2 * w1, 3 * w1, 4 * w1);

    out.par_chunks_exact_mut(width)
        .enumerate()
        .for_each(|(row, orow)| {
            for (col, o) in orow.iter_mut().enumerate() {
                let i = (row * width + col) as isize;
                let p = |o: isize| inp[(i + o) as usize];
                let val = if col >= 4 && row >= 4 && col < width - 4 && row < height - 4 {
                    kern[14]
                        * (p(-w4 - 2)
                            + p(-w4 + 2)
                            + p(-w2 - 4)
                            + p(-w2 + 4)
                            + p(w2 - 4)
                            + p(w2 + 4)
                            + p(w4 - 2)
                            + p(w4 + 2))
                        + kern[9]
                            * (p(-w4 - 1)
                                + p(-w4 + 1)
                                + p(-w1 - 4)
                                + p(-w1 + 4)
                                + p(w1 - 4)
                                + p(w1 + 4)
                                + p(w4 - 1)
                                + p(w4 + 1))
                        + kern[4] * (p(-w4) + p(-4) + p(4) + p(w4))
                        + kern[18] * (p(-w3 - 3) + p(-w3 + 3) + p(w3 - 3) + p(w3 + 3))
                        + kern[13]
                            * (p(-w3 - 2)
                                + p(-w3 + 2)
                                + p(-w2 - 3)
                                + p(-w2 + 3)
                                + p(w2 - 3)
                                + p(w2 + 3)
                                + p(w3 - 2)
                                + p(w3 + 2))
                        + kern[8]
                            * (p(-w3 - 1)
                                + p(-w3 + 1)
                                + p(-w1 - 3)
                                + p(-w1 + 3)
                                + p(w1 - 3)
                                + p(w1 + 3)
                                + p(w3 - 1)
                                + p(w3 + 1))
                        + kern[3] * (p(-w3) + p(-3) + p(3) + p(w3))
                        + kern[12] * (p(-w2 - 2) + p(-w2 + 2) + p(w2 - 2) + p(w2 + 2))
                        + kern[7]
                            * (p(-w2 - 1)
                                + p(-w2 + 1)
                                + p(-w1 - 2)
                                + p(-w1 + 2)
                                + p(w1 - 2)
                                + p(w1 + 2)
                                + p(w2 - 1)
                                + p(w2 + 1))
                        + kern[2] * (p(-w2) + p(-2) + p(2) + p(w2))
                        + kern[6] * (p(-w1 - 1) + p(-w1 + 1) + p(w1 - 1) + p(w1 + 1))
                        + kern[1] * (p(-w1) + p(-1) + p(1) + p(w1))
                        + kern[0] * p(0)
                } else {
                    let mut val = 0.0f32;
                    for ir in -4i32..=4 {
                        let irow = row as i32 + ir;
                        if irow >= 0 && irow < height as i32 {
                            for ic in -4i32..=4 {
                                let icol = col as i32 + ic;
                                if icol >= 0 && icol < width as i32 {
                                    val += kern[(5 * ir.abs() + ic.abs()) as usize]
                                        * inp[irow as usize * width + icol as usize];
                                }
                            }
                        }
                    }
                    val
                };
                *o = val.clamp(min, max);
            }
        });
}
