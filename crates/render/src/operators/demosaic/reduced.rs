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
// Resolution-aware reduced demosaic: direct CFA->RGB downsample used on the
// interactive preview pipe (not export). Faithful ports of darktable's
// preview-pipe kernels (GPL-3.0, github.com/darktable-org/darktable,
// src/develop/imageop_math.c):
//   - dt_iop_clip_and_zoom_demosaic_half_size_f        -> Bayer, native/2
//   - dt_iop_clip_and_zoom_demosaic_third_size_xtrans_f -> X-Trans, native/3
// Both are box downsamples over the CFA grid (2x2 Bayer / 3x3 X-Trans), not
// full interpolation, so a 40MP preview skips the Markesteijn/AAHD full pass
// and the existing `resize_max_dim` refines the small buffer to the exact
// preview size. The device twin is gpu::spatial::ops::demosaic_reduced; these
// kernels serve when the device declines. Specialised to the fixed reduction
// factor (darktable's samples==1 regime): at scale 0.5 the half-size sub-pixel
// weights (dx,dy) are identically 0, so only the integer block average
// survives.

use rawler::CFA;
use redlnx_core::RawLinearFrame;

pub(crate) fn reduced_dim(n: usize, factor: f64) -> usize {
    ((n as f64) * factor).round().max(1.0) as usize
}

/// darktable half_size_f `rggb` alignment: the (x,y) offset in [0,1]^2 that
/// snaps a 2x2 block to R / G / G / B. `FC(r,c)` == `cfa.color_at(r,c)`.
pub(crate) fn rggb_offset(cfa: &CFA) -> (usize, usize) {
    let mut tx = 0usize;
    let mut ty = 0usize;
    if cfa.color_at(ty, tx + 1) != 1 {
        tx += 1;
    }
    if cfa.color_at(ty, tx) != 0 {
        tx = (tx + 1) & 1;
        ty += 1;
    }
    (tx, ty)
}

/// Bayer half-size (darktable `half_size_f`, scale = 0.5). Averages the 2x2
/// RGGB blocks in the sampling window; green carries two photosites per block
/// so it is divided by `2 * num`. Returns `(camera_rgb, out_w, out_h)`.
pub(crate) fn bayer_half_size(
    frame: &RawLinearFrame,
    cfa: &CFA,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<[f32; 3]>, u32, u32)> {
    let win = frame.width;
    let hin = frame.height;
    let out_w = reduced_dim(win, 0.5);
    let out_h = reduced_dim(hin, 0.5);
    let (rggbx, rggby) = rggb_offset(cfa);
    // Block-origin clamps, verbatim from half_size_f (px_footprint=2):
    let x_base_cap = win.saturating_sub(6) & !1usize;
    let y_base_cap = hin.saturating_sub(6) & !1usize;
    let imax_cap = (win.saturating_sub(5) & !1usize) + rggbx;
    let jmax_cap = (hin.saturating_sub(5) & !1usize) + rggby;

    let pixels = crate::pipeline::fill_rows_cancellable(out_w, out_h, should_abort, |oy, row| {
        let py = y_base_cap.min(2 * oy) + rggby;
        let jmax = jmax_cap.min(py + 2);
        for (ox, dst) in row.iter_mut().enumerate() {
            let px = x_base_cap.min(2 * ox) + rggbx;
            let imax = imax_cap.min(px + 2);
            let mut col = [0.0f32; 3];
            let mut j = py;
            while j <= jmax {
                let mut i = px;
                while i <= imax {
                    col[0] += frame.raw_value(i, j).unwrap_or(0.0);
                    col[1] += frame.raw_value(i + 1, j).unwrap_or(0.0)
                        + frame.raw_value(i, j + 1).unwrap_or(0.0);
                    col[2] += frame.raw_value(i + 1, j + 1).unwrap_or(0.0);
                    i += 2;
                }
                j += 2;
            }
            let num = (((imax - px) / 2 + 1) * ((jmax - py) / 2 + 1)) as f32;
            *dst = [
                col[0].max(0.0) / num,
                col[1].max(0.0) / num / 2.0,
                col[2].max(0.0) / num,
            ];
        }
    })?;
    Some((pixels, out_w as u32, out_h as u32))
}

/// X-Trans third-size (darktable `third_size_xtrans_f`, scale = 1/3). Each 3x3
/// X-Trans cell averages to 2:5:2 R:G:B, so the accumulated channels are
/// divided by `num * 2`, `num * 5`, `num * 2`. Returns `(camera_rgb, w, h)`.
pub(crate) fn xtrans_third_size(
    frame: &RawLinearFrame,
    cfa: &CFA,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<[f32; 3]>, u32, u32)> {
    let win = frame.width;
    let hin = frame.height;
    let out_w = reduced_dim(win, 1.0 / 3.0);
    let out_h = reduced_dim(hin, 1.0 / 3.0);
    const PX_FOOTPRINT: f64 = 3.0; // 1 / scale at scale = 1/3 (samples == 1)
    let clamp_base = |v: f64, hi: usize| -> usize {
        let r = v.round();
        if r < 0.0 {
            0
        } else if r as usize > hi {
            hi
        } else {
            r as usize
        }
    };

    let pixels = crate::pipeline::fill_rows_cancellable(out_w, out_h, should_abort, |oy, row| {
        let py = clamp_base((oy as f64 - 0.5) * PX_FOOTPRINT, hin - 3);
        let ymax = (hin - 3).min(py + 3);
        for (ox, dst) in row.iter_mut().enumerate() {
            let px = clamp_base((ox as f64 - 0.5) * PX_FOOTPRINT, win - 3);
            let xmax = (win - 3).min(px + 3);
            let mut col = [0.0f32; 3];
            let mut num = 0u32;
            let mut yy = py;
            while yy <= ymax {
                let mut xx = px;
                while xx <= xmax {
                    for j in 0..3 {
                        for i in 0..3 {
                            let c = cfa.color_at(yy + j, xx + i).min(2);
                            col[c] += frame.raw_value(xx + i, yy + j).unwrap_or(0.0);
                        }
                    }
                    num += 1;
                    xx += 3;
                }
                yy += 3;
            }
            let n = num as f32;
            *dst = [
                col[0].max(0.0) / (n * 2.0),
                col[1].max(0.0) / (n * 5.0),
                col[2].max(0.0) / (n * 2.0),
            ];
        }
    })?;
    Some((pixels, out_w as u32, out_h as u32))
}
