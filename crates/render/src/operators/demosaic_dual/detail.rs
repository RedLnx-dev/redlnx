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
// Detail mask for the dual demosaic — faithful port of darktable
// src/develop/masks/detail.c (`dt_masks_calc_scharr_mask` :107-154,
// rawmode=TRUE; `dt_masks_calc_detail_blend` :156-179, detail=TRUE) and
// src/iop/demosaicing/dual.c:25-28 (`_slider2contrast`), Copyright (C)
// darktable developers, GPL-3.0-or-later; GPL-3 use from an AGPL-3.0 work is
// licence-compatible (AGPL-3.0 §13). Idea/formula transcription, not a copy.

use rayon::prelude::*;

use super::kernels::{fast_expf, scharr_gradient};

/// dual.c:25-28 — dual-threshold slider to mask contrast.
pub fn slider2contrast(slider: f32) -> f32 {
    0.005 * slider.powf(1.1)
}

/// detail.c:107-154 — Scharr gradient mask over Y0 = sqrt(mean(max(0, RGB))).
/// wb = {1,1,1}: the pipeline feeds non-WB camera RGB, so darktable's
/// 1/temperature.coeffs un-WB step is the identity here.
pub fn scharr_mask(src: &[[f32; 3]], width: usize, height: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; width * height];
    tmp.par_iter_mut().zip(src.par_iter()).for_each(|(t, px)| {
        let val = px[0].max(0.0) + px[1].max(0.0) + px[2].max(0.0);
        *t = (val / 3.0).sqrt();
    });

    let mut mask = vec![0.0f32; width * height];
    mask.par_chunks_exact_mut(width)
        .enumerate()
        .for_each(|(row, mrow)| {
            // detail.c:142-149 — edge rows/cols clamp to the first interior one.
            let irow = row.clamp(1, height - 2);
            for (col, m) in mrow.iter_mut().enumerate() {
                let icol = col.clamp(1, width - 2);
                let idx = irow * width + icol;
                *m = (scharr_gradient(&tmp, idx, width) / 16.0).clamp(0.0, 1.0);
            }
        });
    mask
}

/// detail.c:156-179 — sigmoid blend factor per mask sample (detail=TRUE).
pub fn detail_blend(src: &[f32], threshold: f32) -> Vec<f32> {
    let ithreshold = 16.0 / threshold.max(1e-7);
    src.par_iter()
        .map(|&v| (1.0 / (1.0 + fast_expf(16.0 - ithreshold * v))).clamp(0.0, 1.0))
        .collect()
}
