// File - oklab.rs - Shared Oklab/OkLCh kernel (scalar + f32x8/f32x4 SIMD) for perceptual chroma operators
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
// Oklab math is Björn Ottosson's public-domain reference
// (https://bottosson.github.io/posts/oklab/), shared by the perceptual chroma
// operators. Input is scene-linear working RGB, linear Rec.2020 D65;
// the Oklab values never leave the
// caller.
//
// Primaries: M1 (rgb->LMS) = (Ottosson XYZ->LMS) · (Rec2020->XYZ) and its
// inverse are the only primaries-dependent matrices, machine-derived. M2
// (LMS'<->Lab) is Ottosson's, unchanged.

// Ottosson's constants at published precision, kept verbatim for traceability.
#![allow(clippy::excessive_precision)]

use rayon::prelude::*;
use wide::{f32x4, f32x8};

// --- Scalar path -----------------------------------------------------

/// Fast signed cube root, ~1e-5 relative error; libm `cbrt` dominates the
/// Oklab round-trip otherwise. Reciprocal cube root `t = a^(-1/3)` from a
/// bit-hack seed plus 2 multiply-only Newton steps, then `cbrt = a * t * t`.
#[inline]
pub fn cbrt_fast(x: f32) -> f32 {
    if x == 0.0 {
        return 0.0;
    }
    let s = x.is_sign_negative();
    let a = x.abs();
    let mut t = f32::from_bits(0x54a2_fa8c - a.to_bits() / 3);
    let third = 1.0 / 3.0;
    t = t * (4.0 - a * t * t * t) * third;
    t = t * (4.0 - a * t * t * t) * third;
    let y = a * t * t;
    if s { -y } else { y }
}

/// linear working-space RGB (Rec.2020, D65) -> Oklab. Returns `[L, a, b]`.
/// M1 (rgb->LMS) is Rec.2020-specific; M2 (LMS'->Lab) is Ottosson's, unchanged.
#[inline]
pub fn linear_rgb_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = 0.616_688_43 * r + 0.360_159_07 * g + 0.023_043_32 * b;
    let m = 0.265_140_2 * r + 0.635_856_45 * g + 0.099_030_256 * b;
    let s = 0.100_150_63 * r + 0.204_004_32 * g + 0.696_324_6 * b;

    let l_ = cbrt_fast(l);
    let m_ = cbrt_fast(m);
    let s_ = cbrt_fast(s);

    [
        0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    ]
}

/// Oklab -> linear working-space RGB (Rec.2020, D65). M2inv (Lab->LMS')
/// is Ottosson's, unchanged; M1inv (LMS->rgb) is Rec.2020-specific.
#[inline]
pub fn oklab_to_linear_rgb(big_l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = big_l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = big_l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = big_l - 0.089_484_18 * a - 1.291_485_5 * b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    [
        2.140_140_8 * l - 1.246_356_1 * m + 0.106_431_715 * s,
        -0.884_832_6 * l + 2.163_173_2 * m - 0.278_361_7 * s,
        -0.048_579_0 * l - 0.454_491_1 * m + 1.502_356_5 * s,
    ]
}

// --- sRGB-specific Oklab (look-extractor path) -----------------------
//
// Ottosson's sRGB-primaries M1, for the look extractor in `redlnx-engine`
// (`style_extract`), which characterises a look from sRGB-referred data by
// design. Moving it to the working space means switching those callers to
// `linear_rgb_to_oklab`, a design change.

/// linear sRGB (D65) -> Oklab. Returns `[L, a, b]`. sRGB-primaries M1 — for the
/// sRGB look extractor; the develop operators use [`linear_rgb_to_oklab`].
#[inline]
pub fn linear_srgb_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let l_ = cbrt_fast(l);
    let m_ = cbrt_fast(m);
    let s_ = cbrt_fast(s);
    [
        0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    ]
}

/// Oklab -> linear sRGB (D65). sRGB-primaries M1inv — for the sRGB look
/// extractor; the develop operators use [`oklab_to_linear_rgb`].
#[inline]
pub fn oklab_to_linear_srgb(big_l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = big_l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = big_l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = big_l - 0.089_484_18 * a - 1.291_485_5 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

// --- SIMD path (4 pixels at a time) ----------------------------------

/// Signed cube root over 4 lanes: scalar integer bit-hack seed per lane, the
/// two Newton steps in `f32x4`.
#[inline]
fn cbrt_fast_x4(x: f32x4) -> f32x4 {
    let a = x.abs();
    let aa = a.to_array();
    let seed = f32x4::from([
        f32::from_bits(0x54a2_fa8c - aa[0].to_bits() / 3),
        f32::from_bits(0x54a2_fa8c - aa[1].to_bits() / 3),
        f32::from_bits(0x54a2_fa8c - aa[2].to_bits() / 3),
        f32::from_bits(0x54a2_fa8c - aa[3].to_bits() / 3),
    ]);
    let four = f32x4::splat(4.0);
    let third = f32x4::splat(1.0 / 3.0);
    let mut t = seed;
    t = t * (four - a * t * t * t) * third;
    t = t * (four - a * t * t * t) * third;
    // a == 0 -> y = 0; negatives flip sign through a `select` on `x >= 0`.
    let y = a * t * t;
    let nonneg = x.simd_ge(f32x4::splat(0.0));
    nonneg.select(y, -y)
}

/// linear working-RGB (Rec.2020) -> Oklab, 4 pixels. Same matrices as the
/// scalar `linear_rgb_to_oklab`: M1 Rec.2020-specific, M2 unchanged.
#[inline]
fn linear_rgb_to_oklab_x4(r: f32x4, g: f32x4, b: f32x4) -> (f32x4, f32x4, f32x4) {
    let l = f32x4::splat(0.616_688_43) * r
        + f32x4::splat(0.360_159_07) * g
        + f32x4::splat(0.023_043_32) * b;
    let m = f32x4::splat(0.265_140_2) * r
        + f32x4::splat(0.635_856_45) * g
        + f32x4::splat(0.099_030_256) * b;
    let s = f32x4::splat(0.100_150_63) * r
        + f32x4::splat(0.204_004_32) * g
        + f32x4::splat(0.696_324_6) * b;

    let l_ = cbrt_fast_x4(l);
    let m_ = cbrt_fast_x4(m);
    let s_ = cbrt_fast_x4(s);

    (
        f32x4::splat(0.210_454_26) * l_ + f32x4::splat(0.793_617_8) * m_
            - f32x4::splat(0.004_072_047) * s_,
        f32x4::splat(1.977_998_5) * l_ - f32x4::splat(2.428_592_2) * m_
            + f32x4::splat(0.450_593_7) * s_,
        f32x4::splat(0.025_904_037) * l_ + f32x4::splat(0.782_771_77) * m_
            - f32x4::splat(0.808_675_77) * s_,
    )
}

/// Oklab -> linear working-RGB (Rec.2020), 4 pixels. M2inv unchanged, M1inv
/// Rec.2020-specific.
#[inline]
fn oklab_to_linear_rgb_x4(big_l: f32x4, a: f32x4, b: f32x4) -> (f32x4, f32x4, f32x4) {
    let l_ = big_l + f32x4::splat(0.396_337_78) * a + f32x4::splat(0.215_803_76) * b;
    let m_ = big_l - f32x4::splat(0.105_561_346) * a - f32x4::splat(0.063_854_17) * b;
    let s_ = big_l - f32x4::splat(0.089_484_18) * a - f32x4::splat(1.291_485_5) * b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    (
        f32x4::splat(2.140_140_8) * l - f32x4::splat(1.246_356_1) * m
            + f32x4::splat(0.106_431_715) * s,
        f32x4::splat(-0.884_832_6) * l + f32x4::splat(2.163_173_2) * m
            - f32x4::splat(0.278_361_7) * s,
        f32x4::splat(-0.048_579_0) * l - f32x4::splat(0.454_491_1) * m
            + f32x4::splat(1.502_356_5) * s,
    )
}

/// Signed cube root over 8 lanes (one `ymm` on AVX2): same arithmetic per lane
/// as [`cbrt_fast_x4`], bit-identical result.
#[inline]
fn cbrt_fast_x8(x: f32x8) -> f32x8 {
    let a = x.abs();
    let aa = a.to_array();
    let seed = f32x8::from(aa.map(|value| f32::from_bits(0x54a2_fa8c - value.to_bits() / 3)));
    let four = f32x8::splat(4.0);
    let third = f32x8::splat(1.0 / 3.0);
    let mut t = seed;
    t = t * (four - a * t * t * t) * third;
    t = t * (four - a * t * t * t) * third;
    let y = a * t * t;
    x.simd_ge(f32x8::splat(0.0)).select(y, -y)
}

/// linear working-RGB (Rec.2020) -> Oklab, 8 pixels. Same matrices and same
/// operation order as [`linear_rgb_to_oklab_x4`] and the scalar form.
#[inline]
fn linear_rgb_to_oklab_x8(r: f32x8, g: f32x8, b: f32x8) -> (f32x8, f32x8, f32x8) {
    let l = f32x8::splat(0.616_688_43) * r
        + f32x8::splat(0.360_159_07) * g
        + f32x8::splat(0.023_043_32) * b;
    let m = f32x8::splat(0.265_140_2) * r
        + f32x8::splat(0.635_856_45) * g
        + f32x8::splat(0.099_030_256) * b;
    let s = f32x8::splat(0.100_150_63) * r
        + f32x8::splat(0.204_004_32) * g
        + f32x8::splat(0.696_324_6) * b;
    let l_ = cbrt_fast_x8(l);
    let m_ = cbrt_fast_x8(m);
    let s_ = cbrt_fast_x8(s);
    (
        f32x8::splat(0.210_454_26) * l_ + f32x8::splat(0.793_617_8) * m_
            - f32x8::splat(0.004_072_047) * s_,
        f32x8::splat(1.977_998_5) * l_ - f32x8::splat(2.428_592_2) * m_
            + f32x8::splat(0.450_593_7) * s_,
        f32x8::splat(0.025_904_037) * l_ + f32x8::splat(0.782_771_77) * m_
            - f32x8::splat(0.808_675_77) * s_,
    )
}

/// Oklab -> linear working-RGB (Rec.2020), 8 pixels. Inverse twin of
/// [`linear_rgb_to_oklab_x8`], same coefficients as the 4-lane form.
#[inline]
pub(crate) fn oklab_to_linear_rgb_x8(big_l: f32x8, a: f32x8, b: f32x8) -> (f32x8, f32x8, f32x8) {
    let l_ = big_l + f32x8::splat(0.396_337_78) * a + f32x8::splat(0.215_803_76) * b;
    let m_ = big_l - f32x8::splat(0.105_561_346) * a - f32x8::splat(0.063_854_17) * b;
    let s_ = big_l - f32x8::splat(0.089_484_18) * a - f32x8::splat(1.291_485_5) * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    (
        f32x8::splat(2.140_140_8) * l - f32x8::splat(1.246_356_1) * m
            + f32x8::splat(0.106_431_715) * s,
        f32x8::splat(-0.884_832_6) * l + f32x8::splat(2.163_173_2) * m
            - f32x8::splat(0.278_361_7) * s,
        f32x8::splat(-0.048_579_0) * l - f32x8::splat(0.454_491_1) * m
            + f32x8::splat(1.502_356_5) * s,
    )
}

/// Oklab round-trip over an interleaved `[[r,g,b]]` scene-linear buffer, 8
/// pixels at a time, parallel over rows. The closure maps `(L, a, b)` lanes;
/// gather/scatter and the `< 8` row tail (padded, only real lanes written back)
/// live here. Lanes are independent, so the width does not change any pixel.
pub fn process_oklab_simd<F>(pixels: &mut [[f32; 3]], width: usize, f: F)
where
    F: Fn(f32x8, f32x8, f32x8) -> (f32x8, f32x8, f32x8) + Sync,
{
    let width = width.max(1);
    pixels.par_chunks_mut(width).for_each(|row| {
        for chunk in row.chunks_mut(8) {
            let n = chunk.len();
            let mut rr = [0.0_f32; 8];
            let mut gg = [0.0_f32; 8];
            let mut bb = [0.0_f32; 8];
            for i in 0..8 {
                let p = chunk[if i < n { i } else { 0 }];
                rr[i] = p[0];
                gg[i] = p[1];
                bb[i] = p[2];
            }
            let (big_l, a, b) =
                linear_rgb_to_oklab_x8(f32x8::from(rr), f32x8::from(gg), f32x8::from(bb));
            let (nl, na, nb) = f(big_l, a, b);
            let (or, og, ob) = oklab_to_linear_rgb_x8(nl, na, nb);
            let (or, og, ob) = (or.to_array(), og.to_array(), ob.to_array());
            for i in 0..n {
                chunk[i] = [or[i], og[i], ob[i]];
            }
        }
    });
}

/// As [`process_oklab_simd`], 4 pixels at a time, also passing coordinates:
/// `x` per lane (padded lanes reuse lane 0's, discarded), `y` broadcast. The
/// buffer's first pixel sits at `origin` of a larger canvas: the closure
/// receives canvas coordinates. The lanes are independent, so a pixel's result
/// does not depend on how its row is chunked.
///
/// Stays 4-wide because its only caller (`operators::effect::grain`) builds its
/// coordinate hash on `f32x4`.
pub fn process_oklab_simd_coords_at<F>(
    pixels: &mut [[f32; 3]],
    width: usize,
    origin: (u32, u32),
    f: F,
) where
    F: Fn(f32x4, f32x4, f32x4, f32x4, f32x4) -> (f32x4, f32x4, f32x4) + Sync,
{
    let width = width.max(1);
    let (ox, oy) = (origin.0 as usize, origin.1 as usize);
    pixels
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(py, row)| {
            let y = f32x4::splat((py + oy) as f32);
            for (chunk_idx, chunk) in row.chunks_mut(4).enumerate() {
                let n = chunk.len();
                // Pad spare lanes with pixel 0; their result is discarded.
                let mut rr = [0.0_f32; 4];
                let mut gg = [0.0_f32; 4];
                let mut bb = [0.0_f32; 4];
                let base_x = ox + chunk_idx * 4;
                let mut xx = [base_x as f32; 4];
                for i in 0..4 {
                    let p = chunk[if i < n { i } else { 0 }];
                    rr[i] = p[0];
                    gg[i] = p[1];
                    bb[i] = p[2];
                    if i < n {
                        xx[i] = (base_x + i) as f32;
                    }
                }
                let (big_l, a, b) =
                    linear_rgb_to_oklab_x4(f32x4::from(rr), f32x4::from(gg), f32x4::from(bb));
                let (nl, na, nb) = f(big_l, a, b, f32x4::from(xx), y);
                let (or, og, ob) = oklab_to_linear_rgb_x4(nl, na, nb);
                let or = or.to_array();
                let og = og.to_array();
                let ob = ob.to_array();
                for i in 0..n {
                    chunk[i] = [or[i], og[i], ob[i]];
                }
            }
        });
}
