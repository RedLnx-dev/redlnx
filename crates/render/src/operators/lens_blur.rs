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
// Lens blur preserves the uniform Gaussian path for imported settings.
// Relative-focus edits consume the shared depth raster; absent rasters defer
// the effect until the producer binds them. Relative depth does not imply meters.

mod depth;
pub use depth::{
    Aperture, MAX_BLADES, apply_with_rasters, blur_radius, boosted_pixel, reduction, region_support,
};

use rayon::prelude::*;
use redlnx_common::LensBlurSettings;

use crate::color::REC709_LUMA;
use crate::filters::gaussian_blur;
use crate::pipeline::LinearImage;

/// Gaussian sigma of the uniform blur in px of a buffer at `scale` of native.
pub fn uniform_sigma(lb: &LensBlurSettings, scale: f32) -> f32 {
    let amount = (lb.blur_amount.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    (2.0 + amount * 18.0) * scale.max(0.0) // 2..20 native px
}

pub fn apply(image: &mut LinearImage, lb: &LensBlurSettings, scale: f32) {
    if !lb.enabled || lb.blur_amount.abs() < 0.5 {
        return;
    }
    let amount = (lb.blur_amount.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    if amount <= 0.0 {
        return;
    }
    let sigma = uniform_sigma(lb, scale);

    let w = image.width as usize;
    let h = image.height as usize;

    let mut r = Vec::with_capacity(w * h);
    let mut g = Vec::with_capacity(w * h);
    let mut b = Vec::with_capacity(w * h);

    let hl_thresh = (lb.highlights_threshold.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    let hl_boost = (lb.highlights_boost.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);

    for px in &image.pixels {
        let mut rp = px[0];
        let mut gp = px[1];
        let mut bp = px[2];
        if hl_boost > 0.0 {
            // Rec.709 luma (`color::REC709_LUMA`), bit-identical with the GPU
            // arm in `lens_blur.wgsl`; the working-space `LUMA_*` would move
            // pixels.
            let luma = rp * REC709_LUMA[0] + gp * REC709_LUMA[1] + bp * REC709_LUMA[2];
            if luma > hl_thresh {
                let lift = 1.0 + hl_boost * 2.0 * (luma - hl_thresh) / (1.0 - hl_thresh).max(1e-3);
                rp *= lift;
                gp *= lift;
                bp *= lift;
            }
        }
        r.push(rp);
        g.push(gp);
        b.push(bp);
    }

    let r_blur = gaussian_blur(&r, w, h, sigma);
    let g_blur = gaussian_blur(&g, w, h, sigma);
    let b_blur = gaussian_blur(&b, w, h, sigma);

    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        px[0] = r_blur[i];
        px[1] = g_blur[i];
        px[2] = b_blur[i];
    });
}
