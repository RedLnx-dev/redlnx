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
// Bayer dual demosaic — faithful port of darktable's `dual_demosaic`
// (src/iop/demosaicing/dual.c:30-87), Copyright (C) darktable developers,
// GPL-3.0-or-later; GPL-3 use from an AGPL-3.0 work is licence-compatible
// (AGPL-3.0 §13). Idea/formula transcription, not a copy.
//
// Pure orchestration: RCD (detail) + VNG-linear with colour smoothing
// (smooth), blended per pixel on a gaussian-blurred Scharr detail mask.
// The kernels live in `demosaic_dual/`; the demosaic legs are the already
// bit-identical RCD / VNG ports. Not the production default — that is RCD
// alone; this is the step the `HighQuality` intent selects, plus the explicit
// audit method.

use rawler::CFA;
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

use super::demosaic_dual::{detail, gaussian9, smoothing};
use super::{demosaic_bayer_rcd, demosaic_bayer_vng};

/// darktable `dual_thrs` `$DEFAULT` (demosaic.c:150,403,425). Baked const,
/// no GUI knob.
const DUAL_THRS: f32 = 0.20;

pub struct DualStages {
    pub high: Vec<[f32; 3]>,
    pub smooth: Vec<f32>,
    pub scharr: Vec<f32>,
    pub blend: Vec<f32>,
    pub mask: Vec<f32>,
}

pub fn demosaic_stages(frame: &RawLinearFrame, cfa: &CFA) -> DualStages {
    let width = frame.width;
    let height = frame.height;
    let high = demosaic_bayer_rcd::demosaic(frame, cfa);
    let mut inp = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            inp[y * width + x] = frame.raw_value(x, y).unwrap_or(0.0);
        }
    }
    let mut smooth = demosaic_bayer_vng::vng_interpolate(&inp, width, height, cfa, true);
    smoothing::color_smoothing(&mut smooth, width, height, smoothing::SMOOTH_2);
    let scharr = detail::scharr_mask(&high, width, height);
    let blend = detail::detail_blend(&scharr, detail::slider2contrast(DUAL_THRS));
    let mut mask = vec![0.0f32; width * height];
    gaussian9::gaussian_9x9_blur_1(&blend, &mut mask, width, height, 2.0, 0.0, 1.0);
    DualStages {
        high,
        smooth,
        scharr,
        blend,
        mask,
    }
}

/// Dual RCD+VNG Bayer demosaic. Returns camera-RGB linear, before colour
/// matrix and WB (as the RCD and VNG ports).
pub fn demosaic(frame: &RawLinearFrame, cfa: &CFA) -> Vec<[f32; 3]> {
    let width = frame.width;
    let height = frame.height;
    // dual.c:40 guard — below 16px the dual stays plain RCD.
    if width < 16 || height < 16 {
        return demosaic_bayer_rcd::demosaic(frame, cfa);
    }
    let DualStages {
        mut high,
        smooth,
        mask,
        ..
    } = demosaic_stages(frame, cfa);

    // dual.c:74-81 — interpolatef(a,b,c) = a*(b-c)+c, exact float form.
    high.par_iter_mut().enumerate().for_each(|(idx, px)| {
        let m = mask[idx];
        for c in 0..3 {
            let s = smooth[4 * idx + c];
            px[c] = m * (px[c] - s) + s;
        }
    });
    high
}

// Golden for the darktable dual Bayer port (the `HighQuality` Bayer kernel).
// Baked from the port itself, end-to-end bit-identical vs the darktable dual
// oracle (all stages, 3 makers). Locks: finite &
// in-range + a captured interior RGB block. The dual blends RCD and VNG, so
// no measured-sample preservation applies (unlike RCD/VNG).
#[cfg(test)]
#[path = "demosaic_bayer_dual_golden_dual.rs"]
mod golden_dual;
