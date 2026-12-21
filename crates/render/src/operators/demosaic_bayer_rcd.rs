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
// Bayer RCD (Ratio Corrected Demosaicing) — faithful port of darktable's
// cache-tiled implementation (`rcd_demosaic`, src/iop/demosaicing/rcd.c) plus
// its PPG border pass (`demosaic_ppg`, src/iop/demosaicing/ppg.c), Copyright
// (C) 2010-2026 darktable developers, GPL-3.0-or-later. The algorithm is Luis
// Sanz Rodríguez's RCD (release 2.3); the darktable tiling is Ingo Weyrich's.
// GPL-3 use from an AGPL-3.0 work is licence-compatible (AGPL-3.0 §13) — same
// basis as the LibRaw ports (demosaic_bayer.rs) and the darktable X-Trans port
// (demosaic_xtrans_dt.rs). This is original AGPL-3.0 code: the darktable
// idea/kernel is transcribed step-by-step (float, 112² L2-resident tiles,
// per-tile scratch), not copied. Line refs below are to rcd.c / ppg.c.
//
// Gated against darktable's RCD at float tolerance. The `BayerRcd` method:
// Bayer default for Reference/FastPreview and the detail leg of `BayerDual`
// (HighQuality).
//
// The CFA is white-balance-bracketed inside RCD (`pre_mul = wb / max(wb)` on
// entry, divided back out on write): neutral edges stay balanced across R/G/B
// in the directional and colour-difference passes while keeping samples in the
// `[0, 1]` `EPS` regime, and the output stays camera-native linear RGB.
//
// Tile-rows run in parallel with per-thread scratch, as darktable's `DT_OMP`:
// each writes a disjoint band of output rows (the valid interiors abut on the
// TILEVALID step), so the result is bit-identical to a sequential run.

use rawler::CFA;
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

const TS: i32 = 112; // DT_RCD_TILESIZE
const TSS: i32 = TS * TS;
pub(crate) const BORDER: i32 = 10; // RCD_BORDER — must be 10 to be stable (rcd.c:41,68)
pub(crate) const MARGIN: i32 = 9; // RCD_MARGIN — smaller outer border for outermost tiles (rcd.c:69)
// 92 (rcd.c:70). Must stay EVEN: tiles start at multiples of it, and the tile-local `fc` lookup
// agrees with the global CFA parity only on even offsets.
const TILEVALID: i32 = TS - 2 * BORDER;
const W1: i32 = TS;
const W2: i32 = 2 * TS;
const W3: i32 = 3 * TS;
const W4: i32 = 4 * TS;
const EPS: f32 = 1e-5; // rcd.c:76
const EPSSQ: f32 = 1e-10; // rcd.c:77

/// darktable `FC(row,col,filters)` for a Bayer CFA == `cfa.color_at` with the
/// 4th-green index folded onto 1 (both greens are colour 1). The tile interior
/// calls this with tile-local coordinates: valid because tiles start on even
/// offsets (`TILEVALID` is even), so local and global parity agree.
#[inline]
pub(crate) fn fc(cfa: &CFA, row: i32, col: i32) -> i32 {
    let v = cfa.color_at(row.rem_euclid(2) as usize, col.rem_euclid(2) as usize) as i32;
    if v == 3 { 1 } else { v }
}

/// darktable `interpolatef(a,b,c) = a*b + (1-a)*c` (common/math.h:141).
#[inline]
fn interpolatef(a: f32, b: f32, c: f32) -> f32 {
    a * (b - c) + c
}

#[inline]
fn sqrf(a: f32) -> f32 {
    a * a
}

/// Squared vertical color-difference high-pass filter at `indx` (rcd.c:189).
#[inline]
fn hpf_v(cf: &[f32], indx: i32) -> f32 {
    sqrf(
        (cf[(indx - W3) as usize] - cf[(indx - W1) as usize] - cf[(indx + W1) as usize]
            + cf[(indx + W3) as usize])
            - 3.0 * (cf[(indx - W2) as usize] + cf[(indx + W2) as usize])
            + 6.0 * cf[indx as usize],
    )
}

/// Normalised WB multipliers `(0, 1]` used to bracket Bayer RCD so neutral
/// edges have equal R/G/B scale inside the directional and colour-difference
/// passes while keeping samples in the `[0, 1]` `EPS` regime. Falls back to
/// unity when camera WB metadata is absent or invalid.
pub(crate) fn pre_mul(wb_coeffs: [f32; 4]) -> [f32; 3] {
    let Some(wb) = super::highlights::green_normalised_wb3(wb_coeffs) else {
        return [1.0; 3];
    };
    let max_wb = wb[0].max(wb[1]).max(wb[2]);
    let scaled = [wb[0] / max_wb, wb[1] / max_wb, wb[2] / max_wb];
    if scaled.iter().any(|&v| !v.is_finite() || v <= 0.0) {
        return [1.0; 3];
    }
    scaled
}

/// Faithful darktable RCD Bayer demosaic, WB-bracketed internally and returned
/// as camera-RGB linear before colour matrix and WB, like every demosaic kernel.
pub fn demosaic(frame: &RawLinearFrame, cfa: &CFA) -> Vec<[f32; 3]> {
    demosaic_cancellable(frame, cfa, &|| false).expect("never-abort")
}

pub(crate) fn demosaic_cancellable(
    frame: &RawLinearFrame,
    cfa: &CFA,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    let width = frame.width;
    let height = frame.height;

    let inp = super::demosaic::input::active_cfa(frame);
    let wb = pre_mul(frame.wb_coeffs());

    rcd_demosaic(inp.as_ref(), width, height, cfa, wb, should_abort)
}

// Per-tile scratch, one set per rayon thread (for_each_init), reused across the
// tiles that thread processes, as darktable's per-thread buffers. `vh`
// and `rgb` are zeroed (calloc semantics); the half-resolution buffers are
// scratch (fully written before read in the valid interior).
struct Scratch {
    cfa: Vec<f32>,
    vh_dir: Vec<f32>,
    pq_dir: Vec<f32>,
    p_cdiff: Vec<f32>,
    q_cdiff: Vec<f32>,
    rgb: Vec<f32>,
}

impl Scratch {
    fn new() -> Self {
        let tss = TSS as usize;
        Self {
            cfa: vec![0.0f32; tss],
            vh_dir: vec![0.0f32; tss],
            pq_dir: vec![0.0f32; tss / 2],
            p_cdiff: vec![0.0f32; tss / 2],
            q_cdiff: vec![0.0f32; tss / 2],
            rgb: vec![0.0f32; 3 * tss],
        }
    }

    fn clear(&mut self) {
        self.vh_dir.fill(0.0);
        self.pq_dir.fill(0.0);
        self.p_cdiff.fill(0.0);
        self.q_cdiff.fill(0.0);
        self.rgb.fill(0.0);
    }
}

/// Faithful transcription of `rcd_demosaic` (rcd.c:119-392): the PPG border ring
/// then the RCD interior, tiled 112² and parallelised over tile-rows. `out4` is
/// the 4-wide (RGB + pad) camera-RGB buffer, exactly as darktable.
fn rcd_demosaic(
    inp: &[f32],
    width: usize,
    height: usize,
    cfa: &CFA,
    wb: [f32; 3],
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    let w = width as i32;
    let h = height as i32;
    let mut out = vec![[0.0f32; 3]; width * height];

    // rcd.c:126 — PPG fills the outer border ring; RCD overwrites the interior.
    demosaic_ppg_border(&mut out, inp, width, height, cfa, BORDER, wb);
    // rcd.c:127-128 — image too small for a tile: PPG-only result.
    if w < 2 * BORDER || h < 2 * BORDER {
        return Some(out);
    }

    // rcd.c:132-133
    let num_vertical = 1 + (h - 2 * BORDER - 1) / TILEVALID;
    let num_horizontal = 1 + (w - 2 * BORDER - 1) / TILEVALID;

    // Per-tile-row vertical write range [first_v, last_v). The RCD valid
    // interiors abut (last_v(tv) == first_v(tv+1)) because TILEVALID steps the
    // grid seamlessly; the leading [0,MARGIN) and trailing [h-MARGIN,h) rows
    // stay as PPG wrote them. Carve `out4` into these disjoint row-bands so each
    // tile-row can write its band in parallel (bit-identical to sequential).
    let first_v = |tv: i32| tv * TILEVALID + if tv == 0 { MARGIN } else { BORDER };
    let last_v = |tv: i32| {
        let row_end = (tv * TILEVALID + TS).min(h);
        row_end
            - if tv == num_vertical - 1 {
                MARGIN
            } else {
                BORDER
            }
    };

    let mut bands: Vec<&mut [[f32; 3]]> = Vec::with_capacity(num_vertical as usize);
    let lead = first_v(0) as usize;
    let (_leading, mut rest) = out.split_at_mut(lead * width);
    let mut prev = lead;
    for tv in 0..num_vertical {
        let end = last_v(tv) as usize;
        debug_assert!(end >= prev, "RCD row-bands must be increasing");
        let (band, tail) = rest.split_at_mut((end - prev) * width);
        bands.push(band);
        rest = tail;
        prev = end;
    }

    // Cooperative abort at tile-row boundaries (as `demosaic_xtrans_dt`): bands
    // are disjoint, so a band not started changes no pixel another band writes.
    bands
        .into_par_iter()
        .zip(0..num_vertical)
        .try_for_each_init(Scratch::new, |scratch, (band, tv)| {
            if should_abort() {
                return None;
            }
            scratch.clear();
            let band_row0 = first_v(tv);
            for th in 0..num_horizontal {
                rcd_tile(
                    scratch,
                    inp,
                    w,
                    h,
                    cfa,
                    tv,
                    th,
                    num_vertical,
                    num_horizontal,
                    wb,
                    band,
                    band_row0,
                );
            }
            Some(())
        })?;

    Some(out)
}

// One RCD tile (rcd.c:154-382). Reads the CFA from `inp`, computes the interior
// into per-thread scratch, writes the valid interior into `band` (band-local
// rows offset by `band_row0`). One function, as the C: the index arithmetic
// mirrors its pointer walks step by step.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn rcd_tile(
    scratch: &mut Scratch,
    inp: &[f32],
    w: i32,
    h: i32,
    cfa: &CFA,
    tile_vertical: i32,
    tile_horizontal: i32,
    num_vertical: i32,
    num_horizontal: i32,
    wb: [f32; 3],
    band: &mut [[f32; 3]],
    band_row0: i32,
) {
    let Scratch {
        cfa: cfa_buf,
        vh_dir,
        pq_dir,
        p_cdiff,
        q_cdiff,
        rgb,
    } = scratch;
    let cf: &mut [f32] = cfa_buf.as_mut_slice();
    let vh: &mut [f32] = vh_dir.as_mut_slice();
    // darktable aliases lpf=PQ_Dir; Step 4 intentionally consumes its LP fringe.
    let lpq: &mut [f32] = pq_dir.as_mut_slice();
    let pcd: &mut [f32] = p_cdiff.as_mut_slice();
    let qcd: &mut [f32] = q_cdiff.as_mut_slice();
    let rgb: &mut [f32] = rgb.as_mut_slice();

    let row_start = tile_vertical * TILEVALID;
    let row_end = (row_start + TS).min(h);
    let col_start = tile_horizontal * TILEVALID;
    let col_end = (col_start + TS).min(w);
    let tile_rows = (row_end - row_start).min(TS);
    let tile_cols = (col_end - col_start).min(TS);

    if row_start + TS > h || col_start + TS > w {
        vh.fill(0.0);
        rgb.fill(0.0);
    }

    // Step 0 (rcd.c:172-180): fill WB-balanced cfa + rough rgb init.
    for row in row_start..row_end {
        let c0 = fc(cfa, row, col_start);
        let c1 = fc(cfa, row, col_start + 1);
        for col in col_start..col_end {
            let indx = (row - row_start) * TS + (col - col_start);
            let f = fc(cfa, row, col) as usize;
            let v = inp[(row * w + col) as usize].max(0.0) * wb[f];
            cf[indx as usize] = v;
            rgb[(c0 * TSS + indx) as usize] = v;
            rgb[(c1 * TSS + indx) as usize] = v;
        }
    }

    // STEP 1 (rcd.c:182-219): vertical/horizontal interpolation directions.
    let mut vbuf = [[0.0f32; (TS - 8) as usize]; 3];
    // Step 1.1 (rcd.c:185-191)
    for row in 3..(tile_rows - 3).min(5) {
        for col in 4..(tile_cols - 4) {
            let indx = row * TS + col;
            vbuf[(row - 3) as usize][(col - 4) as usize] = hpf_v(cf, indx);
        }
    }
    // Step 1.2 (rcd.c:194-219): rolling V0/V1/V2 line pointers.
    let mut bufh = [0.0f32; TS as usize];
    let mut vidx = [0usize, 1, 2];
    for row in 4..(tile_rows - 4) {
        for col in 3..(tile_cols - 3) {
            let indx = row * TS + col;
            bufh[(col - 3) as usize] = sqrf(
                (cf[(indx - 3) as usize] - cf[(indx - 1) as usize] - cf[(indx + 1) as usize]
                    + cf[(indx + 3) as usize])
                    - 3.0 * (cf[(indx - 2) as usize] + cf[(indx + 2) as usize])
                    + 6.0 * cf[indx as usize],
            );
        }
        for col in 4..(tile_cols - 4) {
            let indx = (row + 1) * TS + col;
            vbuf[vidx[2]][(col - 4) as usize] = hpf_v(cf, indx);
        }
        for col in 4..(tile_cols - 4) {
            let indx = row * TS + col;
            let v_stat = EPSSQ.max(
                vbuf[vidx[0]][(col - 4) as usize]
                    + vbuf[vidx[1]][(col - 4) as usize]
                    + vbuf[vidx[2]][(col - 4) as usize],
            );
            let h_stat = EPSSQ.max(
                bufh[(col - 4) as usize] + bufh[(col - 3) as usize] + bufh[(col - 2) as usize],
            );
            vh[indx as usize] = v_stat / (v_stat + h_stat);
        }
        vidx.rotate_left(1);
    }

    // STEP 2 (rcd.c:222-231): low pass filter over the raw CFA samples.
    for row in 2..(tile_rows - 2) {
        let start = 2 + (fc(cfa, row, 0) & 1);
        let mut col = start;
        while col < tile_cols - 2 {
            let indx = row * TS + col;
            let lp = indx / 2;
            lpq[lp as usize] = cf[indx as usize]
                + 0.5
                    * (cf[(indx - W1) as usize]
                        + cf[(indx + W1) as usize]
                        + cf[(indx - 1) as usize]
                        + cf[(indx + 1) as usize])
                + 0.25
                    * (cf[(indx - W1 - 1) as usize]
                        + cf[(indx - W1 + 1) as usize]
                        + cf[(indx + W1 - 1) as usize]
                        + cf[(indx + W1 + 1) as usize]);
            col += 2;
        }
    }

    // STEP 3 (rcd.c:234-265): green channel at red/blue CFA positions.
    for row in 4..(tile_rows - 4) {
        let start = 4 + (fc(cfa, row, 0) & 1);
        let mut col = start;
        while col < tile_cols - 4 {
            let indx = row * TS + col;
            let lpindx = indx / 2;
            let cfai = cf[indx as usize];

            let n_grad = EPS
                + (cf[(indx - W1) as usize] - cf[(indx + W1) as usize]).abs()
                + (cfai - cf[(indx - W2) as usize]).abs()
                + (cf[(indx - W1) as usize] - cf[(indx - W3) as usize]).abs()
                + (cf[(indx - W2) as usize] - cf[(indx - W4) as usize]).abs();
            let s_grad = EPS
                + (cf[(indx + W1) as usize] - cf[(indx - W1) as usize]).abs()
                + (cfai - cf[(indx + W2) as usize]).abs()
                + (cf[(indx + W1) as usize] - cf[(indx + W3) as usize]).abs()
                + (cf[(indx + W2) as usize] - cf[(indx + W4) as usize]).abs();
            let w_grad = EPS
                + (cf[(indx - 1) as usize] - cf[(indx + 1) as usize]).abs()
                + (cfai - cf[(indx - 2) as usize]).abs()
                + (cf[(indx - 1) as usize] - cf[(indx - 3) as usize]).abs()
                + (cf[(indx - 2) as usize] - cf[(indx - 4) as usize]).abs();
            let e_grad = EPS
                + (cf[(indx + 1) as usize] - cf[(indx - 1) as usize]).abs()
                + (cfai - cf[(indx + 2) as usize]).abs()
                + (cf[(indx + 1) as usize] - cf[(indx + 3) as usize]).abs()
                + (cf[(indx + 2) as usize] - cf[(indx + 4) as usize]).abs();

            let lpfi = lpq[lpindx as usize];
            let n_est = cf[(indx - W1) as usize] * (lpfi + lpfi)
                / (EPS + lpfi + lpq[(lpindx - W1) as usize]);
            let s_est = cf[(indx + W1) as usize] * (lpfi + lpfi)
                / (EPS + lpfi + lpq[(lpindx + W1) as usize]);
            let w_est =
                cf[(indx - 1) as usize] * (lpfi + lpfi) / (EPS + lpfi + lpq[(lpindx - 1) as usize]);
            let e_est =
                cf[(indx + 1) as usize] * (lpfi + lpfi) / (EPS + lpfi + lpq[(lpindx + 1) as usize]);

            let v_est = (s_grad * n_est + n_grad * s_est) / (n_grad + s_grad);
            let h_est = (w_grad * e_est + e_grad * w_est) / (e_grad + w_grad);

            let vh_c = vh[indx as usize];
            let vh_n = 0.25
                * (vh[(indx - W1 - 1) as usize]
                    + vh[(indx - W1 + 1) as usize]
                    + vh[(indx + W1 - 1) as usize]
                    + vh[(indx + W1 + 1) as usize]);
            let vh_disc = if (0.5 - vh_c).abs() < (0.5 - vh_n).abs() {
                vh_n
            } else {
                vh_c
            };
            rgb[(TSS + indx) as usize] = interpolatef(vh_disc, h_est, v_est);
            col += 2;
        }
    }

    // STEP 4.0 (rcd.c:270-277): squared P/Q diagonal color-difference HPF.
    for row in 3..(tile_rows - 3) {
        let mut col = 3;
        while col < tile_cols - 3 {
            let indx = row * TS + col;
            let indx2 = indx / 2;
            pcd[indx2 as usize] = sqrf(
                (cf[(indx - W3 - 3) as usize]
                    - cf[(indx - W1 - 1) as usize]
                    - cf[(indx + W1 + 1) as usize]
                    + cf[(indx + W3 + 3) as usize])
                    - 3.0 * (cf[(indx - W2 - 2) as usize] + cf[(indx + W2 + 2) as usize])
                    + 6.0 * cf[indx as usize],
            );
            qcd[indx2 as usize] = sqrf(
                (cf[(indx - W3 + 3) as usize]
                    - cf[(indx - W1 + 1) as usize]
                    - cf[(indx + W1 - 1) as usize]
                    + cf[(indx + W3 - 3) as usize])
                    - 3.0 * (cf[(indx - W2 + 2) as usize] + cf[(indx + W2 - 2) as usize])
                    + 6.0 * cf[indx as usize],
            );
            col += 2;
        }
    }
    // STEP 4.1 (rcd.c:279-287): P/Q diagonal directional discrimination.
    for row in 4..(tile_rows - 4) {
        let start = 4 + (fc(cfa, row, 0) & 1);
        let mut col = start;
        while col < tile_cols - 4 {
            let indx = row * TS + col;
            let indx2 = indx / 2;
            let indx3 = (indx - W1 - 1) / 2;
            let indx4 = (indx + W1 - 1) / 2;
            let p_stat =
                EPSSQ.max(pcd[indx3 as usize] + pcd[indx2 as usize] + pcd[(indx4 + 1) as usize]);
            let q_stat =
                EPSSQ.max(qcd[(indx3 + 1) as usize] + qcd[indx2 as usize] + qcd[indx4 as usize]);
            lpq[indx2 as usize] = p_stat / (p_stat + q_stat);
            col += 2;
        }
    }

    // STEP 4.2 (rcd.c:290-319): red/blue at blue/red CFA positions.
    for row in 4..(tile_rows - 4) {
        let start = 4 + (fc(cfa, row, 0) & 1);
        let c = 2 - fc(cfa, row, start);
        let mut col = start;
        while col < tile_cols - 4 {
            let indx = row * TS + col;
            let pqindx = indx / 2;
            let pqindx2 = (indx - W1 - 1) / 2;
            let pqindx3 = (indx + W1 - 1) / 2;

            let pq_c = lpq[pqindx as usize];
            let pq_n = 0.25
                * (lpq[pqindx2 as usize]
                    + lpq[(pqindx2 + 1) as usize]
                    + lpq[pqindx3 as usize]
                    + lpq[(pqindx3 + 1) as usize]);
            let pq_disc = if (0.5 - pq_c).abs() < (0.5 - pq_n).abs() {
                pq_n
            } else {
                pq_c
            };

            let cc = c * TSS;
            let g = TSS;
            let nw_grad = EPS
                + (rgb[(cc + indx - W1 - 1) as usize] - rgb[(cc + indx + W1 + 1) as usize]).abs()
                + (rgb[(cc + indx - W1 - 1) as usize] - rgb[(cc + indx - W3 - 3) as usize]).abs()
                + (rgb[(g + indx) as usize] - rgb[(g + indx - W2 - 2) as usize]).abs();
            let ne_grad = EPS
                + (rgb[(cc + indx - W1 + 1) as usize] - rgb[(cc + indx + W1 - 1) as usize]).abs()
                + (rgb[(cc + indx - W1 + 1) as usize] - rgb[(cc + indx - W3 + 3) as usize]).abs()
                + (rgb[(g + indx) as usize] - rgb[(g + indx - W2 + 2) as usize]).abs();
            let sw_grad = EPS
                + (rgb[(cc + indx - W1 + 1) as usize] - rgb[(cc + indx + W1 - 1) as usize]).abs()
                + (rgb[(cc + indx + W1 - 1) as usize] - rgb[(cc + indx + W3 - 3) as usize]).abs()
                + (rgb[(g + indx) as usize] - rgb[(g + indx + W2 - 2) as usize]).abs();
            let se_grad = EPS
                + (rgb[(cc + indx - W1 - 1) as usize] - rgb[(cc + indx + W1 + 1) as usize]).abs()
                + (rgb[(cc + indx + W1 + 1) as usize] - rgb[(cc + indx + W3 + 3) as usize]).abs()
                + (rgb[(g + indx) as usize] - rgb[(g + indx + W2 + 2) as usize]).abs();

            let nw_est = rgb[(cc + indx - W1 - 1) as usize] - rgb[(g + indx - W1 - 1) as usize];
            let ne_est = rgb[(cc + indx - W1 + 1) as usize] - rgb[(g + indx - W1 + 1) as usize];
            let sw_est = rgb[(cc + indx + W1 - 1) as usize] - rgb[(g + indx + W1 - 1) as usize];
            let se_est = rgb[(cc + indx + W1 + 1) as usize] - rgb[(g + indx + W1 + 1) as usize];

            let p_est = (nw_grad * se_est + se_grad * nw_est) / (nw_grad + se_grad);
            let q_est = (ne_grad * sw_est + sw_grad * ne_est) / (ne_grad + sw_grad);

            rgb[(cc + indx) as usize] =
                rgb[(g + indx) as usize] + interpolatef(pq_disc, q_est, p_est);
            col += 2;
        }
    }

    // STEP 4.3 (rcd.c:322-366): red/blue at green CFA positions.
    for row in 4..(tile_rows - 4) {
        let start = 4 + (fc(cfa, row, 1) & 1);
        let mut col = start;
        while col < tile_cols - 4 {
            let indx = row * TS + col;
            let vh_c = vh[indx as usize];
            let vh_n = 0.25
                * (vh[(indx - W1 - 1) as usize]
                    + vh[(indx - W1 + 1) as usize]
                    + vh[(indx + W1 - 1) as usize]
                    + vh[(indx + W1 + 1) as usize]);
            let vh_disc = if (0.5 - vh_c).abs() < (0.5 - vh_n).abs() {
                vh_n
            } else {
                vh_c
            };
            let g = TSS;
            let rgb1 = rgb[(g + indx) as usize];
            let n1 = EPS + (rgb1 - rgb[(g + indx - W2) as usize]).abs();
            let s1 = EPS + (rgb1 - rgb[(g + indx + W2) as usize]).abs();
            let w1v = EPS + (rgb1 - rgb[(g + indx - 2) as usize]).abs();
            let e1 = EPS + (rgb1 - rgb[(g + indx + 2) as usize]).abs();

            let rgb1mw1 = rgb[(g + indx - W1) as usize];
            let rgb1pw1 = rgb[(g + indx + W1) as usize];
            let rgb1m1 = rgb[(g + indx - 1) as usize];
            let rgb1p1 = rgb[(g + indx + 1) as usize];

            let mut c = 0i32;
            while c <= 2 {
                let cc = c * TSS;
                let sn_abs =
                    (rgb[(cc + indx - W1) as usize] - rgb[(cc + indx + W1) as usize]).abs();
                let ew_abs = (rgb[(cc + indx - 1) as usize] - rgb[(cc + indx + 1) as usize]).abs();

                let n_grad = n1
                    + sn_abs
                    + (rgb[(cc + indx - W1) as usize] - rgb[(cc + indx - W3) as usize]).abs();
                let s_grad = s1
                    + sn_abs
                    + (rgb[(cc + indx + W1) as usize] - rgb[(cc + indx + W3) as usize]).abs();
                let w_grad = w1v
                    + ew_abs
                    + (rgb[(cc + indx - 1) as usize] - rgb[(cc + indx - 3) as usize]).abs();
                let e_grad = e1
                    + ew_abs
                    + (rgb[(cc + indx + 1) as usize] - rgb[(cc + indx + 3) as usize]).abs();

                let n_est = rgb[(cc + indx - W1) as usize] - rgb1mw1;
                let s_est = rgb[(cc + indx + W1) as usize] - rgb1pw1;
                let w_est = rgb[(cc + indx - 1) as usize] - rgb1m1;
                let e_est = rgb[(cc + indx + 1) as usize] - rgb1p1;

                let v_est = (n_grad * s_est + s_grad * n_est) / (n_grad + s_grad);
                let h_est = (e_grad * w_est + w_grad * e_est) / (e_grad + w_grad);

                rgb[(cc + indx) as usize] = rgb1 + interpolatef(vh_disc, h_est, v_est);
                c += 2;
            }
            col += 2;
        }
    }

    // Write output (rcd.c:368-382): the valid interior only. Outermost tiles use
    // the smaller MARGIN; inner edges use BORDER. `scaler == 1` → out = max(0,rgb).
    let first_vertical = row_start + if tile_vertical == 0 { MARGIN } else { BORDER };
    let last_vertical = row_end
        - if tile_vertical == num_vertical - 1 {
            MARGIN
        } else {
            BORDER
        };
    let first_horizontal = col_start + if tile_horizontal == 0 { MARGIN } else { BORDER };
    let last_horizontal = col_end
        - if tile_horizontal == num_horizontal - 1 {
            MARGIN
        } else {
            BORDER
        };
    for row in first_vertical..last_vertical {
        for col in first_horizontal..last_horizontal {
            let idx = (row - row_start) * TS + (col - col_start);
            let o = ((row - band_row0) * w + col) as usize;
            band[o] = [
                rgb[idx as usize].max(0.0) / wb[0],
                rgb[(TSS + idx) as usize].max(0.0) / wb[1],
                rgb[(2 * TSS + idx) as usize].max(0.0) / wb[2],
            ];
        }
    }
}

// Faithful port of `demosaic_ppg` (ppg.c:20-225) for the RCD border ring, with
// `thrs == 0` (no median). Fills only the outer `margin`(+3) frame — the loops
// jump over the deep interior (`i = width - border`) that RCD overwrites. Fed
// the raw CFA plane; writes camera-RGB (max(0, .)).
#[allow(clippy::needless_range_loop)]
fn demosaic_ppg_border(
    out: &mut [[f32; 3]],
    inp: &[f32],
    width: usize,
    height: usize,
    cfa: &CFA,
    margin: i32,
    wb: [f32; 3],
) {
    let w = width as i32;
    let h = height as i32;
    let sample =
        |y: i32, x: i32| -> f32 { inp[(y * w + x) as usize].max(0.0) * wb[fc(cfa, y, x) as usize] };

    // ppg.c:29-55 — border interpolate for outermost 3 pixels.
    for j in 0..h {
        let mut i = 0i32;
        while i < w {
            if i == 3 && j >= 3 && j < h - 3 {
                i = w - 3;
            }
            if i == w {
                break;
            }
            let mut sum = [0.0f32; 8];
            for y in (j - 1)..(j + 2) {
                for x in (i - 1)..(i + 2) {
                    if y >= 0 && x >= 0 && y < h && x < w {
                        let f = fc(cfa, y, x) as usize;
                        sum[f] += sample(y, x);
                        sum[f + 4] += 1.0;
                    }
                }
            }
            let f = fc(cfa, j, i);
            let o = (j * w + i) as usize;
            let centre = sample(j, i);
            for c in 0..3usize {
                if c as i32 != f && sum[c + 4] > 0.0 {
                    out[o][c] = sum[c] / sum[c + 4];
                } else {
                    out[o][c] = centre;
                }
            }
            i += 1;
        }
    }

    let border = margin + 3;
    // ppg.c:69-136 — green interpolation, interior skipped past `border`.
    for j in 3..(h - 3) {
        let mut i = 3i32;
        while i < w - 3 {
            if i == border && j >= border && j < h - border {
                i = w - border;
            }
            if i == w {
                break;
            }
            let c = fc(cfa, j, i);
            let o = (j * w + i) as usize;
            let pc = sample(j, i);
            let mut color = [0.0f32; 4];
            if c == 0 || c == 2 {
                color[c as usize] = pc;
                let pym = sample(j - 1, i);
                let pym2 = sample(j - 2, i);
                let pym3 = sample(j - 3, i);
                let py_m = sample(j + 1, i);
                let py_m2 = sample(j + 2, i);
                let py_m3 = sample(j + 3, i);
                let pxm = sample(j, i - 1);
                let pxm2 = sample(j, i - 2);
                let pxm3 = sample(j, i - 3);
                let px_m = sample(j, i + 1);
                let px_m2 = sample(j, i + 2);
                let px_m3 = sample(j, i + 3);

                let guessx = (pxm + pc + px_m) * 2.0 - px_m2 - pxm2;
                let diffx = (((pxm2 - pc).abs() + (px_m2 - pc).abs() + (pxm - px_m).abs()) * 3.0)
                    + ((px_m3 - px_m).abs() + (pxm3 - pxm).abs()) * 2.0;
                let guessy = (pym + pc + py_m) * 2.0 - py_m2 - pym2;
                let diffy = (((pym2 - pc).abs() + (py_m2 - pc).abs() + (pym - py_m).abs()) * 3.0)
                    + ((py_m3 - py_m).abs() + (pym3 - pym).abs()) * 2.0;
                if diffx > diffy {
                    let m = pym.min(py_m);
                    let mx = pym.max(py_m);
                    color[1] = (guessy * 0.25).min(mx).max(m);
                } else {
                    let m = pxm.min(px_m);
                    let mx = pxm.max(px_m);
                    color[1] = (guessx * 0.25).min(mx).max(m);
                }
            } else {
                color[1] = pc;
            }
            out[o].copy_from_slice(&color[..3]);
            i += 1;
        }
    }

    // ppg.c:138-222 — red/blue interpolation over the `margin` frame.
    for j in 0..h {
        let mut i = 0i32;
        while i < w {
            if i == margin && j >= margin && j < h - margin {
                i = w - margin;
            }
            if i == w {
                break;
            }
            let o = (j * w + i) as usize;
            let mut color = out[o];
            if j > 0 && i > 0 && i < w - 1 && j < h - 1 {
                let c = fc(cfa, j, i);
                let roww = width;
                if c & 1 != 0 {
                    let nt = o - roww;
                    let nb = o + roww;
                    let nl = o - 1;
                    let nr = o + 1;
                    if fc(cfa, j, i + 1) == 0 {
                        color[2] =
                            (out[nt][2] + out[nb][2] + 2.0 * color[1] - out[nt][1] - out[nb][1])
                                * 0.5;
                        color[0] =
                            (out[nl][0] + out[nr][0] + 2.0 * color[1] - out[nl][1] - out[nr][1])
                                * 0.5;
                    } else {
                        color[0] =
                            (out[nt][0] + out[nb][0] + 2.0 * color[1] - out[nt][1] - out[nb][1])
                                * 0.5;
                        color[2] =
                            (out[nl][2] + out[nr][2] + 2.0 * color[1] - out[nl][1] - out[nr][1])
                                * 0.5;
                    }
                } else {
                    let ntl = o - 1 - roww;
                    let ntr = o + 1 - roww;
                    let nbl = o - 1 + roww;
                    let nbr = o + 1 + roww;
                    if c == 0 {
                        let diff1 = (out[ntl][2] - out[nbr][2]).abs()
                            + (out[ntl][1] - color[1]).abs()
                            + (out[nbr][1] - color[1]).abs();
                        let guess1 =
                            out[ntl][2] + out[nbr][2] + 2.0 * color[1] - out[ntl][1] - out[nbr][1];
                        let diff2 = (out[ntr][2] - out[nbl][2]).abs()
                            + (out[ntr][1] - color[1]).abs()
                            + (out[nbl][1] - color[1]).abs();
                        let guess2 =
                            out[ntr][2] + out[nbl][2] + 2.0 * color[1] - out[ntr][1] - out[nbl][1];
                        if diff1 > diff2 {
                            color[2] = guess2 * 0.5;
                        } else if diff1 < diff2 {
                            color[2] = guess1 * 0.5;
                        } else {
                            color[2] = (guess1 + guess2) * 0.25;
                        }
                    } else {
                        let diff1 = (out[ntl][0] - out[nbr][0]).abs()
                            + (out[ntl][1] - color[1]).abs()
                            + (out[nbr][1] - color[1]).abs();
                        let guess1 =
                            out[ntl][0] + out[nbr][0] + 2.0 * color[1] - out[ntl][1] - out[nbr][1];
                        let diff2 = (out[ntr][0] - out[nbl][0]).abs()
                            + (out[ntr][1] - color[1]).abs()
                            + (out[nbl][1] - color[1]).abs();
                        let guess2 =
                            out[ntr][0] + out[nbl][0] + 2.0 * color[1] - out[ntr][1] - out[nbl][1];
                        if diff1 > diff2 {
                            color[0] = guess2 * 0.5;
                        } else if diff1 < diff2 {
                            color[0] = guess1 * 0.5;
                        } else {
                            color[0] = (guess1 + guess2) * 0.25;
                        }
                    }
                }
            }
            out[o] = color;
            i += 1;
        }
    }

    // Divide the WB bracket back out across the border ring after pass 3 has
    // finished reading neighbouring channels.
    for j in 0..h {
        let mut i = 0i32;
        while i < w {
            if i == margin && j >= margin && j < h - margin {
                i = w - margin;
            }
            if i == w {
                break;
            }
            let o = (j * w + i) as usize;
            out[o] = [out[o][0] / wb[0], out[o][1] / wb[1], out[o][2] / wb[2]];
            i += 1;
        }
    }
}

// Golden for the darktable RCD Bayer port, baked from the port and byte-exact
// against darktable's RCD. Locks the measured
// CFA channel (non-WB, scaler == 1 copies the sample through step 0 to the
// output, as darktable) and a captured interior RGB block. The 256² synthetic
// exercises the multi-tile parallel path.
#[cfg(test)]
#[path = "demosaic_bayer_rcd_golden_rcd.rs"]
mod golden_rcd;
