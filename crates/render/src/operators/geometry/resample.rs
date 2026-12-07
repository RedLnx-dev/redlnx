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

use rayon::prelude::*;

/// Output tile edge, in pixels. Measured against 128 / 256; 64 is the
/// best for the shared resample path.
pub const TILE: usize = 64;

/// The six normalised Lanczos3 taps at offsets -2..=3 from the floor, for a
/// fraction `t` in [0, 1). sin(pi (t - i)) = (-1)^i sin(pi t) and the
/// third-argument sine comes by angle subtraction, as in the GPU kernels
/// (lens_warp.wgsl, resample.wgsl).
#[inline]
fn lanczos3_weights(t: f32) -> [f32; 6] {
    use std::f32::consts::PI;
    const COS_I: [f32; 6] = [-0.5, 0.5, 1.0, 0.5, -0.5, -1.0];
    const SIN_I: [f32; 6] = [
        -0.866_025_4,
        -0.866_025_4,
        0.0,
        0.866_025_4,
        0.866_025_4,
        0.0,
    ];
    let s = (PI * t).sin();
    let s3 = (PI * t / 3.0).sin();
    let c3 = (PI * t / 3.0).cos();
    let mut weights = [1.0_f32; 6];
    for (k, weight) in weights.iter_mut().enumerate() {
        let d = t - (k as f32 - 2.0);
        if d.abs() > 1e-6 {
            let parity = if k % 2 == 0 { 1.0 } else { -1.0 };
            *weight = 3.0 * parity * s * (s3 * COS_I[k] - c3 * SIN_I[k]) / (PI * PI * d * d);
        }
    }
    let total: f32 = weights.iter().sum();
    weights.map(|weight| weight / total)
}

/// Clamp-to-edge Lanczos3 sample of `channels` of `src` at `(fx, fy)`, the
/// position clamped to the frame. Each channel stays inside the range of its
/// four nearest samples so a hard edge does not ring: on a scene-linear
/// highlight the lobes would throw dark and bright halos, and the clamp also
/// keeps a high-freq pattern (an X-Trans maze) from passing its own extremes.
#[inline]
pub(crate) fn sample_lanczos3<const C: usize>(
    src: &[[f32; 3]],
    w: usize,
    h: usize,
    fx: f32,
    fy: f32,
    channels: [usize; C],
) -> [f32; C] {
    let fx = fx.clamp(0.0, w as f32 - 1.0);
    let fy = fy.clamp(0.0, h as f32 - 1.0);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let wx = lanczos3_weights(fx - x0 as f32);
    let wy = lanczos3_weights(fy - y0 as f32);
    let cols: [usize; 6] = std::array::from_fn(|i| (x0 + i).saturating_sub(2).min(w - 1));
    let rows: [usize; 6] = std::array::from_fn(|j| (y0 + j).saturating_sub(2).min(h - 1) * w);
    let mut sum = [0.0_f32; C];
    for (row, weight_y) in rows.iter().zip(wy) {
        let mut line = [0.0_f32; C];
        for (col, weight_x) in cols.iter().zip(wx) {
            let pixel = &src[row + col];
            for (value, &c) in line.iter_mut().zip(&channels) {
                *value += pixel[c] * weight_x;
            }
        }
        for (total, value) in sum.iter_mut().zip(line) {
            *total += value * weight_y;
        }
    }
    let nearest = [
        src[rows[2] + cols[2]],
        src[rows[2] + cols[3]],
        src[rows[3] + cols[2]],
        src[rows[3] + cols[3]],
    ];
    // max/min rather than clamp: the shaders' clamp, and no panic on NaN taps.
    std::array::from_fn(|slot| {
        let c = channels[slot];
        let lo = nearest
            .iter()
            .fold(f32::INFINITY, |lo, pixel| lo.min(pixel[c]));
        let hi = nearest
            .iter()
            .fold(f32::NEG_INFINITY, |hi, pixel| hi.max(pixel[c]));
        sum[slot].max(lo).min(hi)
    })
}

/// Fill an output image by visiting cache-sized output tiles. The caller owns
/// the exact per-pixel inverse-map / resample math; this only changes the order
/// in which independent output pixels are produced.
pub fn fill_tiled<F>(out: &mut [[f32; 3]], width: usize, height: usize, f: F)
where
    F: Fn(usize, usize) -> [f32; 3] + Sync,
{
    if width == 0 || height == 0 {
        return;
    }
    debug_assert_eq!(out.len(), width * height);
    out.par_chunks_mut(width * TILE)
        .enumerate()
        .for_each(|(band_idx, band)| {
            let y0 = band_idx * TILE;
            let rows = band.len() / width;
            for x0 in (0..width).step_by(TILE) {
                let x1 = (x0 + TILE).min(width);
                for local_y in 0..rows {
                    let y = y0 + local_y;
                    let row = &mut band[local_y * width..(local_y + 1) * width];
                    for (x, px) in row.iter_mut().enumerate().take(x1).skip(x0) {
                        *px = f(x, y);
                    }
                }
            }
        });
}
