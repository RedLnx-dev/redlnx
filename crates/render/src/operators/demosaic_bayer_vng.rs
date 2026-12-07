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
// Bayer VNG4 (Variable Number of Gradients, 4-colour) — faithful port of
// darktable's `vng_interpolate` + `_vng_lininterpolate` (src/iop/demosaicing/
// vng.c), Copyright (C) 2010-2026 darktable developers, GPL-3.0-or-later
// (adapted from dcraw 9.20). GPL-3 use from an AGPL-3.0 work is licence-
// compatible (AGPL-3.0 §13) — same basis as the RCD / X-Trans ports. This is
// original AGPL-3.0 code: the darktable/dcraw idea is transcribed, not copied.
// Line refs below are to vng.c.
//
// VNG reconstructs the two Bayer greens separately (colours 1 and 3) then
// averages them (`mix_greens`), so it uses `cfa.color_at` unfolded (0=R 1=G1
// 2=B 3=G2) where darktable uses `fcol(..,filters4,..)`. Full-frame (dcraw
// ring buffer), not tiled.
//
// `demosaic()` runs the full VNG (the `BayerVng` audit method);
// `vng_interpolate(.., true)` runs only the linear pass, the smooth component
// of the dual demosaic. Non-WB, values consumed as-is (as the RCD port).
//
// Gated against the darktable VNG oracle at float
// tolerance; a re-baked golden locks the port.

use rawler::CFA;
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

// vng.c:151-167 — dcraw gradient term table (64 × 6 signed chars).
#[rustfmt::skip]
const TERMS: [i8; 64 * 6] = [
    -2,-2,0,-1,1,0x01, -2,-2,0,0,2,0x01, -2,-1,-1,0,1,0x01, -2,-1,0,-1,1,0x02,
    -2,-1,0,0,1,0x03, -2,-1,0,1,2,0x01, -2,0,0,-1,1,0x06, -2,0,0,0,2,0x02,
    -2,0,0,1,1,0x03, -2,1,-1,0,1,0x04, -2,1,0,-1,2,0x04, -2,1,0,0,1,0x06,
    -2,1,0,1,1,0x02, -2,2,0,0,2,0x04, -2,2,0,1,1,0x04, -1,-2,-1,0,1,0x80u8 as i8,
    -1,-2,0,-1,1,0x01, -1,-2,1,-1,1,0x01, -1,-2,1,0,2,0x01, -1,-1,-1,1,1,0x88u8 as i8,
    -1,-1,1,-2,1,0x40, -1,-1,1,-1,1,0x22, -1,-1,1,0,1,0x33, -1,-1,1,1,2,0x11,
    -1,0,-1,2,1,0x08, -1,0,0,-1,1,0x44, -1,0,0,1,1,0x11, -1,0,1,-2,2,0x40,
    -1,0,1,-1,1,0x66, -1,0,1,0,2,0x22, -1,0,1,1,1,0x33, -1,0,1,2,2,0x10,
    -1,1,1,-1,2,0x44, -1,1,1,0,1,0x66, -1,1,1,1,1,0x22, -1,1,1,2,1,0x10,
    -1,2,0,1,1,0x04, -1,2,1,0,2,0x04, -1,2,1,1,1,0x04, 0,-2,0,0,2,0x80u8 as i8,
    0,-1,0,1,2,0x88u8 as i8, 0,-1,1,-2,1,0x40, 0,-1,1,0,1,0x11, 0,-1,2,-2,1,0x40,
    0,-1,2,-1,1,0x20, 0,-1,2,0,1,0x30, 0,-1,2,1,2,0x10, 0,0,0,2,2,0x08,
    0,0,2,-2,2,0x40, 0,0,2,-1,1,0x60, 0,0,2,0,2,0x20, 0,0,2,1,1,0x30,
    0,0,2,2,2,0x10, 0,1,1,0,1,0x44, 0,1,1,2,1,0x10, 0,1,2,-1,2,0x40,
    0,1,2,0,1,0x60, 0,1,2,1,1,0x20, 0,1,2,2,1,0x10, 1,-2,1,0,1,0x80u8 as i8,
    1,-1,1,1,1,0x88u8 as i8, 1,0,1,2,1,0x08, 1,0,2,-1,1,0x40, 1,0,2,1,1,0x10,
];
// vng.c:168-169 — neighbourhood offsets NW..W (clockwise).
#[rustfmt::skip]
const CHOOD: [i8; 16] = [-1,-1, -1,0, -1,1, 0,1, 1,1, 1,0, 1,-1, 0,-1];

const INT_MAX: i32 = i32::MAX;
const PROW: usize = 8; // Bayer
const PCOL: usize = 2;
const LSIZE: i32 = 16; // Bayer lookup period
const COLORS: usize = 4; // Bayer VNG separates G1/G2

/// The dcraw/darktable 32-bit Bayer `filters` mask, reconstructed from the CFA's
/// 2x2 (both greens folded to colour 1). `FC(r,c) = byte>>(2*slot) & 3` with the
/// byte = fc(0,0) | fc(0,1)<<2 | fc(1,0)<<4 | fc(1,1)<<6, repeated ×4 — so this
/// yields exactly darktable's per-pattern value (RGGB→0x94949494 etc).
fn bayer_filters(cfa: &CFA) -> u32 {
    let f = |r: usize, c: usize| -> u32 {
        let v = cfa.color_at(r, c) as u32;
        if v == 3 { 1 } else { v }
    };
    let byte = f(0, 0) | (f(0, 1) << 2) | (f(1, 0) << 4) | (f(1, 1) << 6);
    byte * 0x0101_0101
}

/// darktable's G1/G2 split (vng.c:191-197): turns one green (colour 1) into
/// colour 3 so VNG can reconstruct the two greens independently.
fn filters4(filters: u32) -> u32 {
    if filters & 3 == 1 {
        filters | 0x0303_0303
    } else {
        filters | 0x0c0c_0c0c
    }
}

/// darktable `FC(row,col,filters)` — the dcraw macro, bit-exact for negative
/// row/col (the `& 14` wrap matches C two's-complement). VNG passes `filters4`.
#[inline]
fn fc4(filters: u32, row: i32, col: i32) -> i32 {
    let shift = ((((row << 1) & 14) + (col & 1)) << 1) as u32;
    ((filters >> shift) & 3) as i32
}

/// Full VNG4 Bayer demosaic (the `BayerVng` audit method). Returns camera-RGB
/// linear, before colour matrix and WB.
pub fn demosaic(frame: &RawLinearFrame, cfa: &CFA) -> Vec<[f32; 3]> {
    let width = frame.width;
    let height = frame.height;
    let mut inp = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            inp[y * width + x] = frame.raw_value(x, y).unwrap_or(0.0);
        }
    }
    let out4 = vng_interpolate(&inp, width, height, cfa, false);
    let mut out = vec![[0.0f32; 3]; width * height];
    for i in 0..width * height {
        out[i] = [out4[4 * i], out4[4 * i + 1], out4[4 * i + 2]];
    }
    out
}

/// Faithful `vng_interpolate` (vng.c:171-329). `only_vng_linear` stops after the
/// linear pass (the dual's smooth component). Returns the 4-wide camera-RGB
/// buffer (channel 3 is G2 before `mix_greens`, then zeroed). Public for the
/// dual's linear pass and the parity harness.
pub fn vng_interpolate(
    inp: &[f32],
    width: usize,
    height: usize,
    cfa: &CFA,
    only_vng_linear: bool,
) -> Vec<f32> {
    let w = width as i32;
    let h = height as i32;
    let mut out4 = vec![0.0f32; 4 * width * height];

    // Reconstruct the G1/G2-split Bayer mask once (darktable's filters4).
    let f4 = filters4(bayer_filters(cfa));

    vng_lininterpolate(&mut out4, inp, width, height, f4);

    if !only_vng_linear && w > 4 && h > 4 {
        vng_gradient_pass(&mut out4, width, height, f4);
    }

    // finish (vng.c:318-328): mix G1/G2 into green, clip negatives.
    let mix_greens = true; // Bayer, not 4-bayer
    for px in out4.as_chunks_mut::<4>().0 {
        if mix_greens {
            px[1] = 0.5 * (px[1] + px[3]);
            px[3] = 0.0;
        }
        for v in px.iter_mut() {
            if *v < 0.0 {
                *v = 0.0;
            }
        }
    }
    out4
}

// _vng_lininterpolate (vng.c:21-135) for Bayer (colors == 4), border == huge so
// the whole interior is linearly interpolated. Row-parallel (rows independent).
#[allow(clippy::needless_range_loop)]
fn vng_lininterpolate(out4: &mut [f32], inp: &[f32], width: usize, height: usize, f4: u32) {
    let w = width as i32;
    let h = height as i32;

    // border interpolate (vng.c:32-60): colour-average frame.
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
                        let f = fc4(f4, y, x) as usize;
                        sum[f] += inp[(y * w + x) as usize].max(0.0);
                        count[f] += 1;
                    }
                }
            }
            let f = fc4(f4, row, col) as usize;
            let o = 4 * (row * w + col) as usize;
            for c in 0..COLORS {
                if c != f && count[c] != 0 {
                    out4[o + c] = sum[c] / count[c] as f32;
                } else {
                    out4[o + c] = inp[(row * w + col) as usize].max(0.0);
                }
            }
            col += 1;
        }
    }

    // lookup build (vng.c:74-103): size == 16 for Bayer. Flat [LSIZE*LSIZE][32].
    let size = LSIZE;
    let mut lookup = vec![[0i32; 32]; (size * size) as usize];
    for row in 0..size {
        for col in 0..size {
            let cell = &mut lookup[(row * size + col) as usize];
            let mut ip = 1usize;
            let mut csum = [0i32; 4];
            let f = fc4(f4, row, col) as usize;
            for y in -1..=1i32 {
                for x in -1..=1i32 {
                    let weight = 1i32 << (((y == 0) as i32) + ((x == 0) as i32));
                    let color = fc4(f4, row + y, col + x) as usize;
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
            cell[0] = ((ip - 1) / 3) as i32;
            for c in 0..COLORS {
                if c != f {
                    cell[ip] = c as i32;
                    cell[ip + 1] = csum[c];
                    ip += 2;
                }
            }
            cell[ip] = f as i32;
        }
    }

    // linear interpolation (vng.c:105-132): full interior (border == huge).
    out4.par_chunks_mut(4 * width)
        .enumerate()
        .for_each(|(row, orow)| {
            let row = row as i32;
            if row < 1 || row >= h - 1 {
                return;
            }
            for col in 1..(w - 1) {
                let cell = &lookup[((row % size) * size + (col % size)) as usize];
                let mut sum = [0.0f32; 4];
                let base_in = row * w + col;
                let mut ip = 1usize;
                let count = cell[0];
                for _ in 0..count {
                    let off = cell[ip];
                    let weight = cell[ip + 1];
                    let color = cell[ip + 2] as usize;
                    sum[color] += inp[(base_in + off) as usize].max(0.0) * weight as f32;
                    ip += 3;
                }
                let o = 4 * col as usize;
                for _ in 0..(COLORS - 1) {
                    let c = cell[ip] as usize;
                    let totw = cell[ip + 1];
                    orow[o + c] = sum[c] / totw as f32;
                    ip += 2;
                }
                let fc = cell[ip] as usize;
                orow[o + fc] = inp[base_in as usize];
                for v in &mut orow[o..o + 4] {
                    if *v < 0.0 {
                        *v = 0.0;
                    }
                }
            }
        });
}

// Full VNG gradient pass (vng.c:205-316). Sequential over rows (dcraw ring
// buffer), reads/refines the linear `out4` in place via a 2-row-delayed buffer.
#[allow(clippy::needless_range_loop, clippy::too_many_lines)]
fn vng_gradient_pass(out4: &mut [f32], width: usize, height: usize, f4: u32) {
    let w = width as i32;
    let h = height as i32;

    // Build the code table: code[row][col] = start index into ipbuf (vng.c:215-251).
    let mut ipbuf: Vec<i32> = Vec::with_capacity(PROW * PCOL * 352);
    let mut code = [[0usize; PCOL]; PROW];
    for row in 0..PROW as i32 {
        for col in 0..PCOL as i32 {
            code[row as usize][col as usize] = ipbuf.len();
            let mut t = 0usize;
            for _ in 0..64 {
                let y1 = TERMS[t] as i32;
                let x1 = TERMS[t + 1] as i32;
                let y2 = TERMS[t + 2] as i32;
                let x2 = TERMS[t + 3] as i32;
                let weight = TERMS[t + 4] as i32;
                let grads = TERMS[t + 5] as u8 as i32;
                t += 6;
                let color = fc4(f4, row + y1, col + x1);
                if fc4(f4, row + y2, col + x2) != color {
                    continue;
                }
                let diag = if fc4(f4, row, col + 1) == color && fc4(f4, row + 1, col) == color {
                    2
                } else {
                    1
                };
                if (y1 - y2).abs() == diag && (x1 - x2).abs() == diag {
                    continue;
                }
                ipbuf.push((y1 * w + x1) * 4 + color);
                ipbuf.push((y2 * w + x2) * 4 + color);
                ipbuf.push(weight);
                for g in 0..8 {
                    if grads & (1 << g) != 0 {
                        ipbuf.push(g);
                    }
                }
                ipbuf.push(-1);
            }
            ipbuf.push(INT_MAX);
            for g in 0..8usize {
                let y = CHOOD[2 * g] as i32;
                let x = CHOOD[2 * g + 1] as i32;
                ipbuf.push((y * w + x) * 4);
                let color = fc4(f4, row, col);
                if fc4(f4, row + y, col + x) != color && fc4(f4, row + 2 * y, col + 2 * x) == color
                {
                    ipbuf.push((y * w + x) * 8 + color);
                } else {
                    ipbuf.push(0);
                }
            }
        }
    }

    // Ring buffer: 3 rows of [f32;4]; bptr rotates left each row (vng.c:180-182,311).
    let mut brow = vec![[0.0f32; 4]; 3 * width];
    let mut bptr = [0usize, width, 2 * width];

    let pix = |o: &[f32], base: i32, off: i32| -> f32 {
        let i = base + off;
        if i >= 0 && (i as usize) < o.len() {
            o[i as usize]
        } else {
            0.0
        }
    };

    for row in 2..(h - 2) {
        for col in 2..(w - 2) {
            let base = 4 * (row * w + col);
            let mut gval = [0.0f32; 8];
            let mut ip = code[(row % PROW as i32) as usize][(col % PCOL as i32) as usize];
            // gradients (vng.c:262-271)
            loop {
                let g0 = ipbuf[ip];
                if g0 == INT_MAX {
                    break;
                }
                let diff = (pix(out4, base, g0) - pix(out4, base, ipbuf[ip + 1])).abs()
                    * ipbuf[ip + 2] as f32;
                gval[ipbuf[ip + 3] as usize] += diff;
                ip += 5;
                let mut g = ipbuf[ip - 1];
                if g == -1 {
                    continue;
                }
                gval[g as usize] += diff;
                loop {
                    g = ipbuf[ip];
                    ip += 1;
                    if g == -1 {
                        break;
                    }
                    gval[g as usize] += diff;
                }
            }
            ip += 1; // skip INT_MAX
            // threshold (vng.c:273-284)
            let mut gmin = gval[0];
            let mut gmax = gval[0];
            for g in 1..8 {
                gmin = gmin.min(gval[g]);
                gmax = gmax.max(gval[g]);
            }
            let bo = bptr[2] + col as usize;
            if gmax == 0.0 {
                brow[bo] = [
                    pix(out4, base, 0),
                    pix(out4, base, 1),
                    pix(out4, base, 2),
                    pix(out4, base, 3),
                ];
                continue;
            }
            let thold = gmin + gmax * 0.5;
            // average the neighbours (vng.c:285-305)
            let mut sum = [0.0f32; 4];
            let color = fc4(f4, row, col);
            let mut num = 0;
            for g in 0..8usize {
                if gval[g] <= thold {
                    for c in 0..COLORS {
                        if c as i32 == color && ipbuf[ip + 1] != 0 {
                            sum[c] +=
                                (pix(out4, base, c as i32) + pix(out4, base, ipbuf[ip + 1])) * 0.5;
                        } else {
                            sum[c] += pix(out4, base, ipbuf[ip] + c as i32);
                        }
                    }
                    num += 1;
                }
                ip += 2;
            }
            for c in 0..COLORS {
                let mut tot = pix(out4, base, color);
                if c as i32 != color {
                    tot += (sum[c] - sum[color as usize]) / num as f32;
                }
                brow[bo][c] = tot;
            }
        }
        // write buffer to image (vng.c:307-308)
        if row > 3 {
            for col in 2..(w - 2) {
                let src = brow[bptr[0] + col as usize];
                let o = 4 * ((row - 2) * w + col) as usize;
                out4[o..o + 4].copy_from_slice(&src);
            }
        }
        bptr.rotate_left(1);
    }
    // final two rows (vng.c:314-315)
    for col in 2..(w - 2) {
        let o0 = 4 * ((h - 4) * w + col) as usize;
        out4[o0..o0 + 4].copy_from_slice(&brow[bptr[0] + col as usize]);
        let o1 = 4 * ((h - 3) * w + col) as usize;
        out4[o1..o1 + 4].copy_from_slice(&brow[bptr[1] + col as usize]);
    }
}

// Golden for the darktable VNG4 Bayer port, baked from the port, byte-exact
// against the darktable VNG oracle. Locks: finite &
// in-range, the measured R/B channel
// preserved exactly at R/B pixels (VNG copies the sample through; green is not
// preserved — mix_greens averages G1/G2), + a captured interior RGB block.
#[cfg(test)]
#[path = "demosaic_bayer_vng_golden_vng.rs"]
mod golden_vng;
