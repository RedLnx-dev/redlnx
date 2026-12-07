// File - grain.rs - Effects Grain (Standard tier) ported from darktable grain.c, applied in OkL*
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
// Algorithm: PORTED from darktable's src/iop/grain.c (GPL-3.0-or-later,
// Copyright (C) 2010-2024 darktable developers — Aldric Renaudin et
// al.; https://github.com/darktable-org/darktable). Unlike the
// inspired-by operators this is a faithful port: the 3-octave
// 3D-Simplex noise (octave constants f/a calibrated to real
// film-scan power spectra), the sigmoidal photographic-paper response
// `paper_resp` and its inverse, and the 128x128 2D response LUT are
// ported verbatim from grain.c. The Simplex permutation/gradient
// tables are the classic Perlin/Gustavson public-domain reference.
// RedLnx code: AGPL-3.0 (GPL-3.0-compatible).
//
// Deviations from grain.c:
//   - grain in Oklab L (~[0,1]) instead of CIE Lab L* [0,100], so the
//     paper-response LUT is baked in [0,1] units;
//   - sliders: Amount -> strength, Size -> coarseness/zoom, Roughness ->
//     octave-amplitude tilt, FilmGrainType -> preset table (midtones_bias,
//     size/roughness tilt);
//   - fixed spatial seed instead of grain.c's per-file hash (an
//     anti-static measure for video);
//   - L only: `color_grain` is ignored;
//   - Simplex in f32 instead of f64: visually identical for broadband noise.
//
// X-Trans safe: the noise is added to achromatic L only (the maze is a chroma
// pattern), is broadband (sums incoherently with the 6x6 lattice) and is
// gated by the monotone paper_resp envelope. A frequency check found no
// band-stop notch needed.
//
use redlnx_common::{FilmGrainType, GrainSettings};
use std::sync::{Arc, OnceLock};
use wide::f32x4;

use crate::oklab::process_oklab_simd_coords_at;
use crate::pipeline::LinearImage;

// --- darktable grain.c constants (ported verbatim) -------------------
pub(crate) const GRAIN_LIGHTNESS_STRENGTH_SCALE: f32 = 0.15;
const GRAIN_LUT_SIZE: usize = 128;
const GRAIN_LUT_DELTA_MAX: f32 = 2.0;
const GRAIN_LUT_DELTA_MIN: f32 = 0.0001;
/// Sigmoid hardness of the paper response (darktable's
/// GRAIN_LUT_PAPER_GAMMA, 1.0); higher = sharper shadow/highlight fall-off.
const GRAIN_PAPER_GAMMA: f32 = 1.0;

/// 3-octave Simplex parametrisation calibrated by darktable to match
/// the power spectrum of real film-grain scans (grain.c verbatim).
const OCTAVE_F: [f32; 3] = [0.4910, 0.9441, 1.7280];
const OCTAVE_A: [f32; 3] = [0.2340, 0.7850, 1.2150];

pub(crate) const GRAD3: [[f32; 3]; 12] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
];

/// Classic Perlin/Gustavson public-domain permutation table (the same
/// 256 values darktable embeds). Indexed with `& 255`; `perm_mod` is
/// `% 12` for gradient selection.
pub(crate) const PERM256: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];

#[inline]
fn perm(i: usize) -> usize {
    PERM256[i & 255] as usize
}
#[inline]
fn perm_mod(i: usize) -> usize {
    (PERM256[i & 255] as usize) % 12
}
#[inline]
fn fastfloor(x: f32) -> i64 {
    if x > 0.0 { x as i64 } else { x as i64 - 1 }
}

#[inline]
fn fastfloor_x4(x: f32x4) -> [i64; 4] {
    let x = x.to_array();
    [
        fastfloor(x[0]),
        fastfloor(x[1]),
        fastfloor(x[2]),
        fastfloor(x[3]),
    ]
}

#[inline]
fn i64x4_to_f32x4(v: [i64; 4]) -> f32x4 {
    f32x4::from([v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32])
}

#[allow(clippy::type_complexity)]
fn simplex_step_offsets(
    x0: f32x4,
    y0: f32x4,
    z0: f32x4,
) -> ([i64; 4], [i64; 4], [i64; 4], [i64; 4], [i64; 4], [i64; 4]) {
    let (x, y, z) = (x0.to_array(), y0.to_array(), z0.to_array());
    let (mut i1, mut j1, mut k1) = ([0_i64; 4], [0_i64; 4], [0_i64; 4]);
    let (mut i2, mut j2, mut k2) = ([0_i64; 4], [0_i64; 4], [0_i64; 4]);
    for lane in 0..4 {
        let (a, b, c, d, e, f) = if x[lane] >= y[lane] {
            if y[lane] >= z[lane] {
                (1, 0, 0, 1, 1, 0)
            } else if x[lane] >= z[lane] {
                (1, 0, 0, 1, 0, 1)
            } else {
                (0, 0, 1, 1, 0, 1)
            }
        } else if y[lane] < z[lane] {
            (0, 0, 1, 0, 1, 1)
        } else if x[lane] < z[lane] {
            (0, 1, 0, 0, 1, 1)
        } else {
            (0, 1, 0, 1, 1, 0)
        };
        (i1[lane], j1[lane], k1[lane], i2[lane], j2[lane], k2[lane]) = (a, b, c, d, e, f);
    }
    (i1, j1, k1, i2, j2, k2)
}

#[inline]
fn simplex_corner_x4(tc: f32x4, gi: [usize; 4], x: f32x4, y: f32x4, z: f32x4) -> f32x4 {
    let g0 = GRAD3[gi[0]];
    let g1 = GRAD3[gi[1]];
    let g2 = GRAD3[gi[2]];
    let g3 = GRAD3[gi[3]];
    let dot = f32x4::from([g0[0], g1[0], g2[0], g3[0]]) * x
        + f32x4::from([g0[1], g1[1], g2[1], g3[1]]) * y
        + f32x4::from([g0[2], g1[2], g2[2], g3[2]]) * z;
    let tc2 = tc * tc;
    tc.simd_ge(f32x4::splat(0.0))
        .select(tc2 * tc2 * dot, f32x4::splat(0.0))
}

#[inline]
fn simplex_corner_at_x4(gi: [usize; 4], x: f32x4, y: f32x4, z: f32x4) -> f32x4 {
    simplex_corner_x4(f32x4::splat(0.6) - x * x - y * y - z * z, gi, x, y, z)
}

#[allow(clippy::too_many_arguments)]
fn simplex_gradient_indices(
    i: [i64; 4],
    j: [i64; 4],
    k: [i64; 4],
    i1: [i64; 4],
    j1: [i64; 4],
    k1: [i64; 4],
    i2: [i64; 4],
    j2: [i64; 4],
    k2: [i64; 4],
) -> ([usize; 4], [usize; 4], [usize; 4], [usize; 4]) {
    let (mut gi0, mut gi1, mut gi2, mut gi3) =
        ([0_usize; 4], [0_usize; 4], [0_usize; 4], [0_usize; 4]);
    for lane in 0..4 {
        let ii = (i[lane] & 255) as usize;
        let jj = (j[lane] & 255) as usize;
        let kk = (k[lane] & 255) as usize;
        gi0[lane] = perm_mod(ii + perm(jj + perm(kk)));
        gi1[lane] = perm_mod(
            ii + i1[lane] as usize + perm(jj + j1[lane] as usize + perm(kk + k1[lane] as usize)),
        );
        gi2[lane] = perm_mod(
            ii + i2[lane] as usize + perm(jj + j2[lane] as usize + perm(kk + k2[lane] as usize)),
        );
        gi3[lane] = perm_mod(ii + 1 + perm(jj + 1 + perm(kk + 1)));
    }
    (gi0, gi1, gi2, gi3)
}

/// 3D Simplex noise over four lanes. Permutation/gradient selection stays
/// scalar per lane; the coordinate arithmetic and corner accumulation use SIMD.
fn simplex_noise_x4(xin: f32x4, yin: f32x4, zin: f32x4) -> f32x4 {
    let f3 = f32x4::splat(1.0 / 3.0);
    let s = (xin + yin + zin) * f3;
    let i = fastfloor_x4(xin + s);
    let j = fastfloor_x4(yin + s);
    let k = fastfloor_x4(zin + s);
    let g3 = f32x4::splat(1.0 / 6.0);
    let t = i64x4_to_f32x4([
        i[0] + j[0] + k[0],
        i[1] + j[1] + k[1],
        i[2] + j[2] + k[2],
        i[3] + j[3] + k[3],
    ]) * g3;
    let x0 = xin - (i64x4_to_f32x4(i) - t);
    let y0 = yin - (i64x4_to_f32x4(j) - t);
    let z0 = zin - (i64x4_to_f32x4(k) - t);

    let (i1, j1, k1, i2, j2, k2) = simplex_step_offsets(x0, y0, z0);
    let x1 = x0 - i64x4_to_f32x4(i1) + g3;
    let y1 = y0 - i64x4_to_f32x4(j1) + g3;
    let z1 = z0 - i64x4_to_f32x4(k1) + g3;
    let x2 = x0 - i64x4_to_f32x4(i2) + f32x4::splat(2.0) * g3;
    let y2 = y0 - i64x4_to_f32x4(j2) + f32x4::splat(2.0) * g3;
    let z2 = z0 - i64x4_to_f32x4(k2) + f32x4::splat(2.0) * g3;
    let x3 = x0 - f32x4::splat(1.0) + f32x4::splat(3.0) * g3;
    let y3 = y0 - f32x4::splat(1.0) + f32x4::splat(3.0) * g3;
    let z3 = z0 - f32x4::splat(1.0) + f32x4::splat(3.0) * g3;

    let (gi0, gi1, gi2, gi3) = simplex_gradient_indices(i, j, k, i1, j1, k1, i2, j2, k2);
    let n0 = simplex_corner_at_x4(gi0, x0, y0, z0);
    let n1 = simplex_corner_at_x4(gi1, x1, y1, z1);
    let n2 = simplex_corner_at_x4(gi2, x2, y2, z2);
    let n3 = simplex_corner_at_x4(gi3, x3, y3, z3);
    f32x4::splat(32.0) * (n0 + n1 + n2 + n3)
}

/// 3-octave Simplex sum over four lanes ([`OCTAVE_F`], [`OCTAVE_A`]).
fn simplex_2d_x4(x: f32x4, y: f32x4, zoom: f32, tilt: f32) -> f32x4 {
    let mut total = f32x4::splat(0.0);
    for o in 0..3 {
        let w = match o {
            0 => 1.0 - 0.6 * tilt,
            1 => 1.0,
            _ => 1.0 + 0.8 * tilt,
        };
        total += simplex_noise_x4(
            x * f32x4::splat(OCTAVE_F[o]) / f32x4::splat(zoom),
            y * f32x4::splat(OCTAVE_F[o]) / f32x4::splat(zoom),
            f32x4::splat(o as f32),
        ) * f32x4::splat(OCTAVE_A[o])
            * f32x4::splat(w);
    }
    total
}

/// Photographic-paper response sigmoid (grain.c `paper_resp`).
fn paper_resp(exposure: f32, mb: f32, gp: f32) -> f32 {
    let delta = GRAIN_LUT_DELTA_MAX * ((mb / 100.0) * GRAIN_LUT_DELTA_MIN.ln()).exp();
    (1.0 + 2.0 * delta) / (1.0 + (4.0 * gp * (0.5 - exposure) / (1.0 + 2.0 * delta)).exp()) - delta
}

/// Inverse paper response (grain.c `paper_resp_inverse`).
fn paper_resp_inverse(density: f32, mb: f32, gp: f32) -> f32 {
    let delta = GRAIN_LUT_DELTA_MAX * ((mb / 100.0) * GRAIN_LUT_DELTA_MIN.ln()).exp();
    -((1.0 + 2.0 * delta) / (density + delta) - 1.0).ln() * (1.0 + 2.0 * delta) / (4.0 * gp) + 0.5
}

/// 2D response LUT in [0,1] L units (darktable bakes 0..100). x-axis = grain
/// value `gu` in [-0.5,0.5], y-axis = L in [0,1].
pub(crate) fn evaluate_grain_lut(mb: f32) -> Vec<f32> {
    let mut lut = vec![0.0_f32; GRAIN_LUT_SIZE * GRAIN_LUT_SIZE];
    let gp = GRAIN_PAPER_GAMMA;
    for i in 0..GRAIN_LUT_SIZE {
        let gu = i as f32 / (GRAIN_LUT_SIZE - 1) as f32 - 0.5;
        for j in 0..GRAIN_LUT_SIZE {
            let l = j as f32 / (GRAIN_LUT_SIZE - 1) as f32;
            lut[j * GRAIN_LUT_SIZE + i] =
                paper_resp(gu + paper_resp_inverse(l, mb, gp), mb, gp) - l;
        }
    }
    lut
}

/// Six finite preset responses, shared by CPU renders and GPU plans.
pub(crate) fn response_lut(film: FilmGrainType) -> Arc<[f32]> {
    static RESPONSES: [OnceLock<Arc<[f32]>>; 6] = [const { OnceLock::new() }; 6];
    let index = match film {
        FilmGrainType::Generic => 0,
        FilmGrainType::KodakTriX => 1,
        FilmGrainType::KodakPortra => 2,
        FilmGrainType::IlfordDelta => 3,
        FilmGrainType::FujifilmNeopan => 4,
        FilmGrainType::Custom => 5,
    };
    RESPONSES[index]
        .get_or_init(|| evaluate_grain_lut(preset(film).0).into())
        .clone()
}

/// Bilinear 2D LUT lookup (grain.c `dt_lut_lookup_2d_1c`).
#[inline]
fn lut_lookup(lut: &[f32], gx: f32, ly: f32) -> f32 {
    let s = GRAIN_LUT_SIZE;
    let xf = ((gx + 0.5) * (s - 1) as f32).clamp(0.0, (s - 1) as f32);
    let yf = (ly * (s - 1) as f32).clamp(0.0, (s - 1) as f32);
    let x0 = (xf as usize).min(s - 2);
    let y0 = (yf as usize).min(s - 2);
    let x1 = x0 + 1;
    let y1 = y0 + 1;
    let dx = xf - x0 as f32;
    let dy = yf - y0 as f32;
    let l00 = lut[y0 * s + x0];
    let l01 = lut[y0 * s + x1];
    let l10 = lut[y1 * s + x0];
    let l11 = lut[y1 * s + x1];
    let xy0 = (1.0 - dy) * l00 + dy * l10;
    let xy1 = (1.0 - dy) * l01 + dy * l11;
    xy0 * (1.0 - dx) + xy1 * dx
}

#[inline]
fn lut_lookup_x4(lut: &[f32], gx: f32x4, ly: f32x4) -> f32x4 {
    let gx = gx.to_array();
    let ly = ly.to_array();
    f32x4::from([
        lut_lookup(lut, gx[0], ly[0]),
        lut_lookup(lut, gx[1], ly[1]),
        lut_lookup(lut, gx[2], ly[2]),
        lut_lookup(lut, gx[3], ly[3]),
    ])
}

/// FilmGrainType -> (midtones_bias, size multiplier, roughness tilt add).
/// RedLnx presets from a film-stock survey, tuned by eye. `Custom` is neutral.
pub(crate) fn preset(film: FilmGrainType) -> (f32, f32, f32) {
    match film {
        FilmGrainType::Generic => (40.0, 1.0, 0.0),
        FilmGrainType::KodakTriX => (55.0, 1.35, 0.20),
        FilmGrainType::KodakPortra => (35.0, 0.80, -0.10),
        FilmGrainType::IlfordDelta => (22.0, 0.65, -0.20),
        FilmGrainType::FujifilmNeopan => (45.0, 1.05, 0.05),
        FilmGrainType::Custom => (50.0, 1.0, 0.0),
    }
}

/// The operator's own identity gate: disabled or amount <= 0.
pub fn is_identity(grain: &GrainSettings) -> bool {
    !grain.enabled || grain.amount <= 0.0
}

/// Film grain (darktable port) in Oklab L.
pub fn apply(image: &mut LinearImage, grain: &GrainSettings) {
    apply_in(image, grain, (image.width, image.height), (0, 0), 0.0);
}

/// [`apply`] on a buffer that is the rectangle at `origin` of a `canvas`: the
/// field is normalised to the canvas's shorter side and sampled at each
/// pixel's canvas coordinate; `exposure_ev` shifts the Oklab L envelope onto
/// the exposed midtones so post-exposure does not amplify or crush grain.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    grain: &GrainSettings,
    canvas: (u32, u32),
    origin: (u32, u32),
    exposure_ev: f32,
) {
    if is_identity(grain) {
        return;
    }
    let (_, size_mul, rough_tilt) = preset(grain.film_type);
    let strength = (grain.amount / 100.0).clamp(0.0, 1.0);
    // GrainSize -> darktable coarseness/zoom. zoom = (1 + 8*s)/800
    // with s the preset-scaled size in [0,1] (bigger = coarser).
    let size01 = ((grain.size / 100.0).clamp(0.0, 1.0) * size_mul).clamp(0.0, 1.5);
    let zoom = (1.0 + 8.0 * size01) / 800.0;
    // GrainFrequency ("Roughness") -> octave-amplitude tilt.
    let tilt = ((grain.roughness / 100.0).clamp(0.0, 1.0) + rough_tilt).clamp(0.0, 1.0);

    let lut = response_lut(grain.film_type);
    let w = image.width as usize;
    let (cw, ch) = (canvas.0 as usize, canvas.1 as usize);
    // Normalise to the shorter side so grain is square-pixel and
    // resolution-independent (grain.c `wd`). Fixed deterministic seed.
    let wd = (cw.min(ch).max(1)) as f32;
    let seed = 17.0_f32;
    // Oklab L scales with the cube root of linear light.
    let l_gain_scalar = super::recipe::linear_ev_gain(exposure_ev).cbrt();
    let l_gain = f32x4::splat(l_gain_scalar);
    let inv_l_gain = f32x4::splat(1.0 / l_gain_scalar);

    let inv_wd = f32x4::splat(1.0 / wd);
    let seed = f32x4::splat(seed);
    let strength = f32x4::splat(strength * GRAIN_LIGHTNESS_STRENGTH_SCALE);
    let zero = f32x4::splat(0.0);
    let one = f32x4::splat(1.0);

    process_oklab_simd_coords_at(&mut image.pixels, w, origin, |big_l, a, b, px, py| {
        let x = px * inv_wd;
        let y = py * inv_wd;
        let noise = simplex_2d_x4(x + seed, y, zoom, tilt);
        let gu = noise * strength;
        let l_exp = (big_l * l_gain).max(zero).min(one);
        let dl = lut_lookup_x4(&lut, gu, l_exp) * inv_l_gain;
        (big_l + dl, a, b)
    });
}
