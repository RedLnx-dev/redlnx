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
// Tetrahedral 3D-LUT lookup. It performs no primaries conversion: the caller
// defines the cube's input and output domains. Batch bakes map linear Rec.2020
// develop input to display-linear output; post-look cubes consume and produce
// display-linear sRGB at the display seam, through the sRGB transfer when the
// cube says it was authored on encoded values. Per-channel constants are hoisted
// out of the hot loop; no `powf` per pixel.

use rayon::prelude::*;

use super::{Lut3D, LutEncoding};
use crate::color::{srgb_decode, srgb_encode};
use crate::pipeline::LinearImage;

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn safe_inv(x: f32) -> f32 {
    if x.abs() < f32::EPSILON { 0.0 } else { 1.0 / x }
}

/// Apply `lut` to every pixel in place via tetrahedral interpolation.
///
/// Inputs are clamped to `[domain_min, domain_max]` before lookup — values
/// outside the cube's domain (e.g. linear highlights above `domain_max`)
/// saturate to the cube edge rather than extrapolating. Bake with a wider
/// domain (or after the tone map) when HDR headroom must be preserved.
///
/// A malformed cube (`size < 2` or `data.len() != size^3`) is a no-op rather
/// than a panic in the hot path.
pub fn apply_3d_lut(image: &mut LinearImage, lut: &Lut3D) {
    let Some(p) = LutParams::new(lut) else {
        return;
    };
    image.pixels.par_iter_mut().for_each(|px| {
        *px = p.sample(*px);
    });
}

/// Apply `lut` blended with the original by `weight` (`0.0` = no-op, `1.0` =
/// full [`apply_3d_lut`]). Per-pixel `out = lerp(original, lut(px), weight)`,
/// taken in the cube's own domain: a cube authored on sRGB-encoded values
/// blends there, so half the weight looks like half the look (a linear-light
/// blend gives a lifted black three quarters of its lift at 0.5).
///
/// `weight` is the look weight (`StylePrediction.look.weight`,
/// `LookLayer::weight`): how strongly an extracted scene LUT colours the frame.
/// It is clamped to `[0, 1]`; `0.0` returns without touching a pixel.
pub fn apply_3d_lut_weighted(image: &mut LinearImage, lut: &Lut3D, weight: f32) {
    let w = weight.clamp(0.0, 1.0);
    if w == 0.0 {
        return; // The look contributes nothing — leave the buffer untouched.
    }
    if w >= 1.0 {
        return apply_3d_lut(image, lut);
    }
    let Some(p) = LutParams::new(lut) else {
        return;
    };
    image.pixels.par_iter_mut().for_each(|px| {
        *px = p.sample_weighted(*px, w);
    });
}

/// Per-lookup constants hoisted out of the hot loop once, plus the tetrahedral
/// sample. Shared by [`apply_3d_lut`] and [`apply_3d_lut_weighted`] so the
/// interpolation math lives in exactly one place.
struct LutParams<'a> {
    n: usize,
    last: f32,
    nn: usize,
    min: [f32; 3],
    inv_range: [f32; 3],
    data: &'a [[f32; 3]],
    encoded: bool,
}

impl<'a> LutParams<'a> {
    /// `None` for a malformed cube (`size < 2` or `data.len() != size^3`) — the
    /// callers treat that as a no-op rather than panicking in the hot path.
    fn new(lut: &'a Lut3D) -> Option<Self> {
        let n = lut.size;
        if n < 2 || lut.data.len() != n * n * n {
            return None;
        }
        Some(Self {
            n,
            last: (n - 1) as f32,
            nn: n * n,
            min: lut.domain_min,
            // (v - min) * inv_range maps a channel onto [0, 1]; hoisted.
            inv_range: [
                safe_inv(lut.domain_max[0] - lut.domain_min[0]),
                safe_inv(lut.domain_max[1] - lut.domain_min[1]),
                safe_inv(lut.domain_max[2] - lut.domain_min[2]),
            ],
            data: &lut.data,
            encoded: lut.encoding == LutEncoding::Srgb,
        })
    }

    #[inline]
    fn sample(&self, px: [f32; 3]) -> [f32; 3] {
        if !self.encoded {
            return self.lookup(px);
        }
        let mapped = self.lookup(px.map(srgb_encode));
        mapped.map(srgb_decode)
    }

    #[inline]
    fn sample_weighted(&self, px: [f32; 3], weight: f32) -> [f32; 3] {
        if !self.encoded {
            return lerp3(px, self.lookup(px), weight);
        }
        let encoded = px.map(srgb_encode);
        lerp3(encoded, self.lookup(encoded), weight).map(srgb_decode)
    }

    #[inline]
    fn lookup(&self, px: [f32; 3]) -> [f32; 3] {
        let (n, last, nn, min, inv_range, data) = (
            self.n,
            self.last,
            self.nn,
            self.min,
            self.inv_range,
            self.data,
        );

        // Map each channel to a lattice coordinate in [0, n-1].
        let fr = ((px[0] - min[0]) * inv_range[0]).clamp(0.0, 1.0) * last;
        let fg = ((px[1] - min[1]) * inv_range[1]).clamp(0.0, 1.0) * last;
        let fb = ((px[2] - min[2]) * inv_range[2]).clamp(0.0, 1.0) * last;

        // Lower corner clamped to n-2 so the +1 neighbour stays in range;
        // a top-edge input then lands with frac == 1.0 on the upper corner.
        let r0 = (fr.floor() as usize).min(n - 2);
        let g0 = (fg.floor() as usize).min(n - 2);
        let b0 = (fb.floor() as usize).min(n - 2);
        let dr = fr - r0 as f32;
        let dg = fg - g0 as f32;
        let db = fb - b0 as f32;

        // Tetrahedral: the cell splits into six tetrahedra along its grey
        // diagonal, and a sample blends the four nodes of the one it falls in.
        // A grey input reads only diagonal nodes, so a cube that keeps greys
        // grey keeps them grey between nodes too, which trilinear does not.
        let i = r0 + g0 * n + b0 * nn;
        let c000 = data[i];
        let c111 = data[i + nn + n + 1];
        let (c1, c2, w0, w1, w2, w3) = if dr > dg {
            if dg > db {
                (data[i + 1], data[i + n + 1], 1.0 - dr, dr - dg, dg - db, db)
            } else if dr > db {
                (
                    data[i + 1],
                    data[i + nn + 1],
                    1.0 - dr,
                    dr - db,
                    db - dg,
                    dg,
                )
            } else {
                (
                    data[i + nn],
                    data[i + nn + 1],
                    1.0 - db,
                    db - dr,
                    dr - dg,
                    dg,
                )
            }
        } else if db > dg {
            (
                data[i + nn],
                data[i + nn + n],
                1.0 - db,
                db - dg,
                dg - dr,
                dr,
            )
        } else if db > dr {
            (
                data[i + n],
                data[i + nn + n],
                1.0 - dg,
                dg - db,
                db - dr,
                dr,
            )
        } else {
            (data[i + n], data[i + n + 1], 1.0 - dg, dg - dr, dr - db, db)
        };
        [0, 1, 2].map(|c| w0 * c000[c] + w1 * c1[c] + w2 * c2[c] + w3 * c111[c])
    }
}
