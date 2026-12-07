// File - point_curves.rs - master and R/G/B curves in display-linear ProPhoto D50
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
// Algorithm: `crs:ToneCurvePV2012` point mode — a master RGB point curve plus
// per-channel Red/Green/Blue point curves. Original
// RedLnx implementation; user curves use a bounded natural cubic spline, with a
// fixed sRGB transfer function on ProPhoto primaries. The master composes with
// the parametric curve and applies hue-preserving (measured on reference
// renders); the R/G/B curves apply per channel. The spline and flat
// extrapolation must match crates/app/ui/svelte/src/lib/point-curve.js, or the
// drawn curve stops being the rendered one.
// Outside [first, last] the LUT holds the border point's output flat (matte
// pedestal); no (0,0) or (1,1) is invented.
// Inspired by darktable's tonecurve.c (GPL-3.0+,
// https://github.com/darktable-org/darktable). NO darktable code is
// copied: tonecurve.c works in Lab (L/a/b curves) with Hermite splines
// and autoscale, a different model from RGB point curves. RedLnx code:
// AGPL-3.0.
//
// X-Trans-safe: a pixel-wise per-channel LUT with no spatial kernel.

use rayon::prelude::*;
use redlnx_common::{ToneCurvePoint, ToneCurveSettings, protect_tone_curve_endpoints};

use crate::color::{srgb_decode, srgb_encode};
use crate::pipeline::LinearImage;

const LUT_SIZE: usize = 1024;
const USER_LUT_SIZE: usize = 16384;
const IDENTITY_EPS: f32 = 1e-4;

/// Whether the list moves a pixel: an off-diagonal point, or a span that stops
/// short of [0,1] and therefore pedestals flat outside it. Identity skips the LUT.
fn is_non_identity(points: &[ToneCurvePoint]) -> bool {
    if points.len() < 2 {
        return false;
    }
    if points
        .iter()
        .any(|p| (p.output - p.input).abs() > IDENTITY_EPS)
    {
        return true;
    }
    let (first, last) = points.iter().fold((1.0_f32, 0.0_f32), |(lo, hi), p| {
        (lo.min(p.input), hi.max(p.input))
    });
    first > IDENTITY_EPS || last < 1.0 - IDENTITY_EPS
}

fn build_lut(points: &[ToneCurvePoint]) -> Vec<f32> {
    let protected = protect_tone_curve_endpoints(points);
    if protected.is_empty() {
        return (0..LUT_SIZE)
            .map(|i| i as f32 / (LUT_SIZE - 1) as f32)
            .collect();
    }
    // The one Fritsch-Carlson limiter lives in `crate::monotone`, shared with
    // the dehaze calibration curve so the two cannot drift.
    let knots: Vec<(f32, f32)> = protected.iter().map(|p| (p.input, p.output)).collect();
    let slopes = crate::monotone::monotone_slopes(&knots);
    (0..LUT_SIZE)
        .map(|i| {
            let x = i as f32 / (LUT_SIZE - 1) as f32;
            crate::monotone::interpolate_monotone(&knots, &slopes, x)
        })
        .collect()
}

#[inline]
fn sample_lut(lut: &[f32], x: f32) -> f32 {
    let n = lut.len();
    if n == 0 {
        return x;
    }
    let xi = x.clamp(0.0, 1.0) * (n - 1) as f32;
    let lo = xi.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    let t = xi - lo as f32;
    lut[lo] * (1.0 - t) + lut[hi] * t
}

/// Bake the whole per-channel transform — srgb_encode -> master ->
/// per-channel -> srgb_decode — into one `USER_LUT_SIZE + 1` table per channel,
/// indexed by the linear pixel value, so the kernel has no per-pixel
/// transcendentals (per-pixel encode/decode measured 318 ms against a <50 ms
/// budget). A value >1 maps through encode(1) = white.
///
/// `None` = every curve identity: the caller leaves the buffer untouched. Also
/// the identity predicate of the display-run planner (`curve::is_identity`);
/// both backends bake here.
pub(crate) fn baked_channel_luts(settings: &ToneCurveSettings) -> Option<[Vec<f32>; 3]> {
    bake_channels(settings, true)
}

/// The R, G and B curves alone: the display stack applies the master through
/// the hue-preserving tone table instead (`baked_tone_table`).
pub(crate) fn baked_rgb_luts(settings: &ToneCurveSettings) -> Option<[Vec<f32>; 3]> {
    bake_channels(settings, false)
}

fn bake_channels(settings: &ToneCurveSettings, with_master: bool) -> Option<[Vec<f32>; 3]> {
    let spline = |points: &[ToneCurvePoint]| {
        is_non_identity(points).then(|| {
            crate::spline::NaturalSpline::new(
                protect_tone_curve_endpoints(points)
                    .iter()
                    .map(|p| [p.input, p.output])
                    .collect(),
            )
        })
    };
    let master = spline(&settings.point_curve.points).filter(|_| with_master);
    let rgb = &settings.rgb_curves;
    let r_lut = spline(&rgb.red);
    let g_lut = spline(&rgb.green);
    let b_lut = spline(&rgb.blue);

    if master.is_none() && r_lut.is_none() && g_lut.is_none() && b_lut.is_none() {
        return None;
    }

    let per_ch = [r_lut.as_ref(), g_lut.as_ref(), b_lut.as_ref()];
    Some(std::array::from_fn(|c| {
        (0..=USER_LUT_SIZE)
            .map(|i| {
                let mut v = srgb_encode(i as f32 / USER_LUT_SIZE as f32);
                if let Some(m) = &master {
                    v = m.sample_flat(v);
                }
                if let Some(ch) = per_ch[c] {
                    v = ch.sample_flat(v);
                }
                srgb_decode(v)
            })
            .collect()
    }))
}

/// The tone curve composed from the parametric curve and then the master point
/// curve, as three `USER_LUT_SIZE + 1` tables laid end to end: a
/// linear value's sRGB encoding, its toned encoding, and the decoding of an
/// encoded value. `None` when both curves are the identity.
pub(crate) fn baked_tone_table(settings: &ToneCurveSettings) -> Option<Vec<f32>> {
    let parametric = super::parametric::ParametricShape::new(
        &super::parametric::ParametricParams::from_settings(&settings.parametric),
    );
    let points = &settings.point_curve.points;
    let master = is_non_identity(points).then(|| {
        crate::spline::NaturalSpline::new(
            protect_tone_curve_endpoints(points)
                .iter()
                .map(|p| [p.input, p.output])
                .collect(),
        )
    });
    if parametric.is_none() && master.is_none() {
        return None;
    }
    let linear = |i: usize| i as f32 / USER_LUT_SIZE as f32;
    let mut table = Vec::with_capacity(3 * (USER_LUT_SIZE + 1));
    table.extend((0..=USER_LUT_SIZE).map(|i| srgb_encode(linear(i))));
    table.extend((0..=USER_LUT_SIZE).map(|i| {
        let mut v = srgb_encode(linear(i));
        if let Some(shape) = &parametric {
            v = shape.sample(v as f64) as f32;
        }
        if let Some(master) = &master {
            v = master.sample_flat(v);
        }
        v
    }));
    table.extend((0..=USER_LUT_SIZE).map(|i| srgb_decode(linear(i))));
    Some(table)
}

/// Apply a `baked_tone_table` hue-preserving: on the sRGB-encoded axis, the
/// largest and smallest channels follow the curve and the middle one keeps its
/// place between them. Against reference renders of an S master: ΔE00 p95 0.3
/// in the common gamut (per-channel: 1.1). Values outside [0, 1] read the ends.
pub(crate) fn apply_tone_table(image: &mut LinearImage, table: &[f32]) {
    let n = table.len() / 3 - 1;
    image
        .pixels
        .par_iter_mut()
        .for_each(|px| *px = tone_pixel(*px, table, n));
}

fn tone_pixel(px: [f32; 3], table: &[f32], n: usize) -> [f32; 3] {
    let sample = |part: usize, v: f32| {
        let f = v.clamp(0.0, 1.0) * n as f32;
        let idx = (f as usize).min(n - 1);
        let at = part * (n + 1) + idx;
        table[at] + (f - idx as f32) * (table[at + 1] - table[at])
    };
    let [r, g, b] = px;
    // Indices of the largest, middle and smallest channel; the GPU arm orders
    // ties the same way.
    let (hi, mid, lo) = if r >= g {
        if g >= b {
            (0, 1, 2)
        } else if r >= b {
            (0, 2, 1)
        } else {
            (2, 0, 1)
        }
    } else if r >= b {
        (1, 0, 2)
    } else if g >= b {
        (1, 2, 0)
    } else {
        (2, 1, 0)
    };
    let (e_hi, e_mid, e_lo) = (sample(0, px[hi]), sample(0, px[mid]), sample(0, px[lo]));
    let (t_hi, t_lo) = (sample(1, px[hi]), sample(1, px[lo]));
    let t_mid = if e_hi > e_lo {
        t_lo + (t_hi - t_lo) * ((e_mid - e_lo) / (e_hi - e_lo))
    } else {
        t_lo
    };
    let mut out = [0.0; 3];
    out[hi] = sample(2, t_hi);
    out[mid] = sample(2, t_mid);
    out[lo] = sample(2, t_lo);
    out
}

/// Native profile curves retain their calibrated Hermite shape and resolution.
pub(crate) fn baked_profile_luts(settings: &ToneCurveSettings) -> [Vec<f32>; 3] {
    let encoded = build_lut(&settings.point_curve.points);
    let table: Vec<f32> = (0..=LUT_SIZE)
        .map(|i| {
            srgb_decode(sample_lut(
                &encoded,
                srgb_encode(i as f32 / LUT_SIZE as f32),
            ))
        })
        .collect();
    std::array::from_fn(|_| table.clone())
}

/// Apply the point curves to the display-linear ProPhoto D50 buffer, after the
/// CAM ODT: the domain the curve UI shows (pre-ODT the curve could not reach
/// scene > 1.0, display DN ~201 and above). Master first (same LUT on all
/// three channels), then per channel, both in sRGB-encoded space, then decode.
///
/// No-op when every curve is identity. `use_point_curve` is an XMP
/// compatibility marker, not a mode selector: parametric and point curves
/// compose, so every non-identity point curve is applied.
///
/// `preserve_headroom`: for a buffer with values >1, scale them by the curve's
/// gain at white instead of clamping to it. The display-referred seam passes
/// `false` (its buffer is [0,1]).
pub fn apply(image: &mut LinearImage, settings: &ToneCurveSettings, preserve_headroom: bool) {
    let Some(baked) = baked_channel_luts(settings) else {
        return;
    };
    apply_baked_channel_luts(image, &baked, preserve_headroom);
}

pub(crate) fn apply_baked_channel_luts(
    image: &mut LinearImage,
    baked: &[Vec<f32>; 3],
    preserve_headroom: bool,
) {
    let n = baked[0].len() - 1;
    let n_f = n as f32;

    image.pixels.par_iter_mut().for_each(|px| {
        for c in 0..3 {
            let v = px[c].max(0.0);
            if preserve_headroom && v > 1.0 {
                // `baked[c][n]` is the curve output at 1.0: continuous at
                // v = 1.0 with the LUT branch.
                px[c] = v * baked[c][n];
            } else {
                let f = v.min(1.0) * n_f;
                let idx = (f as usize).min(n - 1);
                let frac = f - idx as f32;
                let lut = &baked[c];
                px[c] = lut[idx] + frac * (lut[idx + 1] - lut[idx]);
            }
        }
    });
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "point_curves_tests.rs"]
mod tests;
