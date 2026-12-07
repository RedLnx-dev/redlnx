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
// À-trous stationary wavelet transform: multi-scale decomposition for the
// contrast equalizer (Mood panel).
//
// Idea ported from darktable's `src/iop/atrous.c` + `src/common/dwt.c`
// (GPL-3.0-or-later, https://github.com/darktable-org/darktable), absorbed into
// AGPL. No darktable code is copied:
// this is the classic B3-spline à-trous scheme (Starck / Murtagh / Bijaoui,
// "Image Processing and Data Analysis") with darktable's edge-aware idea, a
// bilateral luma range weight on the low-pass so strong edges stay in the
// coarse layer (no halos). RedLnx code: AGPL-3.0.
//
// Exact reconstruction: each detail plane is `c_s - lowpass(c_s)`, so
// `residual + Σ details == input` up to f32 sum order. The caller guarantees an
// exact OFF with an all-neutral early return.

use rayon::prelude::*;

/// B3-spline à-trous low-pass taps `[1, 4, 6, 4, 1] / 16` (same as darktable's
/// `dwt.c`). Separable: rows, then columns.
const B3: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];

/// The tap offsets `[-2, -1, 0, 1, 2]` before the à-trous hole-spacing (`2^scale`)
/// is applied.
const TAP_OFFSET: [i32; 5] = [-2, -1, 0, 1, 2];

/// An à-trous decomposition of one f32 plane: `num_scales` detail planes
/// (finest first) plus the coarsest residual low-pass. `residual + Σ details`
/// reconstructs the input.
pub struct AtrousPyramid {
    /// `details[s]` is the band-pass at octave `s` (finest = `s = 0`). Length
    /// `num_scales`, each `w * h`.
    pub details: Vec<Vec<f32>>,
    /// Coarsest low-pass (the running approximation after the last scale).
    pub residual: Vec<f32>,
    pub w: usize,
    pub h: usize,
}

impl AtrousPyramid {
    /// Number of detail octaves.
    pub fn num_scales(&self) -> usize {
        self.details.len()
    }
}

/// Decompose `plane` into `num_scales` à-trous detail octaves + a residual.
///
/// `edge_sigma` (luma units): `Some(σ)` weights the taps by
/// `exp(-(Δv)² / (2σ²))` so hard edges stay in the coarse layer; `None` is
/// plain B3. Borders clamp to edge, as `filters::gaussian_blur_exact`.
pub fn decompose(
    plane: &[f32],
    w: usize,
    h: usize,
    num_scales: usize,
    edge_sigma: Option<f32>,
) -> AtrousPyramid {
    debug_assert_eq!(plane.len(), w * h);
    let mut coarse = plane.to_vec();
    let mut details = Vec::with_capacity(num_scales);
    for scale in 0..num_scales {
        let low = lowpass(&coarse, w, h, scale, edge_sigma);
        // detail = current approximation - its low-pass (band-pass at this octave)
        let detail: Vec<f32> = coarse
            .par_iter()
            .zip(low.par_iter())
            .map(|(c, l)| c - l)
            .collect();
        details.push(detail);
        coarse = low;
    }
    AtrousPyramid {
        details,
        residual: coarse,
        w,
        h,
    }
}

/// Separable B3 à-trous low-pass at octave `scale` (hole spacing `2^scale`):
/// rows then columns.
fn lowpass(src: &[f32], w: usize, h: usize, scale: usize, edge_sigma: Option<f32>) -> Vec<f32> {
    let step = 1i32 << scale;
    let inv_2sig2 = edge_sigma.map(|s| {
        let s = s.max(1.0e-6);
        1.0 / (2.0 * s * s)
    });
    let tmp = pass(src, w, h, step, inv_2sig2, Axis::Horizontal);
    pass(&tmp, w, h, step, inv_2sig2, Axis::Vertical)
}

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

/// One separable à-trous pass along `axis`, parallel over rows.
/// `inv_2sig2 = Some(1/(2σ²))` engages the range weight.
fn pass(
    src: &[f32],
    w: usize,
    h: usize,
    step: i32,
    inv_2sig2: Option<f32>,
    axis: Axis,
) -> Vec<f32> {
    let mut out = vec![0.0_f32; w * h];
    let wi = w as i32;
    let hi = h as i32;
    out.par_chunks_mut(w).enumerate().for_each(|(y, orow)| {
        let y = y as i32;
        for x in 0..wi {
            let center = src[(y as usize) * w + x as usize];
            let mut acc = 0.0_f32;
            let mut wsum = 0.0_f32;
            for k in 0..5 {
                let (sx, sy) = match axis {
                    Axis::Horizontal => ((x + TAP_OFFSET[k] * step).clamp(0, wi - 1), y),
                    Axis::Vertical => (x, (y + TAP_OFFSET[k] * step).clamp(0, hi - 1)),
                };
                let v = src[(sy as usize) * w + sx as usize];
                let mut wt = B3[k];
                if let Some(inv) = inv_2sig2 {
                    let d = v - center;
                    wt *= (-(d * d) * inv).exp();
                }
                acc += wt * v;
                wsum += wt;
            }
            // wsum is ≥ B3[2] = 6/16 (the centre tap, whose range weight is 1),
            // so the division is always well-posed.
            orow[x as usize] = acc / wsum;
        }
    });
    out
}

#[cfg(test)]
#[path = "wavelet_tests.rs"]
mod tests;
