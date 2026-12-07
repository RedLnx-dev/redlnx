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
// X-Trans Markesteijn demosaic — faithful port of darktable's cache-optimal
// implementation (`xtrans_markesteijn_interpolate`, 3-pass) + the VNG-linear
// border pass (`_vng_lininterpolate`) it runs at its tail, from
// `src/iop/demosaicing/{xtrans.c,vng.c}`, Copyright (C) 2010-2026 darktable
// developers, GPL-3.0-or-later. GPL-3 use from an AGPL-3.0 work is
// licence-compatible (AGPL-3.0 §13) — same basis as highlights.rs. This is
// original AGPL-3.0 code: the darktable idea/kernel is transcribed
// line-by-line (float, channel-planar, TS=122, per-sub-pass padding), not
// copied.
//
// Frank Markesteijn's algorithm in darktable's 122² L2-resident float layout,
// gated against the darktable oracle at float
// tolerance. Line refs below are to xtrans.c.
//
// The outer tile-row (`top`) loop is parallelised with rayon + per-thread
// scratch, mirroring darktable's `DT_OMP_FOR`; each tile-row writes a
// disjoint band of output rows so the result is bit-identical to a sequential
// run and to the darktable oracle.

use rawler::CFA;
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;
use wide::{f32x8, u8x16};

const TS: i32 = 122; // DT_MARKESTEIJN_TS
const TSS: i32 = TS * TS;

// xtrans.c:53-56
const ORTH: [i32; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
const PATT: [[i32; 16]; 2] = [
    [0, 1, 0, -1, 2, 0, -1, 0, 1, 1, 1, -1, 0, 0, 0, 0],
    [0, 1, 0, -2, 1, 0, -2, 0, 1, 1, -2, -2, 1, -1, -1, 1],
];

// `xtrans[row mod 6][col mod 6]`; `rem_euclid` keeps the negative offsets of
// the allhex setup (at worst `row - 1`) in range.
#[inline]
pub(crate) fn fcol(row: i32, col: i32, xtrans: &[[u8; 6]; 6]) -> u8 {
    let r = row.rem_euclid(6) as usize;
    let c = col.rem_euclid(6) as usize;
    xtrans[r][c]
}

pub(crate) fn build_xtrans_pattern(cfa: &CFA) -> [[u8; 6]; 6] {
    let mut pat = [[0u8; 6]; 6];
    // r,c index pat and feed cfa.color_at(r, c); not a plain container walk
    #[allow(clippy::needless_range_loop)]
    for r in 0..6 {
        for c in 0..6 {
            pat[r][c] = cfa.color_at(r, c).min(2) as u8;
        }
    }
    pat
}

#[inline]
fn clamps(a: f32, l: f32, h: f32) -> f32 {
    // darktable CLAMPS(A,L,H)
    if a > l { if a < h { a } else { h } } else { l }
}

#[inline]
fn sqrf(a: f32) -> f32 {
    a * a
}

#[inline]
fn load_f32x8(values: &[f32], start: usize) -> f32x8 {
    f32x8::from(<[f32; 8]>::try_from(&values[start..start + 8]).unwrap())
}

#[inline]
fn load_u8x16(values: &[u8], start: usize) -> u8x16 {
    u8x16::from(<[u8; 16]>::try_from(&values[start..start + 16]).unwrap())
}

#[inline]
fn ypbpr_x8(rgb: &[[f32; 3]], start: usize, yuv: &mut [f32], p: usize, tss: usize) {
    let red = f32x8::from(std::array::from_fn(|lane| rgb[start + lane][0]));
    let green = f32x8::from(std::array::from_fn(|lane| rgb[start + lane][1]));
    let blue = f32x8::from(std::array::from_fn(|lane| rgb[start + lane][2]));
    let y = red * f32x8::splat(0.2627) + green * f32x8::splat(0.6780) + blue * f32x8::splat(0.0593);
    yuv[p..p + 8].copy_from_slice(&y.to_array());
    yuv[tss + p..tss + p + 8].copy_from_slice(&((blue - y) * f32x8::splat(0.56433)).to_array());
    yuv[2 * tss + p..2 * tss + p + 8]
        .copy_from_slice(&((red - y) * f32x8::splat(0.67815)).to_array());
}

#[inline]
fn homogeneity_x8(drv: &[f32], homo: &mut [u8], p: usize, tss: usize, ndir: usize) {
    let mut threshold = load_f32x8(drv, p);
    for d in 1..ndir {
        threshold = threshold.min(load_f32x8(drv, d * tss + p));
    }
    threshold *= f32x8::splat(8.0);

    let one = f32x8::splat(1.0);
    let zero = f32x8::splat(0.0);
    for d in 0..ndir {
        let mut count = zero;
        for vv in -1..=1i32 {
            for hh in -1..=1i32 {
                let start = (d * tss) as i32 + p as i32 + vv * TS + hh;
                count += threshold
                    .simd_ge(load_f32x8(drv, start as usize))
                    .select(one, zero);
            }
        }
        let count = count.to_array();
        let out = d * tss + p;
        for lane in 0..8 {
            homo[out + lane] = count[lane] as u8;
        }
    }
}

#[inline]
fn rolling_sum_row_wide(
    homo: &[u8],
    homosum: &mut [u8],
    d: usize,
    row: i32,
    mcol: i32,
    pad_tile: i32,
    tss: usize,
) {
    let mut vertical = [0u8; TS as usize];
    let base = d * tss + (row * TS) as usize;
    let mut col = pad_tile - 4;
    while col + 16 <= mcol - pad_tile {
        let mut sum = u8x16::splat(0);
        for vv in -2..=2i32 {
            let start = d * tss + ((row + vv) * TS + col + 2) as usize;
            sum += load_u8x16(homo, start);
        }
        vertical[col as usize..col as usize + 16].copy_from_slice(&sum.to_array());
        col += 16;
    }
    while col < mcol - pad_tile {
        let mut sum = 0u8;
        for vv in -2..=2i32 {
            sum = sum.wrapping_add(homo[(d as i32 * TSS + (row + vv) * TS + col + 2) as usize]);
        }
        vertical[col as usize] = sum;
        col += 1;
    }

    col = pad_tile;
    while col + 16 <= mcol - pad_tile {
        let c = col as usize;
        let sum = load_u8x16(&vertical, c)
            + load_u8x16(&vertical, c - 1)
            + load_u8x16(&vertical, c - 2)
            + load_u8x16(&vertical, c - 3)
            + load_u8x16(&vertical, c - 4);
        homosum[base + c..base + c + 16].copy_from_slice(&sum.to_array());
        col += 16;
    }
    while col < mcol - pad_tile {
        let c = col as usize;
        homosum[base + c] = vertical[c]
            .wrapping_add(vertical[c - 1])
            .wrapping_add(vertical[c - 2])
            .wrapping_add(vertical[c - 3])
            .wrapping_add(vertical[c - 4]);
        col += 1;
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    use super::TS;

    pub(super) fn available() -> bool {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn ypbpr_x8(
        rgb: &[[f32; 3]],
        start: usize,
        yuv: &mut [f32],
        p: usize,
        tss: usize,
    ) {
        let red: [f32; 8] = std::array::from_fn(|lane| rgb[start + lane][0]);
        let green: [f32; 8] = std::array::from_fn(|lane| rgb[start + lane][1]);
        let blue: [f32; 8] = std::array::from_fn(|lane| rgb[start + lane][2]);
        unsafe {
            let red = _mm256_loadu_ps(red.as_ptr());
            let green = _mm256_loadu_ps(green.as_ptr());
            let blue = _mm256_loadu_ps(blue.as_ptr());
            let y = _mm256_add_ps(
                _mm256_add_ps(
                    _mm256_mul_ps(red, _mm256_set1_ps(0.2627)),
                    _mm256_mul_ps(green, _mm256_set1_ps(0.6780)),
                ),
                _mm256_mul_ps(blue, _mm256_set1_ps(0.0593)),
            );
            _mm256_storeu_ps(yuv.as_mut_ptr().add(p), y);
            _mm256_storeu_ps(
                yuv.as_mut_ptr().add(tss + p),
                _mm256_mul_ps(_mm256_sub_ps(blue, y), _mm256_set1_ps(0.56433)),
            );
            _mm256_storeu_ps(
                yuv.as_mut_ptr().add(2 * tss + p),
                _mm256_mul_ps(_mm256_sub_ps(red, y), _mm256_set1_ps(0.67815)),
            );
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn homogeneity_x8(
        drv: &[f32],
        homo: &mut [u8],
        p: usize,
        tss: usize,
        ndir: usize,
    ) {
        unsafe {
            let mut threshold = _mm256_loadu_ps(drv.as_ptr().add(p));
            for d in 1..ndir {
                threshold =
                    _mm256_min_ps(threshold, _mm256_loadu_ps(drv.as_ptr().add(d * tss + p)));
            }
            threshold = _mm256_mul_ps(threshold, _mm256_set1_ps(8.0));
            let one = _mm256_set1_ps(1.0);
            for d in 0..ndir {
                let mut count = _mm256_setzero_ps();
                for vv in -1..=1i32 {
                    for hh in -1..=1i32 {
                        let start = (d * tss) as i32 + p as i32 + vv * TS + hh;
                        let values = _mm256_loadu_ps(drv.as_ptr().add(start as usize));
                        let mask = _mm256_cmp_ps(values, threshold, _CMP_LE_OQ);
                        count = _mm256_add_ps(count, _mm256_and_ps(mask, one));
                    }
                }
                let mut lanes = [0.0f32; 8];
                _mm256_storeu_ps(lanes.as_mut_ptr(), count);
                let out = d * tss + p;
                for lane in 0..8 {
                    homo[out + lane] = lanes[lane] as u8;
                }
            }
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
mod avx2 {
    pub(super) fn available() -> bool {
        false
    }
}

#[inline]
fn ypbpr_x8_dispatch(
    rgb: &[[f32; 3]],
    start: usize,
    yuv: &mut [f32],
    p: usize,
    tss: usize,
    use_avx2: bool,
) {
    #[cfg(target_arch = "x86_64")]
    if use_avx2 {
        unsafe { avx2::ypbpr_x8(rgb, start, yuv, p, tss) };
        return;
    }
    let _ = use_avx2;
    ypbpr_x8(rgb, start, yuv, p, tss);
}

#[inline]
fn homogeneity_x8_dispatch(
    drv: &[f32],
    homo: &mut [u8],
    p: usize,
    tss: usize,
    ndir: usize,
    use_avx2: bool,
) {
    #[cfg(target_arch = "x86_64")]
    if use_avx2 {
        unsafe { avx2::homogeneity_x8(drv, homo, p, tss, ndir) };
        return;
    }
    let _ = use_avx2;
    homogeneity_x8(drv, homo, p, tss, ndir);
}

/// darktable `_hexmap(row,col,allhex)` = `allhex[(row+600)%3][(col+600)%3]`.
#[inline]
fn hexmap(row: i32, col: i32, allhex: &[[[i32; 8]; 3]; 3]) -> &[i32; 8] {
    &allhex[row.rem_euclid(3) as usize][col.rem_euclid(3) as usize]
}

/// darktable 1-pass Markesteijn X-Trans demosaic, the default X-Trans kernel.
/// Returns camera-RGB linear, before colour matrix and WB (as the Bayer
/// kernels). The CFA is consumed as-is, not white-balanced (as the darktable
/// oracle): demosaicing non-WB does not regenerate the X-Trans maze.
pub fn demosaic_1pass(frame: &RawLinearFrame, cfa: &CFA) -> Vec<[f32; 3]> {
    demosaic_1pass_cancellable(frame, cfa, &|| false).expect("never-abort")
}

pub fn demosaic_3pass(frame: &RawLinearFrame, cfa: &CFA) -> Vec<[f32; 3]> {
    demosaic_3pass_cancellable(frame, cfa, &|| false).expect("never-abort")
}

pub(crate) fn demosaic_1pass_cancellable(
    frame: &RawLinearFrame,
    cfa: &CFA,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    demosaic_with_passes(frame, cfa, 1, should_abort)
}

pub(crate) fn demosaic_3pass_cancellable(
    frame: &RawLinearFrame,
    cfa: &CFA,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    demosaic_with_passes(frame, cfa, 3, should_abort)
}

fn demosaic_with_passes(
    frame: &RawLinearFrame,
    cfa: &CFA,
    passes: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    let width = frame.width;
    let height = frame.height;
    let xtrans = build_xtrans_pattern(cfa);

    let inp = super::demosaic::input::active_cfa(frame);

    let out4 = markesteijn_interpolate(inp.as_ref(), width, height, &xtrans, passes, should_abort)?;
    let mut out = vec![[0.0f32; 3]; width * height];
    for i in 0..width * height {
        out[i] = [out4[4 * i], out4[4 * i + 1], out4[4 * i + 2]];
    }
    Some(out)
}

// Per-tile scratch, one set per rayon thread (`for_each_init`, darktable's
// per-thread buffer). Separate buffers: the C aliasing only saves memory.
struct Scratch {
    rgb: Vec<[f32; 3]>,
    yuv: Vec<f32>,
    drv: Vec<f32>,
    gmin: Vec<f32>,
    gmax: Vec<f32>,
    homo: Vec<u8>,
    homosum: Vec<u8>,
}

impl Scratch {
    fn new(ndir: usize) -> Self {
        let tss = TSS as usize;
        Self {
            rgb: vec![[0.0f32; 3]; ndir * tss],
            yuv: vec![0.0f32; 3 * tss],
            drv: vec![0.0f32; ndir * tss],
            gmin: vec![0.0f32; tss],
            gmax: vec![0.0f32; tss],
            homo: vec![0u8; ndir * tss],
            homosum: vec![0u8; ndir * tss],
        }
    }
}

// Faithful transcription of `xtrans_markesteijn_interpolate` (xtrans.c:45-513).
// `out4` is the 4-wide (RGB + pad) camera-RGB buffer, exactly as darktable, so
// the pointer arithmetic and the `_vng_lininterpolate` border transcribe 1:1.
#[allow(
    clippy::needless_range_loop,
    clippy::too_many_lines,
    clippy::manual_range_contains
)]
fn markesteijn_interpolate(
    inp: &[f32],
    width: usize,
    height: usize,
    xtrans: &[[u8; 6]; 6],
    passes: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let w = width as i32;
    let h = height as i32;
    // dir[4] = { 1, TS, TS+1, TS-1 } (xtrans.c:56)
    let dir = [1i32, TS, TS + 1, TS - 1];
    let ndir: usize = 4 << ((passes > 1) as usize); // 8 for 3-pass

    let mut out4 = vec![0.0f32; 4 * width * height];

    // ---- allhex + solitary-green offsets (xtrans.c:58-98) ----
    let mut allhex = [[[0i32; 8]; 3]; 3];
    let mut sgrow: i32 = 0;
    let mut sgcol: i32 = 0;
    for row in 0..3i32 {
        for col in 0..3i32 {
            let mut ng = 0i32;
            let mut d = 0usize;
            while d < 10 {
                let g = (fcol(row, col, xtrans) == 1) as i32;
                if fcol(row + ORTH[d], col + ORTH[d + 2], xtrans) == 1 {
                    ng = 0;
                } else {
                    ng += 1;
                }
                if ng == 4 {
                    sgrow = row;
                    sgcol = col;
                }
                if ng == g + 1 {
                    for c in 0..8usize {
                        let v = ORTH[d] * PATT[g as usize][c * 2]
                            + ORTH[d + 1] * PATT[g as usize][c * 2 + 1];
                        let hh = ORTH[d + 2] * PATT[g as usize][c * 2]
                            + ORTH[d + 3] * PATT[g as usize][c * 2 + 1];
                        allhex[row as usize][col as usize][c ^ ((g as usize * 2) & d)] =
                            hh + v * TS;
                    }
                }
                d += 2;
            }
        }
    }

    let tss = TSS as usize;
    let use_avx2 = avx2::available();
    let pad_tile = if passes == 1 { 12 } else { 17 };
    let step = TS - pad_tile * 2;

    // Parallel tile-rows (darktable `DT_OMP_FOR` on `top`). Each `top` writes a
    // disjoint band of global rows [top+pad_tile, min(top+TS,h+pad)-pad); the
    // bands partition the image, and every output pixel comes from exactly one
    // tile with no cross-tile reduction, so the result is bit-identical to the
    // sequential path.
    let mut tops = Vec::new();
    let mut t = -pad_tile;
    while t < h - pad_tile {
        tops.push(t);
        t += step;
    }
    let mut bands: Vec<&mut [f32]> = Vec::with_capacity(tops.len());
    let mut rest = out4.as_mut_slice();
    let mut prev = 0usize;
    for &top in &tops {
        let r_hi = ((top + TS).min(h + pad_tile) - pad_tile).clamp(0, h) as usize;
        let (band, tail) = rest.split_at_mut((r_hi - prev) * 4 * width);
        bands.push(band);
        rest = tail;
        prev = r_hi;
    }

    // Cooperative abort at tile-row boundaries: bands are independent, so a
    // band not started changes no other band's pixels. A superseded caller gets
    // `None`, never a half-filled plane.
    bands.into_par_iter().zip(tops).try_for_each_init(
        || Scratch::new(ndir),
        |scratch, (band, top)| {
            if should_abort() {
                return None;
            }
            let Scratch {
                rgb,
                yuv,
                drv,
                gmin,
                gmax,
                homo,
                homosum,
            } = scratch;
            let mut left = -pad_tile;
            while left < w - pad_tile {
                let mrow = (top + TS).min(h + pad_tile);
                let mcol = (left + TS).min(w + pad_tile);

                // ---- copy tile from `inp`, mirror/interpolate beyond edges (134-178) ----
                for row in top..mrow {
                    for col in left..mcol {
                        let p = ((row - top) * TS + (col - left)) as usize; // rgb[0][r][c]
                        if col >= 0 && row >= 0 && col < w && row < h {
                            let f = fcol(row, col, xtrans) as usize;
                            for c in 0..3usize {
                                rgb[p][c] = if c == f {
                                    inp[width * row as usize + col as usize].max(0.0)
                                } else {
                                    0.0
                                };
                            }
                        } else {
                            let c = fcol(row, col, xtrans) as usize;
                            for cc in 0..3usize {
                                if cc != c {
                                    rgb[p][cc] = 0.0;
                                } else {
                                    let cy = translate(row, h);
                                    let cx = translate(col, w);
                                    if c == fcol(cy, cx, xtrans) as usize {
                                        rgb[p][c] = inp[width * cy as usize + cx as usize].max(0.0);
                                    } else {
                                        let mut sum = 0.0f32;
                                        let mut count = 0u32;
                                        for y in (row - 1)..=(row + 1) {
                                            for x in (col - 1)..=(col + 1) {
                                                let yy = translate(y, h);
                                                let xx = translate(x, w);
                                                if fcol(yy, xx, xtrans) as usize == c {
                                                    sum += inp[width * yy as usize + xx as usize]
                                                        .max(0.0);
                                                    count += 1;
                                                }
                                            }
                                        }
                                        rgb[p][c] = sum / count as f32;
                                    }
                                }
                            }
                        }
                    }
                }

                // duplicate rgb[0] to rgb[1..3] (181-182)
                for c in 1..=3usize {
                    rgb.copy_within(0..tss, c * tss);
                }

                // ---- green1/green3 min/max (194-241) ----
                const PAD_G1_G3: i32 = 3;
                let mut row = top + PAD_G1_G3;
                while row < mrow - PAD_G1_G3 {
                    let mut min = f32::MAX;
                    let mut max = 0.0f32;
                    let mut col = left + PAD_G1_G3;
                    while col < mcol - PAD_G1_G3 {
                        if fcol(row, col, xtrans) == 1 {
                            min = f32::MAX;
                            max = 0.0;
                            col += 1;
                            continue;
                        }
                        if max == 0.0 {
                            let base = (row - top) * TS + (col - left);
                            let hex = hexmap(row, col, &allhex);
                            for c in 0..6usize {
                                let val = rgb[(base + hex[c]) as usize][1];
                                if min > val {
                                    min = val;
                                }
                                if max < val {
                                    max = val;
                                }
                            }
                        }
                        let li = ((row - top) * TS + (col - left)) as usize;
                        gmin[li] = min;
                        gmax[li] = max;
                        match (row - sgrow) % 3 {
                            1 if row < mrow - 4 => {
                                row += 1;
                                col -= 1;
                            }
                            2 => {
                                min = f32::MAX;
                                max = 0.0;
                                col += 2;
                                if col < mcol - 4 && row > top + 3 {
                                    row -= 1;
                                }
                            }
                            _ => {}
                        }
                        col += 1;
                    }
                    row += 1;
                }

                // ---- interpolate green in 4 directions (245-265) ----
                const PAD_G_INTERP: i32 = 3;
                for row in (top + PAD_G_INTERP)..(mrow - PAD_G_INTERP) {
                    for col in (left + PAD_G_INTERP)..(mcol - PAD_G_INTERP) {
                        let f = fcol(row, col, xtrans) as usize;
                        if f == 1 {
                            continue;
                        }
                        let base = (row - top) * TS + (col - left);
                        let bp = base as usize;
                        let hex = *hexmap(row, col, &allhex);
                        let mut color = [0.0f32; 8];
                        let g = |k: i32| rgb[(base + k) as usize][1];
                        let ff = |k: i32| rgb[(base + k) as usize][f];
                        color[0] = 0.6796875 * (g(hex[1]) + g(hex[0]))
                            - 0.1796875 * (g(2 * hex[1]) + g(2 * hex[0]));
                        color[1] = 0.87109375 * g(hex[3])
                            + g(hex[2]) * 0.13
                            + 0.359375 * (ff(0) - ff(-hex[2]));
                        for c in 0..2usize {
                            color[2 + c] = 0.640625 * g(hex[4 + c])
                                + 0.359375 * g(-2 * hex[4 + c])
                                + 0.12890625
                                    * (2.0 * ff(0) - ff(3 * hex[4 + c]) - ff(-3 * hex[4 + c]));
                        }
                        let sel = ((row - sgrow) % 3 == 0) as usize; // !((row-sgrow)%3)
                        for c in 0..4usize {
                            rgb[(c ^ sel) * tss + bp][1] = clamps(color[c], gmin[bp], gmax[bp]);
                        }
                    }
                }

                // ---- multipass loop (267-393) ----
                let mut rgbo: usize = 0; // rgb += 4 -> base direction offset
                for pass in 0..passes {
                    if pass == 1 {
                        // memcpy(rgb+4, rgb, sizeof(*rgb)*4); rgb += 4;  (273-274)
                        rgb.copy_within(0..4 * tss, 4 * tss);
                        rgbo = 4;
                    }

                    // recalc green from interpolated closer pixels (278-295)
                    const PAD_G_RECALC: i32 = 6;
                    if pass != 0 {
                        for row in (top + PAD_G_RECALC)..(mrow - PAD_G_RECALC) {
                            for col in (left + PAD_G_RECALC)..(mcol - PAD_G_RECALC) {
                                let f = fcol(row, col, xtrans) as usize;
                                if f == 1 {
                                    continue;
                                }
                                let bp0 = ((row - top) * TS + (col - left)) as usize;
                                let hex = *hexmap(row, col, &allhex);
                                for d in 3..6usize {
                                    let db = (rgbo
                                        + ((d - 2) ^ (((row - sgrow) % 3 == 0) as usize)))
                                        * tss;
                                    let base = (db + bp0) as i32;
                                    let g = |k: i32| rgb[(base + k) as usize][1];
                                    let ff = |k: i32| rgb[(base + k) as usize][f];
                                    let val = g(-2 * hex[d]) + 2.0 * g(hex[d])
                                        - ff(-2 * hex[d])
                                        - 2.0 * ff(hex[d])
                                        + 3.0 * ff(0);
                                    rgb[db + bp0][1] = clamps(val / 3.0, gmin[bp0], gmax[bp0]);
                                }
                            }
                        }
                    }

                    // red & blue for solitary green pixels (297-347)
                    let pad_rb_g = if passes == 1 { 6 } else { 5 };
                    let mut row = (top - sgrow + pad_rb_g + 2) / 3 * 3 + sgrow;
                    while row < mrow - pad_rb_g {
                        let mut col = (left - sgcol + pad_rb_g + 2) / 3 * 3 + sgcol;
                        while col < mcol - pad_rb_g {
                            let bp0 = (row - top) * TS + (col - left);
                            let mut hh = fcol(row, col + 1, xtrans) as i32;
                            let mut diff = [0.0f32; 6];
                            let mut color = [[0.0f32; 6]; 2];
                            let mut i = 1i32;
                            let mut rdir = 0i32; // rfx advance in TSS units (rfx += TS*TS)
                            for d in 0..6usize {
                                let mut hloc = hh;
                                for c in 0..2usize {
                                    let base = (rgbo as i32) * TSS + rdir * TSS + bp0;
                                    let ic = i << c;
                                    let g1 = |k: i32| rgb[(base + k) as usize][1];
                                    let gh = |k: i32| rgb[(base + k) as usize][hloc as usize];
                                    let gg = 2.0 * g1(0) - g1(ic) - g1(-ic);
                                    color[(hloc != 0) as usize][d] = gg + gh(ic) + gh(-ic);
                                    if d > 1 {
                                        diff[d] +=
                                            sqrf(g1(ic) - g1(-ic) - gh(ic) + gh(-ic)) + sqrf(gg);
                                    }
                                    hloc ^= 2;
                                }
                                hh = hloc; // h ^= 2 twice per c-loop returns to hh; net h ^=2 at d-step below
                                if d < 2 || (d & 1) != 0 {
                                    let d_out = d - ((d > 1 && diff[d - 1] < diff[d]) as usize);
                                    let wbase = ((rgbo as i32) * TSS + rdir * TSS + bp0) as usize;
                                    rgb[wbase][0] = color[0][d_out] / 2.0;
                                    rgb[wbase][2] = color[1][d_out] / 2.0;
                                    rdir += 1;
                                }
                                i ^= TS ^ 1;
                                hh ^= 2;
                            }
                            col += 3;
                        }
                        row += 3;
                    }

                    // red for blue pixels and vice versa (349-366)
                    let pad_rb_br = if passes == 1 { 6 } else { 5 };
                    for row in (top + pad_rb_br)..(mrow - pad_rb_br) {
                        for col in (left + pad_rb_br)..(mcol - pad_rb_br) {
                            let f = 2 - fcol(row, col, xtrans) as i32;
                            if f == 1 {
                                continue;
                            }
                            let fu = f as usize;
                            let bp0 = (row - top) * TS + (col - left);
                            let c = if (row - sgrow) % 3 != 0 { TS } else { 1 };
                            let hh = 3 * (c ^ TS ^ 1);
                            for d in 0..4usize {
                                let base = (rgbo as i32) * TSS + (d as i32) * TSS + bp0;
                                let g1 = |k: i32| rgb[(base + k) as usize][1];
                                let gf = |k: i32| rgb[(base + k) as usize][fu];
                                let i = if d > 1
                                    || ((d as i32 ^ c) & 1) != 0
                                    || ((g1(0) - g1(c)).abs() + (g1(0) - g1(-c)).abs())
                                        < 2.0 * ((g1(0) - g1(hh)).abs() + (g1(0) - g1(-hh)).abs())
                                {
                                    c
                                } else {
                                    hh
                                };
                                rgb[base as usize][fu] =
                                    (gf(i) + gf(-i) + 2.0 * g1(0) - g1(i) - g1(-i)) / 2.0;
                            }
                        }
                    }

                    // fill red/blue for 2x2 green blocks (368-392)
                    let pad_g22 = if passes == 1 { 8 } else { 4 };
                    for row in (top + pad_g22)..(mrow - pad_g22) {
                        if (row - sgrow) % 3 == 0 {
                            continue;
                        }
                        for col in (left + pad_g22)..(mcol - pad_g22) {
                            if (col - sgcol) % 3 == 0 {
                                continue;
                            }
                            let bp0 = (row - top) * TS + (col - left);
                            let hex = *hexmap(row, col, &allhex);
                            let mut d = 0usize;
                            let mut rdir = 0i32;
                            while d < ndir {
                                let base = (rgbo as i32) * TSS + rdir * TSS + bp0;
                                let g1 = |k: i32| rgb[(base + k) as usize][1];
                                if hex[d] + hex[d + 1] != 0 {
                                    let gg = 3.0 * g1(0) - 2.0 * g1(hex[d]) - g1(hex[d + 1]);
                                    for c in (0..4usize).step_by(2) {
                                        let cv = |k: i32| rgb[(base + k) as usize][c];
                                        rgb[base as usize][c] =
                                            (gg + 2.0 * cv(hex[d]) + cv(hex[d + 1])) / 3.0;
                                    }
                                } else {
                                    let gg = 2.0 * g1(0) - g1(hex[d]) - g1(hex[d + 1]);
                                    for c in (0..4usize).step_by(2) {
                                        let cv = |k: i32| rgb[(base + k) as usize][c];
                                        rgb[base as usize][c] =
                                            (gg + cv(hex[d]) + cv(hex[d + 1])) / 2.0;
                                    }
                                }
                                d += 2;
                                rdir += 1;
                            }
                        }
                    }
                } // end multipass

                // rgb reset to buffer origin; mrow/mcol become tile-local (397-402)
                let mrow = mrow - top;
                let mcol = mcol - left;

                // ---- YPbPr + directional derivatives (410-441) ----
                for d in 0..ndir {
                    let pad_yuv = if passes == 1 { 8 } else { 13 };
                    for row in pad_yuv..(mrow - pad_yuv) {
                        let mut col = pad_yuv;
                        while col + 8 <= mcol - pad_yuv {
                            let p = (row * TS + col) as usize;
                            ypbpr_x8_dispatch(rgb, d * tss + p, yuv, p, tss, use_avx2);
                            col += 8;
                        }
                        while col < mcol - pad_yuv {
                            let rp = (d * tss) as i32 + row * TS + col;
                            let rx = rgb[rp as usize];
                            let y = 0.2627 * rx[0] + 0.6780 * rx[1] + 0.0593 * rx[2];
                            let p = (row * TS + col) as usize;
                            yuv[p] = y;
                            yuv[tss + p] = (rx[2] - y) * 0.56433;
                            yuv[2 * tss + p] = (rx[0] - y) * 0.67815;
                            col += 1;
                        }
                    }
                    let f = dir[d & 3];
                    let pad_drv = if passes == 1 { 9 } else { 14 };
                    for row in pad_drv..(mrow - pad_drv) {
                        for col in pad_drv..(mcol - pad_drv) {
                            let p = row * TS + col;
                            let yv = |ch: i32, k: i32| yuv[(ch * TSS + p + k) as usize];
                            let dv = sqrf(2.0 * yv(0, 0) - yv(0, f) - yv(0, -f))
                                + sqrf(2.0 * yv(1, 0) - yv(1, f) - yv(1, -f))
                                + sqrf(2.0 * yv(2, 0) - yv(2, f) - yv(2, -f));
                            drv[(d as i32 * TSS + p) as usize] = dv;
                        }
                    }
                }

                // ---- homogeneity maps (443-457) ----
                for v in homo.iter_mut() {
                    *v = 0;
                }
                let pad_homo = if passes == 1 { 10 } else { 15 };
                for row in pad_homo..(mrow - pad_homo) {
                    let mut col = pad_homo;
                    while col + 8 <= mcol - pad_homo {
                        let p = (row * TS + col) as usize;
                        homogeneity_x8_dispatch(drv, homo, p, tss, ndir, use_avx2);
                        col += 8;
                    }
                    while col < mcol - pad_homo {
                        let p = row * TS + col;
                        let mut tr = f32::MAX;
                        for d in 0..ndir {
                            let dv = drv[(d as i32 * TSS + p) as usize];
                            if tr > dv {
                                tr = dv;
                            }
                        }
                        tr *= 8.0;
                        for d in 0..ndir {
                            let mut acc = 0u8;
                            for vv in -1..=1i32 {
                                for hh in -1..=1i32 {
                                    let dv = drv
                                        [(d as i32 * TSS + (row + vv) * TS + (col + hh)) as usize];
                                    acc += (dv <= tr) as u8;
                                }
                            }
                            homo[(d as i32 * TSS + p) as usize] = acc;
                        }
                        col += 1;
                    }
                }

                // ---- 5x5 rolling sum of homogeneity (459-476) ----
                for d in 0..ndir {
                    for row in pad_tile..(mrow - pad_tile) {
                        rolling_sum_row_wide(homo, homosum, d, row, mcol, pad_tile, tss);
                    }
                }

                // ---- average the most homogeneous pixels (478-508) ----
                for row in pad_tile..(mrow - pad_tile) {
                    for col in pad_tile..(mcol - pad_tile) {
                        let p = row * TS + col;
                        let mut hm = [0u8; 8];
                        let mut maxval = 0u8;
                        for d in 0..ndir {
                            hm[d] = homosum[(d as i32 * TSS + p) as usize];
                            if maxval < hm[d] {
                                maxval = hm[d];
                            }
                        }
                        maxval -= maxval >> 3;
                        for d in 0..(ndir - 4) {
                            if hm[d] < hm[d + 4] {
                                hm[d] = 0;
                            } else if hm[d] > hm[d + 4] {
                                hm[d + 4] = 0;
                            }
                        }
                        let mut avg = [0.0f32; 4];
                        for d in 0..ndir {
                            if hm[d] >= maxval {
                                let rp = (d as i32 * TSS + p) as usize;
                                avg[0] += rgb[rp][0];
                                avg[1] += rgb[rp][1];
                                avg[2] += rgb[rp][2];
                                avg[3] += 1.0;
                            }
                        }
                        let gc = col + left;
                        let blr = (row - pad_tile) as usize; // band-local row = (row+top) - (top+pad_tile)
                        let o = 4 * (width * blr + gc as usize);
                        for c in 0..3usize {
                            band[o + c] = (avg[c] / avg[3]).max(0.0);
                        }
                    }
                }

                left += step;
            }
            Some(())
        },
    )?;

    // Must run last: it overwrites Markesteijn's ring (xtrans.c:512).
    vng_lininterpolate(&mut out4, inp, width, height, xtrans, pad_tile as usize);

    Some(out4)
}

// TRANSLATE(n, size) (xtrans.c:153): mirror an out-of-image coordinate.
#[inline]
fn translate(n: i32, size: i32) -> i32 {
    if n >= size { 2 * size - n - 2 } else { n.abs() }
}

// Faithful port of `_vng_lininterpolate` (vng.c:21-135) for X-Trans
// (filters == 9, colors == 3): colour-averaged outer frame, then lookup-driven
// linear interpolation of every pixel within `border` of an edge — real
// neighbours beat Markesteijn's mirrored tiles there (darktable `ed737c7d63`).
#[allow(clippy::needless_range_loop)]
fn vng_lininterpolate(
    out4: &mut [f32],
    inp: &[f32],
    width: usize,
    height: usize,
    xtrans: &[[u8; 6]; 6],
    border: usize,
) {
    let w = width as i32;
    let h = height as i32;
    let colors = 3usize;

    // border interpolate (vng.c:32-60)
    for row in 0..h {
        let mut col = 0i32;
        while col < w {
            if col == 1 && row >= 1 && row < h - 1 {
                col = w - 1;
            }
            let mut sum = [0.0f32; 4];
            let mut count = [0u8; 4];
            for y in (row - 1)..(row + 2) {
                for x in (col - 1)..(col + 2) {
                    if y >= 0 && x >= 0 && y < h && x < w {
                        let f = fcol(y, x, xtrans) as usize;
                        sum[f] += inp[(y * w + x) as usize].max(0.0);
                        count[f] += 1;
                    }
                }
            }
            let f = fcol(row, col, xtrans) as usize;
            let o = 4 * (row * w + col) as usize;
            for c in 0..colors {
                if c != f && count[c] != 0 {
                    out4[o + c] = sum[c] / count[c] as f32;
                } else {
                    out4[o + c] = inp[(row * w + col) as usize].max(0.0);
                }
            }
            col += 1;
        }
    }

    // interpolation lookup (vng.c:74-103): size == 6 for X-Trans
    let size = 6i32;
    // lookup[row][col] = (count, [(offset, weight, color)]*, [(color, totweight)]*, f)
    let mut lookup = vec![[0i32; 32]; (size * size) as usize];
    for row in 0..size {
        for col in 0..size {
            let cell = &mut lookup[(row * size + col) as usize];
            let mut ip = 1usize; // cell[0] holds the neighbour count
            let mut csum = [0i32; 4];
            let f = fcol(row, col, xtrans) as usize;
            for y in -1..=1i32 {
                for x in -1..=1i32 {
                    let weight = 1i32 << (((y == 0) as i32) + ((x == 0) as i32));
                    let color = fcol(row + y, col + x, xtrans) as usize;
                    if color == f {
                        continue;
                    }
                    cell[ip] = w * y + x;
                    cell[ip + 1] = weight;
                    cell[ip + 2] = color as i32;
                    ip += 3;
                    csum[color] += weight;
                }
            }
            cell[0] = ((ip - 1) / 3) as i32; // # of neighbouring pixels
            for c in 0..colors {
                if c != f {
                    cell[ip] = c as i32;
                    cell[ip + 1] = csum[c];
                    ip += 2;
                }
            }
            cell[ip] = f as i32;
        }
    }

    // linear interpolation over the border frame (vng.c:105-132)
    out4.par_chunks_mut(4 * width)
        .enumerate()
        .skip(1)
        .take(height.saturating_sub(2))
        .for_each(|(row, out_row)| {
            // The skipped set is the intersection of both axes, so a frame
            // narrower than twice the border keeps its whole row.
            let resume = width.saturating_sub(border);
            let skips = row >= border && row + border < height && resume > border;
            let mut col = 1usize;
            while col < width - 1 {
                if skips && col == border {
                    col = resume;
                    continue;
                }
                let cell = &lookup[(row % size as usize) * size as usize + (col % size as usize)];
                let mut sum = [0.0f32; 4];
                let base_in = row * width + col;
                let mut ip = 1usize;
                let count = cell[0];
                for _ in 0..count {
                    let off = cell[ip];
                    let weight = cell[ip + 1];
                    let color = cell[ip + 2] as usize;
                    let source = (base_in as i64 + i64::from(off)) as usize;
                    sum[color] += inp[source].max(0.0) * weight as f32;
                    ip += 3;
                }
                let o = 4 * col;
                for _ in 0..(colors - 1) {
                    let c = cell[ip] as usize;
                    let totw = cell[ip + 1];
                    out_row[o + c] = sum[c] / totw as f32;
                    ip += 2;
                }
                let fc = cell[ip] as usize;
                out_row[o + fc] = inp[base_in].max(0.0);
                // dt_vector_clipneg
                for c in 0..4usize {
                    if out_row[o + c] < 0.0 {
                        out_row[o + c] = 0.0;
                    }
                }
                col += 1;
            }
        });
}

// Goldens for the 1-pass and 3-pass ports, baked from the port, which is
// byte-exact to the darktable oracle. Locks the
// measured channel (the non-WB kernel copies the known sample through) and a
// captured interior block.
#[cfg(test)]
#[path = "demosaic_xtrans_dt_golden_dt.rs"]
mod golden_dt;
