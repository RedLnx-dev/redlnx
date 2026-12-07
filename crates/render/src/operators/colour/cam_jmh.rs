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
// cam_jmh.rs — ACES 2.0 CAM "JMh" forward/inverse kernel (scalar + f32x8 SIMD).
//
// Same shape as `oklab.rs` (scalar pair, `_x8` SIMD pair over `wide::f32x8`).
// Only the JMh forward/inverse; the ODT stages (tonescale, chroma compress,
// gamut map) live in `cam_odt.rs`.
//
// Provenance: ported verbatim from `aces-core` (commit 5ac93ba), file
//   `lib/Lib.Academy.OutputTransform.ctl`, functions `init_JMhParams`
//   (:926-999), `RGB_to_JMh` (:254-296) and `JMh_to_RGB` (:298-337). The
//   constants and the 26 golden vectors were extracted from it and run in
//   numpy; the f64 reference round-trips to ~1e-15 and this f32 port matches
//   the golden to the documented epsilon (see tests).
//
// Three facts that break the kernel if ignored:
//   1. ACES `MATRIX_16` is not the canonical CAT16 of colour-science: ACES
//      re-derives it from its own `CAM16_PRI` primaries. It is pre-baked into
//      `MATRIX_RGB_to_CAM16_c` (`M1 = RGB_to_XYZ · MATRIX_16`, then
//      `· diag(D_RGB)`), so the per-pixel forward does one matrix multiply
//      before the post-adapt. Correctness is the round-trip + golden, not a
//      match against colour-science.
//   2. `MATRIX_cone_response_to_Aab` (and its inverse) is primary-independent
//      (it depends only on `A_w`, constant for a normalised white). Only
//      `MATRIX_RGB_to_CAM16_c` (+inverse) depends on primaries; here Rec.2020.
//   3. The post-adaptation non-linearity is `|v|^0.42 / (27.13 + |v|^0.42)`,
//      without the CIECAM `+0.1` and without an inline `*400` (folded into
//      `cone_response_to_Aab`).
//
// Matrix convention: the CTL is row-vector, `out = v @ M`
// (`out_j = Σ_i v_i · M[i][j]`). The matrices are stored as printed in the
// CTL, row-form, and applied by `rvm` / `rvm_x8`, so no literal was
// hand-transposed.

// Constants and golden vectors are transcribed at full precision; the compiler
// rounds each to the nearest f32. Truncating them would hide the provenance.
#![allow(clippy::excessive_precision)]

use wide::f32x8;

// --- Constants (row-vector / CTL form) ----------------------------------
//
// The scalars are `pub(crate)`: the ODT (`cam_odt.rs`) shares them.

/// `J_scale` — `[aces-core] OutputTransform.ctl:66`.
pub(crate) const J_SCALE: f32 = 100.0;
/// `model_gamma` (= `cz`, the J exponent) — `:71`. The ODT imports this as `CZ`.
pub(crate) const MODEL_GAMMA: f32 = 1.137056021344975;
/// `model_gamma_inv` (= `1/cz`) — `:1649`. Doubles as the ODT γ_inv.
pub(crate) const MODEL_GAMMA_INV: f32 = 0.8794641435671241;
/// `cam_nl_offset` (= `0.2713 · 100`) — `:68`.
pub(crate) const CAM_NL_OFFSET: f32 = 27.13;
/// Post-adaptation exponent — `:187`.
pub(crate) const POST_ADAPT_EXP: f32 = 0.42;
/// Post-adaptation inverse exponent (= `1/0.42`) — `:196`.
pub(crate) const POST_ADAPT_EXP_INV: f32 = 2.380952380952381;

pub(crate) const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
const RAD_TO_DEG: f32 = 180.0 / core::f32::consts::PI;

/// `MATRIX_RGB_to_CAM16_c`, Rec.2020 working-space (primary-DEPENDENT) —
/// `:980`. Has `MATRIX_16` and the `D_RGB` adaptation already baked in (fact 1).
/// Row-form: applied as `rgb_m = rgb @ M`.
const RGB_TO_CAM16C_REC2020: [[f32; 3]; 3] = [
    [0.3125903613, 0.1089606908, 0.008443755578],
    [0.3680672538, 0.5427710068, 0.04363963497],
    [0.1130429125, 0.14196883, 0.741617137],
];

/// `MATRIX_CAM16_c_to_RGB`, Rec.2020 (inverse of the above) — `:989`. Row-form.
const CAM16C_TO_RGB_REC2020: [[f32; 3]; 3] = [
    [4.189209215, -0.8414546763, 0.00181780622],
    [-2.833077111, 2.440256636, -0.1113379048],
    [-0.09621105616, -0.3388809125, 1.369441146],
];

/// `MATRIX_cone_response_to_Aab` — the same for all primaries (fact 2), `:982-985`.
/// Maps post-adapted cone responses to `[A, a, b]`. Row-form. The large
/// off-diagonal magnitudes fold ACES' `*400` scale (fact 3); the near-exact
/// column cancellation on neutral inputs is what keeps achromatics at M≈0.
const CONE_RESPONSE_TO_AAB: [[f32; 3]; 3] = [
    [20.25881034, 15480.0, 1720.0],
    [10.12940517, -16887.27273, 1720.0],
    [0.5064702585, 1407.272727, -3440.0],
];

/// `MATRIX_Aab_to_cone_response` — inverse of the above, `:991`. Row-form.
const AAB_TO_CONE_RESPONSE: [[f32; 3]; 3] = [
    [0.03236802625, 0.03236802625, 0.03236802625],
    [2.076576402e-05, -4.1025046e-05, -1.012964099e-05],
    [1.326062093e-05, -1.201743772e-05, -2.900760828e-04],
];

// --- Scalar path -----------------------------------------------------

/// Row-vector × matrix in the CTL convention: `out = v @ m`
/// (`out_j = Σ_i v_i · m[i][j]`). See the matrix convention in the header.
/// Shared with the ODT (`cam_odt.rs`).
#[inline]
pub(crate) fn rvm(v: [f32; 3], m: &[[f32; 3]; 3]) -> [f32; 3] {
    [
        v[0] * m[0][0] + v[1] * m[1][0] + v[2] * m[2][0],
        v[0] * m[0][1] + v[1] * m[1][1] + v[2] * m[2][1],
        v[0] * m[0][2] + v[1] * m[1][2] + v[2] * m[2][2],
    ]
}

/// ACES post-adaptation non-linearity, signed (fact 3). `0` maps to `0`.
#[inline]
fn post_adapt_fwd(v: f32) -> f32 {
    let t = v.abs().powf(POST_ADAPT_EXP);
    (t / (CAM_NL_OFFSET + t)).copysign(v)
}

/// Inverse of [`post_adapt_fwd`]. Clamps `|v|` to `0.99` (the CTL guard against
/// the asymptote at 1.0); `0` maps to `0`. Shared with the ODT, where it backs
/// `pa_inv_s` in the JMh→sRGB output path.
#[inline]
pub(crate) fn post_adapt_inv(v: f32) -> f32 {
    let a = v.abs().min(0.99);
    let fly = (CAM_NL_OFFSET * a) / (1.0 - a);
    fly.powf(POST_ADAPT_EXP_INV).copysign(v)
}

/// Wrap an angle in degrees to `[0, 360)`. Mirrors the CTL `wrap360`
/// (`fmod`, then `+360` if negative) over the `atan2` output range.
#[inline]
fn wrap360(deg: f32) -> f32 {
    let y = deg % 360.0;
    if y < 0.0 { y + 360.0 } else { y }
}

/// linear working-space RGB (Rec.2020, D65) -> ACES CAM `JMh`.
/// Returns `[J, M, h]` with `J` in `0..~`, `M` ≥ 0, `h` in degrees `[0, 360)`.
/// A non-positive achromatic response (`A ≤ 0`, e.g. pure black) returns
/// `[0, 0, 0]` — the CTL early-return.
pub fn linear_rec2020_to_jmh(r: f32, g: f32, b: f32) -> [f32; 3] {
    let rgb_m = rvm([r, g, b], &RGB_TO_CAM16C_REC2020);
    let rgb_a = [
        post_adapt_fwd(rgb_m[0]),
        post_adapt_fwd(rgb_m[1]),
        post_adapt_fwd(rgb_m[2]),
    ];
    let aab = rvm(rgb_a, &CONE_RESPONSE_TO_AAB);
    if aab[0] <= 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let j = J_SCALE * aab[0].powf(MODEL_GAMMA);
    let m = (aab[1] * aab[1] + aab[2] * aab[2]).sqrt();
    let h = wrap360(aab[2].atan2(aab[1]) * RAD_TO_DEG);
    [j, m, h]
}

// --- SIMD path (8 pixels at a time) ----------------------------------
//
// 8 lanes for the whole CAM colour path (`cam_odt.rs` uses the same width):
//   • The x86 baseline is `x86-64-v3` (AVX2), set per triple in
//     `.cargo/config.toml`; `wide` maps `f32x8` onto one `__m256`.
//   • The width does not change output bits: `wide`'s `powf`, `atan2`,
//     `sin_cos`, `ln` and `exp` are the same polynomials at both widths
//     (wide 0.7.33 `f32x4_.rs` / `f32x8_.rs`); every other op is per-lane IEEE
//     in the same order.
//   • Without AVX, `wide` lays `f32x8` out as two `f32x4`: same values at the
//     128-bit rate. Hence no runtime feature detection and no unsafe
//     `target_feature` here.

/// Row-vector × matrix, 8 lanes. CTL convention `out = v @ m`. Shared with the ODT.
#[inline]
pub(crate) fn rvm_x8(v0: f32x8, v1: f32x8, v2: f32x8, m: &[[f32; 3]; 3]) -> (f32x8, f32x8, f32x8) {
    (
        f32x8::splat(m[0][0]) * v0 + f32x8::splat(m[1][0]) * v1 + f32x8::splat(m[2][0]) * v2,
        f32x8::splat(m[0][1]) * v0 + f32x8::splat(m[1][1]) * v1 + f32x8::splat(m[2][1]) * v2,
        f32x8::splat(m[0][2]) * v0 + f32x8::splat(m[1][2]) * v1 + f32x8::splat(m[2][2]) * v2,
    )
}

/// `base^exp` for a guaranteed-nonnegative `base`; lanes `≤ 0` (incl. exact `0`)
/// return `0`. Matches `std::f32::powf(0, exp>0) == 0` and dodges `wide`'s
/// `log2(0) → NaN` in the masked-out lanes. Shared with the ODT.
#[inline]
pub(crate) fn powf_pos_x8(base: f32x8, exp: f32) -> f32x8 {
    base.simd_gt(f32x8::splat(0.0))
        .select(base.powf_simd(f32x8::splat(exp)), f32x8::splat(0.0))
}

#[inline]
fn post_adapt_fwd_x8(v: f32x8) -> f32x8 {
    let t = powf_pos_x8(v.abs(), POST_ADAPT_EXP);
    (t / (f32x8::splat(CAM_NL_OFFSET) + t)).copysign(v)
}

/// Inverse of [`post_adapt_fwd_x8`], 8 lanes. Shared with the ODT (`pa_inv_s_x8`).
#[inline]
pub(crate) fn post_adapt_inv_x8(v: f32x8) -> f32x8 {
    let a = v.abs().min(f32x8::splat(0.99));
    let fly = (f32x8::splat(CAM_NL_OFFSET) * a) / (f32x8::splat(1.0) - a);
    powf_pos_x8(fly, POST_ADAPT_EXP_INV).copysign(v)
}

/// Wrap degrees to `[0, 360)`, branchless (floor-modulo). Equivalent to the
/// scalar [`wrap360`] over the `atan2` output range `(-180, 180]`.
#[inline]
fn wrap360_x8(deg: f32x8) -> f32x8 {
    deg - (deg * f32x8::splat(1.0 / 360.0)).floor() * f32x8::splat(360.0)
}

/// linear working-RGB (Rec.2020) -> `JMh`, 8 pixels. Same chain as the scalar
/// [`linear_rec2020_to_jmh`]; lanes with `A ≤ 0` are zeroed (the SIMD form of
/// the scalar early-return).
#[inline]
pub fn linear_rec2020_to_jmh_x8(r: f32x8, g: f32x8, b: f32x8) -> (f32x8, f32x8, f32x8) {
    let (m0, m1, m2) = rvm_x8(r, g, b, &RGB_TO_CAM16C_REC2020);
    let a0 = post_adapt_fwd_x8(m0);
    let a1 = post_adapt_fwd_x8(m1);
    let a2 = post_adapt_fwd_x8(m2);
    let (big_a, aa, bb) = rvm_x8(a0, a1, a2, &CONE_RESPONSE_TO_AAB);

    let j = f32x8::splat(J_SCALE) * powf_pos_x8(big_a, MODEL_GAMMA);
    let m = (aa * aa + bb * bb).sqrt();
    let h = wrap360_x8(bb.atan2(aa) * f32x8::splat(RAD_TO_DEG));

    // A ≤ 0 (black / non-positive achromatic) -> JMh = 0, all three lanes.
    let pos = big_a.simd_gt(f32x8::splat(0.0));
    let zero = f32x8::splat(0.0);
    (
        pos.select(j, zero),
        pos.select(m, zero),
        pos.select(h, zero),
    )
}

/// The colourfulness a push may reach, 8 lanes: `pushed` eased toward the `M` at which
/// the colour, at its own `J` and `h`, leaves AP1 — the gamut the Output Transform clamps
/// its input to and maps from. `vibrance_saturation::bound_to_ap1` on the CAM's axes:
/// knee at 80% of that `M` and never below the input `m`. Mirrored in
/// `shaders/cam_odt.wgsl`.
pub(crate) fn bound_m_to_ap1_x8(j: f32x8, m: f32x8, h: f32x8, pushed: f32x8) -> f32x8 {
    use crate::color::LIN_REC2020_TO_AP1 as AP1;
    let zero = f32x8::splat(0.0);
    let (sin, cos) = (h * f32x8::splat(DEG_TO_RAD)).sin_cos();
    let big_a = powf_pos_x8(j * f32x8::splat(1.0 / J_SCALE), MODEL_GAMMA_INV);
    let inside_at = |colourfulness: f32x8| {
        let (c0, c1, c2) = rvm_x8(
            big_a,
            colourfulness * cos,
            colourfulness * sin,
            &AAB_TO_CONE_RESPONSE,
        );
        let (r, g, b) = rvm_x8(
            post_adapt_inv_x8(c0),
            post_adapt_inv_x8(c1),
            post_adapt_inv_x8(c2),
            &CAM16C_TO_RGB_REC2020,
        );
        let channel = |row: [f32; 3]| {
            f32x8::splat(row[0]) * r + f32x8::splat(row[1]) * g + f32x8::splat(row[2]) * b
        };
        channel(AP1[0]).simd_ge(zero)
            & channel(AP1[1]).simd_ge(zero)
            & channel(AP1[2]).simd_ge(zero)
    };
    // A lane still inside AP1 at the top of the search needs no bisection: its
    // knee lies above `pushed`, which comes back untouched.
    let search = pushed * f32x8::splat(1.25);
    let clear = inside_at(search);
    if clear.all() {
        return crate::operators::basic::vibrance_saturation::ap1_knee(search, m, pushed);
    }
    let mut lo = zero;
    let mut hi = search;
    for _ in 0..14 {
        let mid = (lo + hi) * f32x8::splat(0.5);
        let inside = inside_at(mid);
        lo = inside.select(mid, lo);
        hi = inside.select(hi, mid);
    }
    crate::operators::basic::vibrance_saturation::ap1_knee(clear.select(search, lo), m, pushed)
}

#[cfg(test)]
#[path = "cam_jmh_tests.rs"]
mod tests;
