// File - vibrance_saturation.rs - `crs:` PV2012 Vibrance + Saturation in OkLCh on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: `crs:Vibrance` / `crs:Saturation` (Process Version 2012)
// behaviour (Vibrance = saturated/skin-protected chroma lift; Saturation =
// uniform chroma scale). Original RedLnx implementation.
// Inspired by darktable's vibrance.c (chroma-weighted lift idea), GPL-3.0+,
// https://github.com/darktable-org/darktable. No darktable code is copied
// (darktable's vibrance.c is Lab, deprecated, and boosts the already
// saturated pixels, which this lift spares). RedLnx code: AGPL-3.0.
//
// Working space: OkLCh from linear Rec.2020 via the shared `crate::oklab`
// kernel (Bjorn Ottosson Oklab, public-domain math). The transform is internal;
// the buffer stays scene-linear Rec.2020.
// C is perceptual chroma, the hue axis carries the skin-tone guard, and Oklab L
// stays fixed so perceptual lightness is preserved.

use wide::f32x8;

use crate::oklab::process_oklab_simd;
use crate::pipeline::LinearImage;

/// Vibrance + Saturation, each in `[-1.0, 1.0]`.
///
/// One operator owns both: Saturation is a uniform OkLCh chroma scale,
/// Vibrance the same scale weighted to spare already-saturated colours and
/// skin tones.
#[derive(Debug, Clone, Copy)]
pub struct VibranceSaturationParams {
    /// Smart chroma lift: strong on dull colours, gentle on already
    /// saturated ones, attenuated on skin-tone hues. `>0` lifts.
    pub vibrance: f32,
    /// Uniform chroma scale applied to every colour equally. `>0`
    /// saturates, `<0` desaturates, `-1` is fully achromatic.
    pub saturation: f32,
}

impl Default for VibranceSaturationParams {
    fn default() -> Self {
        // Identity default (darktable's vibrance.c defaults to 25).
        Self {
            vibrance: 0.0,
            saturation: 0.0,
        }
    }
}

use crate::operators::colour::skin_tone::{
    CHROMA_FLOOR, SKIN_ACCEPT_COS, SKIN_AXIS_A, SKIN_AXIS_B,
};

/// One coefficient per direction, measured on reference renders
/// (6 scenes, median Oklab-chroma delta of the export):
/// reference +50 lands at our +48, −50 at −50, −100 at ≈ −90.
///
/// The asymmetry is measured: the reference removes about half the median
/// chroma at −50 and nearly all at −100. At −100 a dull colour keeps ~8 % of
/// its chroma; unlike Saturation −100, the chroma and skin terms still spare
/// saturated and skin-hue pixels.
const VIBRANCE_POSITIVE_COEF: f32 = 0.68;
const VIBRANCE_NEGATIVE_COEF: f32 = 0.96;

/// The chroma multipliers the pixel loop consumes.
pub(crate) struct ChromaMultipliers {
    /// Uniform chroma scale from Saturation.
    pub saturation_scale: f32,
    /// Per-pixel Vibrance weight, added to `saturation_scale` after the
    /// chroma-decay and skin terms attenuate it.
    pub vibrance_extra: f32,
}

/// Resolve the sliders to their multipliers. The only place the sign branches
/// live; the GPU arm reads the same tuple.
pub(crate) fn chroma_multipliers(params: &VibranceSaturationParams) -> ChromaMultipliers {
    let vib = params.vibrance.clamp(-1.0, 1.0);
    let sat = params.saturation.clamp(-1.0, 1.0);
    ChromaMultipliers {
        // `1 + sat` both ways, measured on a hue x chroma x value atlas of
        // reference renders: dull colours gain 1.25 / 1.50 / 1.99 at
        // +25 / +50 / +100 and keep 0.75 / 0.50 / 0 at -25 / -50 / -100.
        saturation_scale: (1.0 + sat).max(0.0),
        vibrance_extra: vib
            * if vib >= 0.0 {
                VIBRANCE_POSITIVE_COEF
            } else {
                VIBRANCE_NEGATIVE_COEF
            },
    }
}

/// The identity gate of [`apply`], shared with callers that must know whether
/// this row writes (the GPU chain planner).
pub fn is_identity(params: &VibranceSaturationParams) -> bool {
    params.vibrance.clamp(-1.0, 1.0).abs() < 1e-4 && params.saturation.clamp(-1.0, 1.0).abs() < 1e-4
}

/// Apply Vibrance + Saturation (OkLCh) to the scene-linear Rec.2020 buffer.
/// Achromatic pixels are untouched and highlights are not clamped.
pub fn apply(image: &mut LinearImage, params: &VibranceSaturationParams) {
    if is_identity(params) {
        return; // identity no-op fast path
    }

    let multipliers = chroma_multipliers(params);
    let oklab_active = (multipliers.saturation_scale - 1.0).abs() >= 1e-4
        || multipliers.vibrance_extra.abs() >= 1e-4;
    if oklab_active {
        // new_chroma = chroma * (sat_scale + vib_extra * chroma_factor * skin).
        // chroma_factor decays from 1 at chroma 0 to 0 at chroma ~0.5, so Vibrance
        // spares the already-saturated pixels while Saturation scales every one.
        let sat_scale = f32x8::splat(multipliers.saturation_scale);
        let vib_extra = f32x8::splat(multipliers.vibrance_extra);
        let one = f32x8::splat(1.0);
        let zero = f32x8::splat(0.0);
        let eps = f32x8::splat(1e-6);
        let sk_a = f32x8::splat(SKIN_AXIS_A);
        let sk_b = f32x8::splat(SKIN_AXIS_B);
        let cos_half = f32x8::splat(SKIN_ACCEPT_COS);
        let inv_band = f32x8::splat(1.0 / (1.0 - SKIN_ACCEPT_COS));
        let p75 = f32x8::splat(0.75);
        let width = image.width as usize;
        let pushes_out = multipliers.saturation_scale > 1.0 || multipliers.vibrance_extra > 0.0;

        process_oklab_simd(&mut image.pixels, width, |big_l, a, b| {
            let chroma = (a * a + b * b).sqrt();
            let achromatic = eps.simd_ge(chroma);
            // Guard the division; real achromatic lanes are restored below.
            let safe_c = achromatic.select(one, chroma);
            let inv_chroma = one / safe_c;

            // Vibrance chroma decay: 1 at chroma 0, linearly to 0 at 0.5 (typical
            // in-gamut photo chroma tops out near 0.4). A multiplier, so the
            // per-pixel response stays bounded.
            let chroma_factor = (one - chroma * f32x8::splat(2.0)).max(zero).min(one);

            // Skin-hue wedge: 1 outside, down to 0.25 at the band centre.
            let cos_ang = (a * sk_a + b * sk_b) * inv_chroma;
            let dip = ((cos_ang - cos_half) * inv_band).max(zero).min(one);
            let inside = cos_ang.simd_ge(cos_half) & chroma.simd_ge(f32x8::splat(CHROMA_FLOOR));
            let skin = inside.select(one - p75 * dip, one);

            let mult = (sat_scale + vib_extra * chroma_factor * skin).max(zero);
            let mut new_chroma = (chroma * mult).max(zero);
            if pushes_out {
                new_chroma =
                    bound_to_ap1(big_l, a * inv_chroma, b * inv_chroma, chroma, new_chroma);
            }
            let ratio = new_chroma * inv_chroma;
            // Achromatic lanes: keep original (a, b); everyone else scales.
            let na = achromatic.select(a, a * ratio);
            let nb = achromatic.select(b, b * ratio);
            (big_l, na, nb) // L untouched = perceptual lightness preserved
        });
    }
}

/// The chroma a push may reach: soft-clipped toward the Oklab chroma at which the colour,
/// at its own lightness and hue, leaves AP1 — the gamut the Output Transform clamps to,
/// so a pushed colour arrives there instead of being clamped (which washes it out and
/// rectifies its noise). The knee sits at 80% of that chroma and never below the input
/// chroma, as `hsl_equalizer::gamut_map` does, so desaturation and colours the slider
/// does not push outward are untouched. `ua`, `ub` are the unit hue direction.
/// Mirrored in `shaders/colour_common.wgsl`.
fn bound_to_ap1(big_l: f32x8, ua: f32x8, ub: f32x8, chroma: f32x8, pushed: f32x8) -> f32x8 {
    // Past 1.25x the pushed chroma the knee lies above it: no need to search further.
    let boundary = ap1_chroma(big_l, ua, ub, pushed * f32x8::splat(1.25));
    ap1_knee(boundary, chroma, pushed)
}

/// The Oklab chroma at which the colour of lightness `big_l` and unit hue `(ua, ub)`
/// leaves AP1, searched up to `search`. A lane still inside AP1 at `search` is
/// `search` itself: the bisection runs only where the boundary is closer, so the
/// common colour far inside AP1 costs one conversion instead of fourteen.
fn ap1_chroma(big_l: f32x8, ua: f32x8, ub: f32x8, search: f32x8) -> f32x8 {
    use crate::color::LIN_REC2020_TO_AP1 as M;
    let zero = f32x8::splat(0.0);
    let half = f32x8::splat(0.5);
    let inside_at = |chroma: f32x8| {
        let (r, g, b) = crate::oklab::oklab_to_linear_rgb_x8(big_l, ua * chroma, ub * chroma);
        let channel = |row: [f32; 3]| {
            f32x8::splat(row[0]) * r + f32x8::splat(row[1]) * g + f32x8::splat(row[2]) * b
        };
        channel(M[0]).simd_ge(zero) & channel(M[1]).simd_ge(zero) & channel(M[2]).simd_ge(zero)
    };
    let clear = inside_at(search);
    if clear.all() {
        return search;
    }
    let mut lo = zero;
    let mut hi = search;
    for _ in 0..14 {
        let mid = (lo + hi) * half;
        let inside = inside_at(mid);
        lo = inside.select(mid, lo);
        hi = inside.select(hi, mid);
    }
    clear.select(search, lo)
}

/// The soft clip of [`bound_to_ap1`]: `pushed` eased toward `boundary`, the knee at 80%
/// of it and never below `before`. Shared with the Output Transform's colourfulness
/// bound (`cam_jmh::bound_m_to_ap1_x8`). Mirrored in `shaders/colour_common.wgsl`.
pub(crate) fn ap1_knee(boundary: f32x8, before: f32x8, pushed: f32x8) -> f32x8 {
    let soft = (boundary * f32x8::splat(0.8)).max(before);
    let hard = boundary.max(before);
    let norm = hard - soft;
    let over = pushed.simd_gt(soft) & norm.simd_gt(f32x8::splat(0.0));
    let safe_norm = over.select(norm, f32x8::splat(1.0));
    let clipped = soft + (f32x8::splat(1.0) - (-(pushed - soft) / safe_norm).exp()) * norm;
    over.select(clipped, pushed.min(hard.max(soft)))
}

/// The Oklab `(a, b)` of a colour another tool pushed, its chroma bounded as
/// [`bound_to_ap1`] at its own lightness and hue; `before` is its chroma ahead of the
/// push. That floor stops at AP1 at the colour's new lightness and hue: a tool that
/// moves those can carry a colour across the boundary without raising its chroma.
/// Lanes the bound leaves alone come back bit for bit. Mirrored in
/// `shaders/colour_common.wgsl`.
pub(crate) fn bound_ab_to_ap1(big_l: f32x8, a: f32x8, b: f32x8, before: f32x8) -> (f32x8, f32x8) {
    let one = f32x8::splat(1.0);
    let chroma = (a * a + b * b).sqrt();
    let coloured = chroma.simd_gt(f32x8::splat(1e-6));
    let inv = one / coloured.select(chroma, one);
    let boundary = ap1_chroma(big_l, a * inv, b * inv, chroma * f32x8::splat(1.25));
    let bounded = ap1_knee(boundary, before.min(boundary), chroma);
    let ratio = (coloured & bounded.simd_lt(chroma)).select(bounded * inv, one);
    (a * ratio, b * ratio)
}

/// A push in working RGB from `from` to `to`, eased toward the point where its line
/// leaves AP1 with the knee of [`ap1_knee`], measured along the push (0 at `from`, 1 at
/// `to`). For the tools that push in RGB or YCbCr: there a push past AP1 can leave the
/// spectral locus, where Oklab lightness collapses and the Oklab bound would darken the
/// colour. The exit is read on the line past `to` too: a push that ends just inside AP1
/// is eased like one that ends just outside, so a gradient crossing the boundary keeps
/// no step. A channel already below zero at `from` does not hold the push back; a push
/// that stays clear of the knee comes back bit for bit. The boundary is taken 2^-14 of
/// the push inside, about where the bisection of [`bound_to_ap1`] lands, so a push far
/// past AP1 does not settle on it and round to just outside. Mirrored in
/// `shaders/colour_common.wgsl`.
pub(crate) fn bound_push_to_ap1(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    use crate::color::{LIN_REC2020_TO_AP1, mat3_mul_vec3};
    let start = mat3_mul_vec3(&LIN_REC2020_TO_AP1, from);
    let end = mat3_mul_vec3(&LIN_REC2020_TO_AP1, to);
    let exit = (0..3)
        .filter(|&c| start[c] >= 0.0 && end[c] < start[c])
        .map(|c| start[c] / (start[c] - end[c]) - 1.0 / 16384.0)
        .fold(f32::INFINITY, f32::min)
        .max(0.0);
    if exit * 0.8 >= 1.0 {
        return to;
    }
    let t = ap1_knee(f32x8::splat(exit), f32x8::splat(0.0), f32x8::splat(1.0)).to_array()[0];
    std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t)
}
