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
// cam_odt.rs — ACES 2.0 Output Transform stages over the JMh kernel (cam_jmh.rs).
//
// The three ODT stages that run between RGB_to_JMh and JMh_to_RGB(limit):
//   tonescale(J) → chroma_compress(M) → gamut_compress(J,M @ constant h),
// then JMh → linear output RGB → encode. Target: input = linear Rec.2020/D65,
// peak = 100. The adapting white is D65, the input's white; the ≤6 DN chroma
// divergence from ACES-D60 is intended.
//
// The limit gamut is a parameter: `OdtLimitProfile` carries the
// cusp/hue/upper-hull tables and the CAM16-c → RGB matrix of one output profile,
// resolved once per frame. The profile-free entry points stay sRGB and
// bit-identical.
//
// Provenance: port of aces-core 5ac93ba `Lib.Academy.OutputTransform.ctl` +
// `Lib.Academy.Tonescale.ctl`. Constants, tables and the end-to-end golden come
// from an f64 oracle (round-trip ~1e-15), baked into `cam_odt_tables.rs`; this
// f32 port matches the golden to the epsilon in the tests.
//
// Invariants:
//   1. The transport closes with JMh_to_RGB(limit): the output uses the limit
//      profile's `CAM16_c_to_RGB` matrix, not the kernel's Rec.2020 one.
//   2. The toe k1/k2/k3 are per-pixel (from sat/sat_thr/compr + nJ/snJ), never
//      baked.
//   3. The three tables carry different conventions, baked as-is: cusp M already
//      ×1.0324, reach_M raw, upper hull already gamma_inv. No factor is
//      re-applied here.
//
// `AAB_TO_CONE_RESPONSE` is the kernel's matrix at full precision; the kernel's
// literals are shorter, so the two are not merged.
//
// Look layer: `TUNING_ACES` is the faithful port, locked against the goldens
// (`output_transform_fwd`, `output_transform_matches_golden`). The SIMD
// transport (pipeline and preview) runs `TUNING_REDLNX`: the same math with two
// overrides tuned by eye:
//   1. Mid lift: ACES puts mid-grey at ~0.10 display-linear (cinema 10 nits);
//      RedLnx lifts it to `MID_DISPLAY_TARGET`. See `redlnx_mid_lift`.
//   2. Highlight chroma: `COMPR_REDLNX` < `COMPR` keeps a little residual
//      chroma where ACES drives bright colour fully achromatic.

#![allow(clippy::excessive_precision)]

// Shared CAM primitives from the kernel, renamed to the ODT's aliases.
// MODEL_GAMMA_INV doubles as the ODT γ_inv.
use super::cam_jmh::{
    CAM_NL_OFFSET, DEG_TO_RAD, J_SCALE, MODEL_GAMMA as CZ, MODEL_GAMMA_INV, POST_ADAPT_EXP,
    POST_ADAPT_EXP_INV, linear_rec2020_to_jmh, linear_rec2020_to_jmh_x8,
    post_adapt_inv as pa_inv_s, post_adapt_inv_x8 as pa_inv_s_x8, powf_pos_x8, rvm, rvm_x8,
};
use super::cam_odt_tables::OdtLimitProfile;
use crate::color::OutputProfile;
// The unified tone curve drives the J-axis from the six tone levers.
use super::tone_curve_lut::UnifiedToneCurve;
// One highlight-ceiling shape for the shoulder and the chroma blend after it,
// shared by the scalar, x8 and LUT transports.
use super::tone_shoulder::{
    SHOULDER_KNEE, shoulder_ptw_weight, shoulder_ptw_weight_x8, shoulder_remap, shoulder_remap_x8,
};
use rayon::prelude::*;
use wide::f32x8;

#[cfg(feature = "render-audit")]
pub mod profile;

// --- J↔Y scalars specific to the ODT (init_JMhParams). `REF_LUMINANCE` also
//     normalises the display output of `tone_curve_unified.rs`. ---
pub(crate) const REF_LUMINANCE: f32 = 100.0;
const F_L_N: f32 = 0.007937005275461673; // :954
const A_W_J: f32 = 0.032368026251385518; // :974
const INV_A_W_J: f32 = 30.89468576902167; // :996

// --- Tonescale, peak=100 (Tonescale.ctl:30-96; s_2/u_2/m_2 derived from
//     init_TSParams, verified by the golden) ---
const TS_N_R: f32 = 100.0;
const TS_G: f32 = 1.15;
const TS_T1: f32 = 0.04;
const TS_S2: f32 = 0.9198582541782887;
const TS_M2: f32 = 1.047103762443455;

// --- ODT params, peak=100 / limit=sRGB (init_ODTParams :1632-1672) ---
const LIMIT_J_MAX: f32 = 100.0; // Y_to_J(peak) :1648
const SAT: f32 = 1.30; // :1653
const SAT_THR: f32 = 0.005; // :1654
const COMPR: f32 = 2.40; // :1655
const CHROMA_COMPRESS_SCALE: f32 = 1.0000530626195414; // :1656
const MID_J: f32 = 34.09653482038493; // :1659
const FOCUS_DIST: f32 = 1.35; // :1660
const LOWER_HULL_GAMMA_INV: f32 = 0.8771929824561404; // :1662

// --- Gamut compression raw coeffs (OutputTransform.ctl:81-90) ---
const SMOOTH_CUSPS: f32 = 0.12; // :81 (smooth_m=0.27 already baked in cusp M)
const CUSP_MID_BLEND: f32 = 1.3; // :83
const FOCUS_GAIN_BLEND: f32 = 0.3; // :85
const COMPRESSION_THRESHOLD: f32 = 0.75; // :90

// --- RedLnx look overrides (tuned by eye, not ACES). `MID_SCENE` is also the
//     contrast pivot of `tone_curve_unified.rs`. ---
pub(crate) const MID_SCENE: f32 = 0.18; // scene-linear 18% grey
/// Display-linear value the γ mid lift pins mid-grey to (ACES: ~0.10). 0.205 is
/// the mid of the former Lottes tone map: it minimises the per-percentile luma
/// delta against that map. γ<1 pinned at
/// black and white, so the white point and highlight roll-off do not move.
const MID_DISPLAY_TARGET: f32 = 0.205;
/// Path-to-white strength on the shipped path, 0.90 × `COMPR`: keeps a little
/// colour in bright highlights. Toward `COMPR` gives whiter highlights. Tuned by
/// eye.
const COMPR_REDLNX: f32 = 2.16;

/// ACES-canonical or RedLnx look, threaded through `tonemap_and_compress_fwd` /
/// `chroma_compress_fwd` so the ACES math stays testable against the goldens.
#[derive(Clone, Copy)]
struct OdtTuning {
    /// `false` = ACES mid; `true` = RedLnx mid lift.
    mid_lift: bool,
    /// Chroma-compression strength (path-to-white). `COMPR` = ACES-canonical.
    compr: f32,
}
/// Faithful ACES 2.0 — locked against the oracle goldens.
const TUNING_ACES: OdtTuning = OdtTuning {
    mid_lift: false,
    compr: COMPR,
};
/// Shipped RedLnx look: mid lift, residual highlight chroma.
const TUNING_REDLNX: OdtTuning = OdtTuning {
    mid_lift: true,
    compr: COMPR_REDLNX,
};

// --- Aab→cone, row-form (CTL `v @ M`). Primary-independent: RGB_wc collapses
//     to F_L_n·Y_w on all channels, so A_w and this inverse hold for every limit
//     gamut; the per-profile half is `OdtLimitProfile::cam16c_to_rgb`. ---
const AAB_TO_CONE_RESPONSE: [[f32; 3]; 3] = [
    [
        0.03236802625138551,
        0.03236802625138551,
        0.03236802625138552,
    ],
    [
        2.076576402356707e-05,
        -4.102504599777884e-05,
        -1.0129640987105888e-05,
    ],
    [
        1.3260620928574982e-05,
        -1.2017437716521078e-05,
        -0.0002900760828125777,
    ],
];
// === scalar primitives ==============================================

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + t * (b - a)
}

// The kernel has only the signed post-adapt pair (imported as `pa_inv_s`);
// the unsigned forms below serve the J↔Y conversions.

/// Unsigned post-adapt fwd / inv (the `_…` CTL forms, :185-197), used by J↔Y.
#[inline]
fn pa_fwd_u(x: f32) -> f32 {
    let t = x.powf(POST_ADAPT_EXP);
    t / (CAM_NL_OFFSET + t)
}
#[inline]
fn pa_inv_u(ra: f32) -> f32 {
    let r = ra.min(0.99);
    ((CAM_NL_OFFSET * r) / (1.0 - r)).powf(POST_ADAPT_EXP_INV)
}

/// J → luminance Y (nits). Primary-independent (:236-241).
#[inline]
fn j_to_y(j: f32) -> f32 {
    let a = (j.abs() / J_SCALE).powf(MODEL_GAMMA_INV); // J_to_Achromatic_n
    pa_inv_u(A_W_J * a) / F_L_N // _A_to_Y
}
/// luminance Y (nits) → J. Primary-independent (:244-251).
#[inline]
fn y_to_j(y: f32) -> f32 {
    let ra = pa_fwd_u(y.abs() * F_L_N);
    (J_SCALE * (ra * INV_A_W_J).powf(CZ)).copysign(y)
}

#[inline]
fn powf_tone_x8(base: f32x8, exp: f32) -> f32x8 {
    powf_pos_x8(base, exp)
}

#[inline]
fn pa_fwd_u_x8(x: f32x8) -> f32x8 {
    let t = powf_tone_x8(x, POST_ADAPT_EXP);
    t / (f32x8::splat(CAM_NL_OFFSET) + t)
}

#[inline]
fn pa_inv_u_x8(ra: f32x8) -> f32x8 {
    let r = ra.min(f32x8::splat(0.99));
    let fly = (f32x8::splat(CAM_NL_OFFSET) * r) / (f32x8::splat(1.0) - r);
    powf_tone_x8(fly, POST_ADAPT_EXP_INV)
}

#[inline]
fn j_to_y_x8(j: f32x8) -> f32x8 {
    let a = powf_tone_x8(j.abs() / f32x8::splat(J_SCALE), MODEL_GAMMA_INV);
    pa_inv_u_x8(f32x8::splat(A_W_J) * a) / f32x8::splat(F_L_N)
}

#[inline]
fn y_to_j_x8(y: f32x8) -> f32x8 {
    let ra = pa_fwd_u_x8(y.abs() * f32x8::splat(F_L_N));
    (f32x8::splat(J_SCALE) * powf_tone_x8(ra * f32x8::splat(INV_A_W_J), CZ)).copysign(y)
}

// === stage 1: tonescale (Tonescale.ctl:82-96) =======================

#[inline]
pub fn tonescale_fwd(x: f32) -> f32 {
    let f = TS_M2 * (x.max(0.0) / (x + TS_S2)).powf(TS_G);
    (f * f / (f + TS_T1)).max(0.0) * TS_N_R
}

// === RedLnx mid lift (over the tonescale output) =====================

/// γ for the mid lift, derived from the tonescale so `MID_SCENE` lands exactly
/// on `MID_DISPLAY_TARGET`: γ = ln(target)/ln(ACES mid), ACES mid =
/// `tonescale_fwd(0.18)/n_r` (≈ 0.10002 ⇒ γ ≈ 0.6882).
fn mid_lift_gamma() -> f32 {
    static G: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *G.get_or_init(|| {
        let aces_mid = tonescale_fwd(MID_SCENE) / TS_N_R;
        MID_DISPLAY_TARGET.ln() / aces_mid.ln()
    })
}

/// RedLnx tone lift over the tonescale's display luminance (nits), pinned at 0
/// and 100 nits so the white point and highlight roll-off never move: a γ<1
/// power (`MID_DISPLAY_TARGET`) raises shadows and the mid and softens the
/// approach to white without clipping.
///
/// The unified tone curve reuses this function: at neutral levers it must be
/// bit-identical to the shipped tonescale-J.
#[inline]
pub(crate) fn redlnx_mid_lift(y_nits: f32) -> f32 {
    REF_LUMINANCE * (y_nits / REF_LUMINANCE).max(0.0).powf(mid_lift_gamma())
}

#[derive(Clone, Copy)]
struct ShoulderLuminance {
    pre_shoulder_nits: f32,
    display_nits: f32,
}

#[inline]
fn shoulder_luminance(pre_shoulder_nits: f32) -> ShoulderLuminance {
    let g = pre_shoulder_nits / REF_LUMINANCE;
    if g <= SHOULDER_KNEE {
        return ShoulderLuminance {
            pre_shoulder_nits,
            display_nits: pre_shoulder_nits,
        };
    }
    ShoulderLuminance {
        pre_shoulder_nits,
        display_nits: REF_LUMINANCE * shoulder_remap(g),
    }
}

#[derive(Clone, Copy)]
struct ShoulderLuminanceX8 {
    pre_shoulder_nits: f32x8,
    display_nits: f32x8,
}

#[inline]
fn shoulder_luminance_x8(pre_shoulder_nits: f32x8) -> ShoulderLuminanceX8 {
    let g = pre_shoulder_nits / f32x8::splat(REF_LUMINANCE);
    let remapped = f32x8::splat(REF_LUMINANCE) * shoulder_remap_x8(g);
    ShoulderLuminanceX8 {
        pre_shoulder_nits,
        display_nits: g
            .simd_le(f32x8::splat(SHOULDER_KNEE))
            .select(pre_shoulder_nits, remapped),
    }
}

/// Path-to-white reference J on the shipped path. Under the shoulder knee it is
/// the un-lifted J, so the mid lift brightens skin and mids without pushing them
/// into highlight desaturation (which de-warms skin). Across the shoulder it
/// hands over to the lifted J, so what the shoulder takes to white reads white.
/// Keyed by the pre-shoulder luminance so tone and chroma do not share a
/// plateau.
#[inline]
fn shoulder_ptw_j(luminance: ShoulderLuminance, ptw_nits: f32, j_display: f32) -> f32 {
    let luminance_key = luminance.pre_shoulder_nits / REF_LUMINANCE;
    let w = shoulder_ptw_weight(luminance_key);
    lerp(y_to_j(ptw_nits), j_display, w)
}

#[inline]
fn shoulder_ptw_j_x8(luminance: ShoulderLuminanceX8, ptw_nits: f32x8, j_display: f32x8) -> f32x8 {
    let luminance_key = luminance.pre_shoulder_nits / f32x8::splat(REF_LUMINANCE);
    let w = shoulder_ptw_weight_x8(luminance_key);
    let unlifted = y_to_j_x8(ptw_nits);
    unlifted + w * (j_display - unlifted)
}

// === table indexing (OutputTransform.ctl) ===========================

#[inline]
fn wrap360(deg: f32) -> f32 {
    let y = deg % 360.0;
    if y < 0.0 { y + 360.0 } else { y }
}
#[inline]
fn hue_position_in_uniform_table(h: f32, size: usize) -> usize {
    (wrap360(h) / 360.0 * size as f32) as usize
}

/// reach_M_from_table (:350-358) — uniform-hue lerp.
#[inline]
fn reach_m_from_table(h: f32, limit: &OdtLimitProfile) -> f32 {
    let base = hue_position_in_uniform_table(h, 360);
    let t = h - base as f32;
    let i_lo = base + 1; // baseIndex
    lerp(limit.reach_m[i_lo], limit.reach_m[i_lo + 1], t)
}

/// The cusp search's fixed point: smallest `i ∈ [1, 361]` with `h ≤ hue[i]`
/// (clamped at the ends). Pure bisection — the probe order does not affect it.
#[inline]
fn cusp_interval_search(h: f32, limit: &OdtLimitProfile) -> usize {
    let mut low_i: i32 = 0;
    let mut high_i: i32 = 1 + 360; // baseIndex + tableSize
    let mut i: i32 = hue_position_in_uniform_table(h, 360) as i32 + 1;
    while low_i + 1 < high_i {
        if h > limit.cusps[i as usize][2] {
            low_i = i;
        } else {
            high_i = i;
        }
        i = (low_i + high_i) / 2; // integer midpoint (trunc)
    }
    high_i as usize
}

/// Direct-indexed twin of [`cusp_interval_search`] for `h ∈ [0, 360)`: the
/// partition is monotone in `h`, so it lies in `[lut[⌊h⌋], lut[⌊h⌋+1]]`; the
/// scan uses the SAME comparison ⇒ bit-identical interval selection.
#[inline]
fn cusp_interval_from_lut(h: f32, limit: &OdtLimitProfile) -> usize {
    let d = h as usize;
    let mut i = limit.cusp_hue_partition[d] as usize;
    let hi = limit.cusp_hue_partition[d + 1] as usize;
    while i < hi && h > limit.cusps[i][2] {
        i += 1;
    }
    i
}

/// cusp_from_table (:776-808) — direct-indexed lookup on the (non-uniform)
/// cusp hues; falls back to the bisection off the wrapped range (wrap360 can
/// land exactly on 360.0) so the selected interval is always the search's.
#[inline]
fn cusp_from_table(h: f32, limit: &OdtLimitProfile) -> [f32; 2] {
    let high_i = if (0.0..360.0).contains(&h) {
        cusp_interval_from_lut(h, limit)
    } else {
        cusp_interval_search(h, limit)
    };
    let lo = limit.cusps[high_i - 1];
    let hi = limit.cusps[high_i];
    let t = (h - lo[2]) / (hi[2] - lo[2]);
    [lerp(lo[0], hi[0], t), lerp(lo[1], hi[1], t)]
}

/// lookup_hue_interval (:810-838) — narrowed binary search on TABLE_hues.
#[inline]
fn lookup_hue_interval(h: f32, limit: &OdtLimitProfile) -> usize {
    let i0 = 1 + hue_position_in_uniform_table(h, 362) as i32; // baseIndex + pos(totalTableSize)
    let range = limit.hue_linearity_search_range;
    let mut i_lo: i32 = 1.max(i0 + range[0]);
    let mut i_hi: i32 = (1 + 360).min(i0 + range[1]);
    let mut i = i0;
    while i_lo + 1 < i_hi {
        if h > limit.hues[i as usize] {
            i_lo = i;
        } else {
            i_hi = i;
        }
        i = (i_lo + i_hi) / 2;
    }
    i_hi.max(1) as usize
}

// === stage 2: chroma compression (OutputTransform.ctl:387-490) =======

/// chroma_compress_norm (:412-432) — fixed Fourier-3 in hue, coeffs inline (:424-430).
#[inline]
fn chroma_compress_norm(h: f32) -> f32 {
    let hr = h * DEG_TO_RAD;
    let a = hr.cos();
    let b = hr.sin();
    let cos2 = a * a - b * b;
    let sin2 = 2.0 * a * b;
    let cos3 = 4.0 * a * a * a - 3.0 * a;
    let sin3 = 3.0 * b - 4.0 * b * b * b;
    let m = 11.34072 * a + 16.46899 * cos2 + 7.88380 * cos3 + 14.66441 * b - 6.37224 * sin2
        + 9.19364 * sin3
        + 77.12896;
    m * CHROMA_COMPRESS_SCALE
}

/// toe remap (:387-409); k1/k2 are per-pixel (invariant 2).
#[inline]
fn toe(x: f32, limit: f32, k1_in: f32, k2_in: f32, invert: bool) -> f32 {
    if x > limit {
        return x;
    }
    let k2 = k2_in.max(0.001);
    let k1 = (k1_in * k1_in + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    if invert {
        (x * x + k1 * x) / (k3 * (x + k2))
    } else {
        let minus_b = k3 * x - k1;
        let minus_c = k2 * k3 * x;
        0.5 * (minus_b + (minus_b * minus_b + 4.0 * minus_c).sqrt())
    }
}

#[inline]
fn toe_x8(x: f32x8, limit: f32x8, k1_in: f32x8, k2_in: f32x8, invert: bool) -> f32x8 {
    let k2 = k2_in.max(f32x8::splat(0.001));
    let k1 = (k1_in * k1_in + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    let remapped = if invert {
        (x * x + k1 * x) / (k3 * (x + k2))
    } else {
        let minus_b = k3 * x - k1;
        let minus_c = k2 * k3 * x;
        f32x8::splat(0.5) * (minus_b + (minus_b * minus_b + f32x8::splat(4.0) * minus_c).sqrt())
    };
    x.simd_gt(limit).select(x, remapped)
}

/// chroma_compress_fwd (:440-490). `tonemapped_j` = J after the tonescale
/// (lifted on the RedLnx path); `ptw_j` = J for the path-to-white (toe B), equal
/// to `tonemapped_j` on the ACES path and [`shoulder_ptw_j`] on the RedLnx one.
/// `t.compr` is the path-to-white strength; the rest is the ACES math.
#[inline]
fn chroma_compress_fwd(
    jmh: [f32; 3],
    tonemapped_j: f32,
    ptw_j: f32,
    t: OdtTuning,
    limit: &OdtLimitProfile,
) -> [f32; 3] {
    let (j, m, h) = (jmh[0], jmh[1], jmh[2]);
    let mut m_compr = m;
    if m != 0.0 {
        let nj = tonemapped_j / LIMIT_J_MAX;
        let snj = (1.0 - nj).max(0.0);
        let mnorm = chroma_compress_norm(h);
        let reach_limit = nj.powf(MODEL_GAMMA_INV) * reach_m_from_table(h, limit) / mnorm;
        let toe_limit = reach_limit - 0.001;
        let toe_snj_sat = snj * SAT;
        let toe_sqrt_nj_sat_thr = (nj * nj + SAT_THR).sqrt();
        // Path-to-white (toe B) at `ptw_j`; identical to the port on the ACES path.
        let ptw_nj = (ptw_j / LIMIT_J_MAX).clamp(0.0, 1.0);
        let ptw_snj = (1.0 - ptw_nj).max(0.0);
        let toe_nj_compr = ptw_nj * t.compr;
        m_compr = m * (tonemapped_j / j).powf(MODEL_GAMMA_INV);
        m_compr /= mnorm;
        m_compr = reach_limit
            - toe(
                reach_limit - m_compr,
                toe_limit,
                toe_snj_sat,
                toe_sqrt_nj_sat_thr,
                false,
            );
        m_compr = toe(m_compr, reach_limit, toe_nj_compr, ptw_snj, false);
        m_compr *= mnorm;
    }
    [tonemapped_j, m_compr, h]
}

#[inline]
fn chroma_compress_fwd_x8(
    j: f32x8,
    m: f32x8,
    h: f32x8,
    tonemapped_j: f32x8,
    ptw_j: f32x8,
    t: OdtTuning,
    limit: &OdtLimitProfile,
) -> (f32x8, f32x8, f32x8) {
    let h_array = h.to_array();
    let mnorm = f32x8::from(h_array.map(chroma_compress_norm));
    let reach = f32x8::from(h_array.map(|hue| reach_m_from_table(hue, limit)));
    let nj = tonemapped_j / f32x8::splat(LIMIT_J_MAX);
    let snj = (f32x8::splat(1.0) - nj).max(f32x8::splat(0.0));
    let limit = powf_tone_x8(nj, MODEL_GAMMA_INV) * reach / mnorm;
    let toe_limit = limit - f32x8::splat(0.001);
    let toe_snj_sat = snj * f32x8::splat(SAT);
    let toe_sqrt_nj_sat_thr = (nj * nj + f32x8::splat(SAT_THR)).sqrt();
    let ptw_nj = (ptw_j / f32x8::splat(LIMIT_J_MAX))
        .max(f32x8::splat(0.0))
        .min(f32x8::splat(1.0));
    let ptw_snj = (f32x8::splat(1.0) - ptw_nj).max(f32x8::splat(0.0));
    let toe_nj_compr = ptw_nj * f32x8::splat(t.compr);
    let mut compressed = m * powf_tone_x8(tonemapped_j / j, MODEL_GAMMA_INV) / mnorm;
    compressed = limit
        - toe_x8(
            limit - compressed,
            toe_limit,
            toe_snj_sat,
            toe_sqrt_nj_sat_thr,
            false,
        );
    compressed = toe_x8(compressed, limit, toe_nj_compr, ptw_snj, false);
    compressed *= mnorm;
    let zero_chroma = m.simd_eq(f32x8::splat(0.0));
    (tonemapped_j, zero_chroma.select(m, compressed), h)
}

/// tonemap_and_compress_fwd (:526-542): tonescale(J) then chroma_compress(M).
/// With `t.mid_lift` the display luminance is lifted before re-encoding to J, so
/// the chroma and gamut stages run at the lifted brightness and mids keep their
/// saturation. Hue is untouched.
#[inline]
fn tonemap_and_compress_fwd(jmh: [f32; 3], t: OdtTuning, limit: &OdtLimitProfile) -> [f32; 3] {
    let linear = j_to_y(jmh[0]) / REF_LUMINANCE;
    let tonemapped_y = tonescale_fwd(linear);
    let shaped_y = if t.mid_lift {
        redlnx_mid_lift(tonemapped_y)
    } else {
        tonemapped_y
    };
    let luminance = if t.mid_lift {
        shoulder_luminance(shaped_y)
    } else {
        ShoulderLuminance {
            pre_shoulder_nits: shaped_y,
            display_nits: shaped_y,
        }
    };
    let j_ts = y_to_j(luminance.display_nits);
    let ptw_j = if t.mid_lift {
        shoulder_ptw_j(luminance, tonemapped_y, j_ts)
    } else {
        j_ts
    };
    chroma_compress_fwd(jmh, j_ts, ptw_j, t, limit)
}

// === stage 3: gamut compression (OutputTransform.ctl:562-918) ========

#[inline]
fn get_focus_gain(j: f32, analytical_threshold: f32) -> f32 {
    let mut gain = LIMIT_J_MAX * FOCUS_DIST;
    if j > analytical_threshold {
        let mut ga = ((LIMIT_J_MAX - analytical_threshold) / (LIMIT_J_MAX - j).max(0.0001)).log10();
        ga = ga * ga + 1.0;
        gain *= ga;
    }
    gain
}

#[inline]
fn solve_j_intersect(j: f32, m: f32, focus_j: f32, slope_gain: f32) -> f32 {
    let m_scaled = m / slope_gain;
    let a = m_scaled / focus_j;
    if j < focus_j {
        let b = 1.0 - m_scaled;
        let c = -j;
        let root = (b * b - 4.0 * a * c).sqrt();
        -2.0 * c / (b + root)
    } else {
        let b = -(1.0 + m_scaled + LIMIT_J_MAX * a);
        let c = LIMIT_J_MAX * m_scaled + j;
        let root = (b * b - 4.0 * a * c).sqrt();
        -2.0 * c / (b - root)
    }
}

#[inline]
fn compute_compression_vector_slope(intersect_j: f32, focus_j: f32, slope_gain: f32) -> f32 {
    let d = if intersect_j < focus_j {
        intersect_j
    } else {
        LIMIT_J_MAX - intersect_j
    };
    d * (intersect_j - focus_j) / (focus_j * slope_gain)
}

#[inline]
fn smin_scaled(a: f32, b: f32, scale_ref: f32) -> f32 {
    let s = SMOOTH_CUSPS * scale_ref;
    let h = (s - (a - b).abs()).max(0.0) / s;
    a.min(b) - h * h * h * s * (1.0 / 6.0)
}

#[inline]
fn estimate_line_and_boundary_intersection_m(
    j_axis_intersect: f32,
    slope: f32,
    inv_gamma: f32,
    j_max: f32,
    m_max: f32,
    j_ref: f32,
) -> f32 {
    let normalised_j = j_axis_intersect / j_ref;
    let shifted = j_ref * normalised_j.powf(inv_gamma);
    shifted * m_max / (j_max - slope * m_max)
}

#[inline]
fn find_gamut_boundary_intersection(
    jm_cusp: [f32; 2],
    gamma_top_inv: f32,
    gamma_bottom_inv: f32,
    j_intersect_source: f32,
    slope: f32,
    j_intersect_cusp: f32,
) -> f32 {
    let m_lower = estimate_line_and_boundary_intersection_m(
        j_intersect_source,
        slope,
        gamma_bottom_inv,
        jm_cusp[0],
        jm_cusp[1],
        j_intersect_cusp,
    );
    // Upper hull is flipped about J_max and the slope negated.
    let f_jic = LIMIT_J_MAX - j_intersect_cusp;
    let f_jis = LIMIT_J_MAX - j_intersect_source;
    let f_cusp_j = LIMIT_J_MAX - jm_cusp[0];
    let m_upper = estimate_line_and_boundary_intersection_m(
        f_jis,
        -slope,
        gamma_top_inv,
        f_cusp_j,
        jm_cusp[1],
        f_jic,
    );
    smin_scaled(m_lower, m_upper, jm_cusp[1])
}

#[inline]
fn reinhard_remap(scale: f32, nd: f32, invert: bool) -> f32 {
    if invert {
        if nd >= 1.0 {
            scale
        } else {
            scale * -(nd / (nd - 1.0))
        }
    } else {
        scale * nd / (1.0 + nd)
    }
}

#[inline]
fn remap_m(m: f32, gamut_boundary_m: f32, reach_boundary_m: f32, invert: bool) -> f32 {
    let boundary_ratio = gamut_boundary_m / reach_boundary_m;
    let proportion = boundary_ratio.max(COMPRESSION_THRESHOLD);
    let threshold = proportion * gamut_boundary_m;
    if m <= threshold || proportion >= 1.0 {
        return m;
    }
    let m_offset = m - threshold;
    let gamut_offset = gamut_boundary_m - threshold;
    let reach_offset = reach_boundary_m - threshold;
    let scale = reach_offset / ((reach_offset / gamut_offset) - 1.0);
    let nd = m_offset / scale;
    threshold + reinhard_remap(scale, nd, invert)
}

#[inline]
fn compute_focus_j(cusp_j: f32) -> f32 {
    lerp(
        cusp_j,
        MID_J,
        (CUSP_MID_BLEND - cusp_j / LIMIT_J_MAX).min(1.0),
    )
}

struct Hdp {
    jm_cusp: [f32; 2],
    gamma_top_inv: f32,
    gamma_bottom_inv: f32,
    focus_j: f32,
    analytical_threshold: f32,
}

/// init_HueDependentGamutParams (:850-864).
#[inline]
fn init_hue_dependent_gamut_params(h: f32, limit: &OdtLimitProfile) -> Hdp {
    let i_hi = lookup_hue_interval(h, limit);
    let t = h - limit.hues[i_hi - 1]; // interpolation_weight (:840), NOT normalised
    let jm_cusp = cusp_from_table(h, limit);
    let gamma_top_inv = lerp(
        limit.upper_hull_gamma[i_hi - 1],
        limit.upper_hull_gamma[i_hi],
        t,
    );
    let cusp_j = jm_cusp[0];
    Hdp {
        jm_cusp,
        gamma_top_inv,
        gamma_bottom_inv: LOWER_HULL_GAMMA_INV,
        focus_j: compute_focus_j(cusp_j),
        analytical_threshold: lerp(cusp_j, LIMIT_J_MAX, FOCUS_GAIN_BLEND),
    }
}

/// compress_gamut (:728-774) — forward only here (`invert = false`).
#[inline]
fn compress_gamut(jmh: [f32; 3], jx: f32, hdp: &Hdp, limit: &OdtLimitProfile) -> [f32; 3] {
    let (j, m, h) = (jmh[0], jmh[1], jmh[2]);
    let slope_gain = get_focus_gain(jx, hdp.analytical_threshold);
    let j_is = solve_j_intersect(j, m, hdp.focus_j, slope_gain);
    let gamut_slope = compute_compression_vector_slope(j_is, hdp.focus_j, slope_gain);
    let j_ic = solve_j_intersect(hdp.jm_cusp[0], hdp.jm_cusp[1], hdp.focus_j, slope_gain);
    let gamut_boundary_m = find_gamut_boundary_intersection(
        hdp.jm_cusp,
        hdp.gamma_top_inv,
        hdp.gamma_bottom_inv,
        j_is,
        gamut_slope,
        j_ic,
    );
    if gamut_boundary_m <= 0.0 {
        return [j, 0.0, h];
    }
    let reach_max_m = reach_m_from_table(h, limit);
    let reach_boundary_m = estimate_line_and_boundary_intersection_m(
        j_is,
        gamut_slope,
        MODEL_GAMMA_INV,
        LIMIT_J_MAX,
        reach_max_m,
        LIMIT_J_MAX,
    );
    let remapped_m = remap_m(m, gamut_boundary_m, reach_boundary_m, false);
    [j_is + remapped_m * gamut_slope, remapped_m, h]
}

/// gamut_compress_fwd (:866-888). Hue is held constant.
#[inline]
fn gamut_compress_fwd(jmh: [f32; 3], limit: &OdtLimitProfile) -> [f32; 3] {
    let (j, m, h) = (jmh[0], jmh[1], jmh[2]);
    if j <= 0.0 {
        return [0.0, 0.0, h];
    }
    if m < 0.0 || j > LIMIT_J_MAX {
        return [j, 0.0, h];
    }
    let hdp = init_hue_dependent_gamut_params(h, limit);
    compress_gamut(jmh, j, &hdp, limit)
}

// === output: JMh → linear output RGB (limit primaries) + encode =====

/// JMh → the limit profile's display-linear RGB through the limit
/// `CAM16_c_to_RGB` matrix (invariant 1). No OETF here: the encoders own that.
#[inline]
fn jmh_to_linear_output(j: f32, m: f32, h: f32, limit: &OdtLimitProfile) -> [f32; 3] {
    let hr = h * DEG_TO_RAD;
    let a = (j / J_SCALE).powf(MODEL_GAMMA_INV);
    let aab = [a, m * hr.cos(), m * hr.sin()];
    let rgb_a = rvm(aab, &AAB_TO_CONE_RESPONSE);
    let rgb_m = [pa_inv_s(rgb_a[0]), pa_inv_s(rgb_a[1]), pa_inv_s(rgb_a[2])];
    rvm(rgb_m, limit.cam16c_to_rgb)
}

// sRGB OETF lives in `color.rs`; re-exported for existing callers.
pub use crate::color::srgb_encode;

/// `p.ts.forward_limit = 8 * r_hit`, the upper bound of the clamp at peak 100 nit.
const AP1_CLAMP_UPPER: f32 = 1024.0;

/// The CTL's first step, `clamp_AP0_to_AP1(aces, 0., forward_limit)`: a colour
/// the camera matrix put beyond the spectral locus would reach the CAM as A <= 0
/// (black) or past the gamut compressor's reach. AP1 is only the clamp's gamut;
/// the white stays D65.
pub(crate) fn clamp_to_ap1(rgb: [f32; 3]) -> [f32; 3] {
    use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1, mat3_mul_vec3};
    let ap1 = mat3_mul_vec3(&LIN_REC2020_TO_AP1, rgb);
    if ap1.iter().all(|&c| (0.0..=AP1_CLAMP_UPPER).contains(&c)) {
        return rgb;
    }
    mat3_mul_vec3(
        &AP1_TO_LIN_REC2020,
        ap1.map(|c| c.clamp(0.0, AP1_CLAMP_UPPER)),
    )
}

/// [`clamp_to_ap1`] on 8 lanes: a lane inside the clamp comes back bit for bit.
fn clamp_to_ap1_x8(r: f32x8, g: f32x8, b: f32x8) -> (f32x8, f32x8, f32x8) {
    use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1};
    let mul = |m: &[[f32; 3]; 3], (r, g, b): (f32x8, f32x8, f32x8)| {
        let row = |i: usize| {
            f32x8::splat(m[i][0]) * r + f32x8::splat(m[i][1]) * g + f32x8::splat(m[i][2]) * b
        };
        (row(0), row(1), row(2))
    };
    let (zero, upper) = (f32x8::splat(0.0), f32x8::splat(AP1_CLAMP_UPPER));
    let ap1 = mul(&LIN_REC2020_TO_AP1, (r, g, b));
    let within = |c: f32x8| c.simd_ge(zero) & c.simd_le(upper);
    let inside = within(ap1.0) & within(ap1.1) & within(ap1.2);
    if inside.all() {
        return (r, g, b);
    }
    let clamp = |c: f32x8| c.max(zero).min(upper);
    let back = mul(
        &AP1_TO_LIN_REC2020,
        (clamp(ap1.0), clamp(ap1.1), clamp(ap1.2)),
    );
    (
        inside.select(r, back.0),
        inside.select(g, back.1),
        inside.select(b, back.2),
    )
}

/// Full forward Output Transform, scalar, pure ACES 2.0 (`TUNING_ACES`),
/// closing on `profile`: linear Rec.2020 → the profile's linear display RGB,
/// unclamped. Locked against the oracle goldens; the shipped look is the SIMD
/// transport's.
pub fn output_transform_fwd_for_profile(
    r: f32,
    g: f32,
    b: f32,
    profile: OutputProfile,
) -> [f32; 3] {
    let limit = OdtLimitProfile::for_output(profile);
    let [r, g, b] = clamp_to_ap1([r, g, b]);
    let jmh = linear_rec2020_to_jmh(r, g, b);
    let tc = tonemap_and_compress_fwd(jmh, TUNING_ACES, limit);
    let gc = gamut_compress_fwd(tc, limit);
    jmh_to_linear_output(gc[0], gc[1], gc[2], limit)
}

/// sRGB [`output_transform_fwd_for_profile`]. Apply [`srgb_encode`] for display.
pub fn output_transform_fwd(r: f32, g: f32, b: f32) -> [f32; 3] {
    output_transform_fwd_for_profile(r, g, b, OutputProfile::Srgb)
}

// === SIMD =============================================================
//
// `rvm_x8`, `powf_pos_x8` and `pa_inv_s_x8` come from cam_jmh; lane width
// and no-AVX2 behaviour are documented there.

/// SIMD tonescale fwd (8 lanes), twin of [`tonescale_fwd`].
#[inline]
pub fn tonescale_fwd_x8(x: f32x8) -> f32x8 {
    let zero = f32x8::splat(0.0);
    let num = x.max(zero) / (x + f32x8::splat(TS_S2));
    let f = f32x8::splat(TS_M2) * powf_pos_x8(num, TS_G);
    (f * f / (f + f32x8::splat(TS_T1))).max(zero) * f32x8::splat(TS_N_R)
}

#[inline]
fn redlnx_mid_lift_x8(y_nits: f32x8) -> f32x8 {
    let g = powf_tone_x8(
        (y_nits / f32x8::splat(REF_LUMINANCE)).max(f32x8::splat(0.0)),
        mid_lift_gamma(),
    );
    f32x8::splat(REF_LUMINANCE) * g
}

/// JMh → the limit profile's display-linear RGB, 8 lanes.
#[inline]
fn jmh_to_linear_output_x8(
    j: f32x8,
    m: f32x8,
    h: f32x8,
    limit: &OdtLimitProfile,
) -> (f32x8, f32x8, f32x8) {
    let hr = h * f32x8::splat(DEG_TO_RAD);
    let a = powf_pos_x8(j * f32x8::splat(1.0 / J_SCALE), MODEL_GAMMA_INV);
    let (s, c) = hr.sin_cos();
    let aa = m * c;
    let bb = m * s;
    let (ra0, ra1, ra2) = rvm_x8(a, aa, bb, &AAB_TO_CONE_RESPONSE);
    let m0 = pa_inv_s_x8(ra0);
    let m1 = pa_inv_s_x8(ra1);
    let m2 = pa_inv_s_x8(ra2);
    rvm_x8(m0, m1, m2, limit.cam16c_to_rgb)
}

// === SIMD gamut compression =========================================
//
// Exactness contract: every op is IEEE-exact per lane (mul/add/div/sqrt/
// min/max/abs/blend, in the scalar order) or a per-lane call into the same
// scalar libm (`log10`/`powf`), so the x8 path is bit-identical to
// `gamut_compress_fwd` and the quantized export does not change.

#[inline]
fn get_focus_gain_x8(j: f32x8, analytical_threshold: f32x8) -> f32x8 {
    let gain = f32x8::splat(LIMIT_J_MAX * FOCUS_DIST);
    let hot = j.simd_gt(analytical_threshold);
    if !hot.any() {
        return gain;
    }
    let j_arr = j.to_array();
    let thr_arr = analytical_threshold.to_array();
    let mut ga_arr = [0.0_f32; 8];
    for lane in 0..8 {
        if j_arr[lane] > thr_arr[lane] {
            ga_arr[lane] =
                ((LIMIT_J_MAX - thr_arr[lane]) / (LIMIT_J_MAX - j_arr[lane]).max(0.0001)).log10();
        }
    }
    let ga = f32x8::from(ga_arr);
    hot.select(gain * (ga * ga + f32x8::splat(1.0)), gain)
}

#[inline]
fn solve_j_intersect_x8(j: f32x8, m: f32x8, focus_j: f32x8, slope_gain: f32x8) -> f32x8 {
    let m_scaled = m / slope_gain;
    let a = m_scaled / focus_j;
    let l = f32x8::splat(LIMIT_J_MAX);
    let b_lo = f32x8::splat(1.0) - m_scaled;
    let c_lo = -j;
    let root_lo = (b_lo * b_lo - f32x8::splat(4.0) * a * c_lo).sqrt();
    let below = f32x8::splat(-2.0) * c_lo / (b_lo + root_lo);
    let b_hi = -(f32x8::splat(1.0) + m_scaled + l * a);
    let c_hi = l * m_scaled + j;
    let root_hi = (b_hi * b_hi - f32x8::splat(4.0) * a * c_hi).sqrt();
    let above = f32x8::splat(-2.0) * c_hi / (b_hi - root_hi);
    j.simd_lt(focus_j).select(below, above)
}

#[inline]
fn compression_vector_slope_x8(intersect_j: f32x8, focus_j: f32x8, slope_gain: f32x8) -> f32x8 {
    let d = intersect_j
        .simd_lt(focus_j)
        .select(intersect_j, f32x8::splat(LIMIT_J_MAX) - intersect_j);
    d * (intersect_j - focus_j) / (focus_j * slope_gain)
}

#[inline]
fn smin_scaled_x8(a: f32x8, b: f32x8, scale_ref: f32x8) -> f32x8 {
    let s = f32x8::splat(SMOOTH_CUSPS) * scale_ref;
    let h = (s - (a - b).abs()).max(f32x8::splat(0.0)) / s;
    a.min(b) - h * h * h * s * f32x8::splat(1.0 / 6.0)
}

#[inline]
fn boundary_m_x8(
    j_axis_intersect: f32x8,
    slope: f32x8,
    inv_gamma: f32x8,
    j_max: f32x8,
    m_max: f32x8,
    j_ref: f32x8,
) -> f32x8 {
    let normalised = (j_axis_intersect / j_ref).to_array();
    let exp = inv_gamma.to_array();
    let powed = f32x8::from(std::array::from_fn::<f32, 8, _>(|lane| {
        normalised[lane].powf(exp[lane])
    }));
    let shifted = j_ref * powed;
    shifted * m_max / (j_max - slope * m_max)
}

#[inline]
fn remap_m_x8(m: f32x8, gamut_m: f32x8, reach_m: f32x8) -> f32x8 {
    let proportion = (gamut_m / reach_m).max(f32x8::splat(COMPRESSION_THRESHOLD));
    let threshold = proportion * gamut_m;
    let identity = m.simd_le(threshold) | proportion.simd_ge(f32x8::splat(1.0));
    let gamut_offset = gamut_m - threshold;
    let reach_offset = reach_m - threshold;
    let scale = reach_offset / (reach_offset / gamut_offset - f32x8::splat(1.0));
    let nd = (m - threshold) / scale;
    let remapped = threshold + scale * nd / (f32x8::splat(1.0) + nd);
    identity.select(m, remapped)
}

/// [`gamut_compress_fwd`] ×8, bit-identical to it (exactness contract above):
/// hue-table lookups and libm calls stay scalar per lane, the rest runs in
/// f32x8 with the scalar branches as masked blends.
#[inline]
fn gamut_compress_fwd_x8(
    j: f32x8,
    m: f32x8,
    h: f32x8,
    limit: &OdtLimitProfile,
) -> (f32x8, f32x8, f32x8) {
    let h_arr = h.to_array();
    let mut cusp_j = [0.0_f32; 8];
    let mut cusp_m = [0.0_f32; 8];
    let mut gamma_top_inv = [0.0_f32; 8];
    let mut reach_max = [0.0_f32; 8];
    for lane in 0..8 {
        let hue = h_arr[lane];
        let i_hi = lookup_hue_interval(hue, limit);
        let t = hue - limit.hues[i_hi - 1];
        let jm = cusp_from_table(hue, limit);
        cusp_j[lane] = jm[0];
        cusp_m[lane] = jm[1];
        gamma_top_inv[lane] = lerp(
            limit.upper_hull_gamma[i_hi - 1],
            limit.upper_hull_gamma[i_hi],
            t,
        );
        reach_max[lane] = reach_m_from_table(hue, limit);
    }
    let cusp_j = f32x8::from(cusp_j);
    let cusp_m = f32x8::from(cusp_m);
    let gamma_top_inv = f32x8::from(gamma_top_inv);
    let reach_max = f32x8::from(reach_max);
    let l = f32x8::splat(LIMIT_J_MAX);

    let blend_t = (f32x8::splat(CUSP_MID_BLEND) - cusp_j / l).min(f32x8::splat(1.0));
    let focus_j = cusp_j + blend_t * (f32x8::splat(MID_J) - cusp_j);
    let analytical_threshold = cusp_j + f32x8::splat(FOCUS_GAIN_BLEND) * (l - cusp_j);

    let slope_gain = get_focus_gain_x8(j, analytical_threshold);
    let j_is = solve_j_intersect_x8(j, m, focus_j, slope_gain);
    let slope = compression_vector_slope_x8(j_is, focus_j, slope_gain);
    let j_ic = solve_j_intersect_x8(cusp_j, cusp_m, focus_j, slope_gain);
    let m_lower = boundary_m_x8(
        j_is,
        slope,
        f32x8::splat(LOWER_HULL_GAMMA_INV),
        cusp_j,
        cusp_m,
        j_ic,
    );
    let m_upper = boundary_m_x8(
        l - j_is,
        -slope,
        gamma_top_inv,
        l - cusp_j,
        cusp_m,
        l - j_ic,
    );
    let gamut_m = smin_scaled_x8(m_lower, m_upper, cusp_m);
    let reach_m = boundary_m_x8(j_is, slope, f32x8::splat(MODEL_GAMMA_INV), l, reach_max, l);
    let remapped = remap_m_x8(m, gamut_m, reach_m);
    let out_j = j_is + remapped * slope;

    let zero = f32x8::splat(0.0);
    let boundary_bad = gamut_m.simd_le(zero);
    let chroma_off = m.simd_lt(zero) | j.simd_gt(l);
    let dark = j.simd_le(zero);
    let rj = dark.select(zero, chroma_off.select(j, boundary_bad.select(j, out_j)));
    let rm = dark.select(
        zero,
        chroma_off.select(zero, boundary_bad.select(zero, remapped)),
    );
    (rj, rm, h)
}

#[inline]
fn tonemap_and_compress_fwd_x8(
    j: f32x8,
    m: f32x8,
    h: f32x8,
    t: OdtTuning,
    limit: &OdtLimitProfile,
) -> (f32x8, f32x8, f32x8) {
    let linear = j_to_y_x8(j) / f32x8::splat(REF_LUMINANCE);
    let tonemapped_y = tonescale_fwd_x8(linear);
    let shaped_y = if t.mid_lift {
        redlnx_mid_lift_x8(tonemapped_y)
    } else {
        tonemapped_y
    };
    let luminance = if t.mid_lift {
        shoulder_luminance_x8(shaped_y)
    } else {
        ShoulderLuminanceX8 {
            pre_shoulder_nits: shaped_y,
            display_nits: shaped_y,
        }
    };
    let j_ts = y_to_j_x8(luminance.display_nits);
    let ptw_j = if t.mid_lift {
        shoulder_ptw_j_x8(luminance, tonemapped_y, j_ts)
    } else {
        j_ts
    };
    chroma_compress_fwd_x8(j, m, h, j_ts, ptw_j, t, limit)
}

/// `tonemap_and_compress_fwd` for the unified tone curve: display luminance and
/// path-to-white J come from the lever-driven `tone` curve instead of
/// `tonescale_fwd` + `redlnx_mid_lift`; chroma compression is unchanged. At
/// neutral levers it is bit-identical to [`tonemap_and_compress_fwd`].
#[inline]
#[allow(dead_code)] // scalar reference of the x8 path, read by the audit profile
fn tonemap_and_compress_unified(
    jmh: [f32; 3],
    t: OdtTuning,
    tone: &UnifiedToneCurve,
    limit: &OdtLimitProfile,
) -> [f32; 3] {
    let linear = j_to_y(jmh[0]) / REF_LUMINANCE;
    let (shaped_nits, ptw_nits) = tone.eval(linear);
    let luminance = if t.mid_lift {
        shoulder_luminance(shaped_nits)
    } else {
        ShoulderLuminance {
            pre_shoulder_nits: shaped_nits,
            display_nits: shaped_nits,
        }
    };
    let j_ts = y_to_j(luminance.display_nits);
    let ptw_j = if t.mid_lift {
        shoulder_ptw_j(luminance, ptw_nits, j_ts)
    } else {
        j_ts
    };
    chroma_compress_fwd(jmh, j_ts, ptw_j, t, limit)
}

#[inline]
fn tonemap_and_compress_unified_x8(
    j: f32x8,
    m: f32x8,
    h: f32x8,
    t: OdtTuning,
    tone: &UnifiedToneCurve,
    limit: &OdtLimitProfile,
) -> (f32x8, f32x8, f32x8) {
    let linear = j_to_y_x8(j) / f32x8::splat(REF_LUMINANCE);
    let (shaped_nits, ptw_nits) = if tone.is_neutral() {
        let base = tonescale_fwd_x8(linear);
        let shaped = if t.mid_lift {
            redlnx_mid_lift_x8(base)
        } else {
            base
        };
        (shaped, base)
    } else {
        let samples = linear.to_array().map(|value| tone.eval(value));
        (
            f32x8::from(samples.map(|sample| sample.0)),
            f32x8::from(samples.map(|sample| sample.1)),
        )
    };
    let luminance = if t.mid_lift {
        shoulder_luminance_x8(shaped_nits)
    } else {
        ShoulderLuminanceX8 {
            pre_shoulder_nits: shaped_nits,
            display_nits: shaped_nits,
        }
    };
    let j_ts = y_to_j_x8(luminance.display_nits);
    let ptw_j = if t.mid_lift {
        shoulder_ptw_j_x8(luminance, ptw_nits, j_ts)
    } else {
        j_ts
    };
    chroma_compress_fwd_x8(j, m, h, j_ts, ptw_j, t, limit)
}

/// Shared Output Transform transport. `profile` selects the limit gamut once,
/// before the parallel loop. `finish` is the per-channel terminator (a bare
/// `[0,1]` clamp for display-linear output). `tone`:
/// `None` = fixed shipped tonescale-J, `Some` = unified lever-driven curve. Runs
/// in `f32x8` over rows: tone/chroma use wide transcendentals, gamut is
/// bit-identical to its scalar twin, hue-table lookups stay scalar per lane.
#[inline]
fn process_cam_odt_simd_with(
    pixels: &mut [[f32; 3]],
    width: usize,
    tone: Option<&UnifiedToneCurve>,
    chroma_scales: Option<&[f32]>,
    profile: OutputProfile,
    finish: impl Fn(f32) -> f32 + Sync,
) {
    let width = width.max(1);
    debug_assert!(chroma_scales.is_none_or(|scales| scales.len() == pixels.len()));
    let limit = OdtLimitProfile::for_output(profile);
    pixels
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(row_index, row)| {
            for (chunk_index, chunk) in row.chunks_mut(8).enumerate() {
                let n = chunk.len();
                let mut rr = [0.0_f32; 8];
                let mut gg = [0.0_f32; 8];
                let mut bb = [0.0_f32; 8];
                let mut scales = [1.0_f32; 8];
                for i in 0..8 {
                    let source = if i < n { i } else { 0 };
                    let p = chunk[source];
                    rr[i] = p[0];
                    gg[i] = p[1];
                    bb[i] = p[2];
                    if let Some(chroma_scales) = chroma_scales {
                        scales[i] = chroma_scales[row_index * width + chunk_index * 8 + source];
                    }
                }
                let (r8, g8, b8) =
                    clamp_to_ap1_x8(f32x8::from(rr), f32x8::from(gg), f32x8::from(bb));
                let (jj, mm, hh) = linear_rec2020_to_jmh_x8(r8, g8, b8);
                let scales = f32x8::from(scales);
                let pushed = mm * scales;
                let up = scales.simd_gt(f32x8::splat(1.0));
                let mm = if up.any() {
                    up.select(
                        super::cam_jmh::bound_m_to_ap1_x8(jj, mm, hh, pushed),
                        pushed,
                    )
                } else {
                    pushed
                };
                let tc = match tone {
                    None => tonemap_and_compress_fwd_x8(jj, mm, hh, TUNING_REDLNX, limit),
                    Some(curve) => {
                        tonemap_and_compress_unified_x8(jj, mm, hh, TUNING_REDLNX, curve, limit)
                    }
                };
                let (oj, om, oh) = gamut_compress_fwd_x8(tc.0, tc.1, tc.2, limit);
                let (or_, og, ob) = jmh_to_linear_output_x8(oj, om, oh, limit);
                let (or_, og, ob) = (or_.to_array(), og.to_array(), ob.to_array());
                for i in 0..n {
                    chunk[i] = [finish(or_[i]), finish(og[i]), finish(ob[i])];
                }
            }
        });
}

/// Output Transform in place over linear Rec.2020, writing display-linear
/// `profile` RGB in `[0,1]` without the OETF: the downstream encoders apply it
/// exactly once. The clamp is the target's `[0,1]` cube, so a colour inside
/// the target's gamut survives here where an sRGB run would already have
/// compressed it.
pub fn process_cam_odt_simd_linear_for_profile(
    pixels: &mut [[f32; 3]],
    width: usize,
    profile: OutputProfile,
) {
    process_cam_odt_simd_with(pixels, width, None, None, profile, |c| c.clamp(0.0, 1.0));
}

/// Unified-curve variant of [`process_cam_odt_simd_linear_for_profile`] at
/// sRGB: the tonescale-J
/// comes from the six tone levers via `tone`. At neutral levers it is
/// byte-identical to it. Build the `UnifiedToneCurve` once per render: it is a
/// pure function of the levers, so preview and full render agree.
pub fn process_cam_odt_unified_linear(
    pixels: &mut [[f32; 3]],
    width: usize,
    tone: &UnifiedToneCurve,
) {
    process_cam_odt_unified_linear_for_profile(pixels, width, tone, None, OutputProfile::Srgb);
}

/// The unified transport with the limit gamut named; the sRGB wrapper above is
/// this at `OutputProfile::Srgb`.
pub fn process_cam_odt_unified_linear_for_profile(
    pixels: &mut [[f32; 3]],
    width: usize,
    tone: &UnifiedToneCurve,
    chroma_scales: Option<&[f32]>,
    profile: OutputProfile,
) {
    if let Some([exposure, contrast]) = tone.rendered_precurve() {
        let matrix = profile.working_to_output();
        pixels.par_iter_mut().for_each(|pixel| {
            let working = pixel
                .map(|v| super::tone_curve_unified::scene_linear_precurve(v, exposure, contrast));
            // Per-channel clip, as in `curve::apply`'s display tail.
            *pixel = crate::color::mat3_mul_vec3(&matrix, working).map(|v| v.clamp(0.0, 1.0));
        });
        return;
    }
    process_cam_odt_simd_with(pixels, width, Some(tone), chroma_scales, profile, |c| {
        c.clamp(0.0, 1.0)
    });
}

#[cfg(test)]
#[path = "cam_odt/output_gamut_golden.rs"]
mod output_gamut_golden;

#[cfg(test)]
#[path = "cam_odt/output_gamut_tests.rs"]
mod output_gamut_tests;

#[cfg(test)]
#[path = "cam_odt_tests.rs"]
mod tests;
