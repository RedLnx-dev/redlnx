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
// Colour smoothing — faithful port of darktable
// src/iop/demosaicing/basics.c:91-146 (`color_smoothing`), Copyright (C)
// darktable developers, GPL-3.0-or-later; GPL-3 use from an AGPL-3.0 work is
// licence-compatible (AGPL-3.0 §13). Idea/formula transcription, not a copy.
//
// Per pass and per colour c in {R, B}: each interior pixel gets
// c = max(0, median9(c − G over the 3x3) + G), where the c taps are the
// values at pass start. The two planar R-G / B-G difference fields are
// snapshotted together, then both colours update in one row pass. Eight adjacent
// medians use portable AVX2-width vectors; borders and the tail stay scalar.

use rayon::prelude::*;
use wide::f32x8;

/// darktable `DT_DEMOSAIC_SMOOTH_2` — the dual demosaic's pass count.
pub const SMOOTH_2: usize = 2;

// basics.c:88-89 SWAPmed sort network — exact 9-element median. Branchless
// min/max (bit-identical to the compare-and-swap on this data: differences
// of finite samples, never NaN).
fn median9(med: &mut [f32; 9]) -> f32 {
    let mut swap = |i: usize, j: usize| {
        let (lo, hi) = (med[i].min(med[j]), med[i].max(med[j]));
        med[i] = lo;
        med[j] = hi;
    };
    for (i, j) in [
        (1, 2),
        (4, 5),
        (7, 8),
        (0, 1),
        (3, 4),
        (6, 7),
        (1, 2),
        (4, 5),
        (7, 8),
        (0, 3),
        (5, 8),
        (4, 7),
        (3, 6),
        (1, 4),
        (2, 5),
        (4, 7),
        (4, 2),
        (6, 4),
        (4, 2),
    ] {
        swap(i, j);
    }
    med[4]
}

#[inline]
fn load8(values: &[f32], start: usize) -> f32x8 {
    f32x8::from(<[f32; 8]>::try_from(&values[start..start + 8]).unwrap())
}

#[inline]
fn median9x8(mut med: [f32x8; 9]) -> f32x8 {
    for (i, j) in [
        (1, 2),
        (4, 5),
        (7, 8),
        (0, 1),
        (3, 4),
        (6, 7),
        (1, 2),
        (4, 5),
        (7, 8),
        (0, 3),
        (5, 8),
        (4, 7),
        (3, 6),
        (1, 4),
        (2, 5),
        (4, 7),
        (4, 2),
        (6, 4),
        (4, 2),
    ] {
        let lo = med[i].min(med[j]);
        let hi = med[i].max(med[j]);
        med[i] = lo;
        med[j] = hi;
    }
    med[4]
}

/// `color_smoothing(out, width, height, num_passes)` on a 4-wide RGBX buffer.
/// Bit-identical to darktable's in-place OMP loop (see module header).
pub fn color_smoothing(out: &mut [f32], width: usize, height: usize, num_passes: usize) {
    if width < 3 || height < 3 {
        return;
    }
    let pixels = width * height;
    let mut rg = vec![0.0f32; pixels];
    let mut bg = vec![0.0f32; pixels];
    for _ in 0..num_passes {
        rg.par_iter_mut()
            .zip(bg.par_iter_mut())
            .zip(out.par_chunks_exact(4))
            .for_each(|((r, b), px)| {
                *r = px[0] - px[1];
                *b = px[2] - px[1];
            });

        out.par_chunks_exact_mut(4 * width)
            .enumerate()
            .skip(1)
            .take(height - 2)
            .for_each(|(y, row)| {
                let mut x = 1usize;
                while x + 7 < width - 1 {
                    let starts = [
                        (y - 1) * width + x - 1,
                        (y - 1) * width + x,
                        (y - 1) * width + x + 1,
                        y * width + x - 1,
                        y * width + x,
                        y * width + x + 1,
                        (y + 1) * width + x - 1,
                        (y + 1) * width + x,
                        (y + 1) * width + x + 1,
                    ];
                    let rmed = median9x8(starts.map(|start| load8(&rg, start)));
                    let bmed = median9x8(starts.map(|start| load8(&bg, start)));
                    let green = f32x8::from(std::array::from_fn(|lane| row[4 * (x + lane) + 1]));
                    let rv = (rmed + green).max(f32x8::ZERO).to_array();
                    let bv = (bmed + green).max(f32x8::ZERO).to_array();
                    for lane in 0..8 {
                        row[4 * (x + lane)] = rv[lane];
                        row[4 * (x + lane) + 2] = bv[lane];
                    }
                    x += 8;
                }
                while x < width - 1 {
                    let mut rmed = [0.0f32; 9];
                    let mut bmed = [0.0f32; 9];
                    let mut k = 0;
                    for yy in y - 1..=y + 1 {
                        for xx in x - 1..=x + 1 {
                            let idx = yy * width + xx;
                            rmed[k] = rg[idx];
                            bmed[k] = bg[idx];
                            k += 1;
                        }
                    }
                    let green = row[4 * x + 1];
                    row[4 * x] = (median9(&mut rmed) + green).max(0.0);
                    row[4 * x + 2] = (median9(&mut bmed) + green).max(0.0);
                    x += 1;
                }
            });
    }
}
