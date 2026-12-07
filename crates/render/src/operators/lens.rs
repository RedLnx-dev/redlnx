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
// Manual vignetting (amount + midpoint, radial darken / lighten). Distortion
// and the other resampling corrections live in `geometry::lens`.

use rayon::prelude::*;
use redlnx_common::ManualLensCorrections;
use redlnx_common::utils::smoothstep;

use crate::pipeline::LinearImage;

pub fn apply(image: &mut LinearImage, manual: &ManualLensCorrections) {
    if is_identity(manual) {
        return;
    }
    apply_manual_vignette(image, manual.vignette_amount, manual.vignette_midpoint);
}

/// Exact-identity predicate of [`apply`] (the sub-0.5 amount early return).
/// Shared with the GPU chain planner, which treats this flat-only row as
/// chain-transparent when it is a no-op — one predicate, no drift.
pub(crate) fn is_identity(manual: &ManualLensCorrections) -> bool {
    manual.vignette_amount.abs() < 0.5
}

fn apply_manual_vignette(image: &mut LinearImage, amount: f32, midpoint: f32) {
    let strength = amount / 100.0; // -1.0 .. +1.0
    let mid = (midpoint.clamp(0.0, 100.0) / 100.0).clamp(0.05, 1.0);

    let w = image.width as f32;
    let h = image.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let half_diag = (cx * cx + cy * cy).sqrt().max(1.0);
    let pixels_w = image.width as usize;

    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let x = (i % pixels_w) as f32;
        let y = (i / pixels_w) as f32;
        let dx = (x - cx) / half_diag;
        let dy = (y - cy) / half_diag;
        let r = (dx * dx + dy * dy).sqrt();
        let t = smoothstep(mid, 1.0, r);
        let factor = 1.0 + strength * t;
        for v in px.iter_mut() {
            *v *= factor;
        }
    });
}
