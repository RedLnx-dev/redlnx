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

use crate::{filters::gaussian_blur, pipeline::LinearImage};
use rayon::prelude::*;
use redlnx_common::LightWrapSettings;

pub(crate) fn is_identity(p: &LightWrapSettings) -> bool {
    !p.enabled || p.strength <= 0.0 || p.mask_id.is_empty()
}

pub(crate) fn sigma(canvas: (u32, u32), size: f32) -> f32 {
    canvas.0.min(canvas.1) as f32 * (0.0005 + 0.02 * super::diffusion::unit(size).powi(2))
}

/// Blur only exterior light. The destination is the selected side of the
/// boundary; uniform illumination cannot create a painted bright outline.
pub(crate) fn apply(
    image: &mut LinearImage,
    p: &LightWrapSettings,
    weights: &[f32],
    canvas: (u32, u32),
) {
    if is_identity(p) || image.pixels.is_empty() || weights.len() != image.pixels.len() {
        return;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let outside: Vec<_> = weights.iter().map(|v| 1.0 - v.clamp(0.0, 1.0)).collect();
    let radius = sigma(canvas, p.size);
    let light: [Vec<f32>; 3] = std::array::from_fn(|c| {
        let source: Vec<_> = image
            .pixels
            .iter()
            .zip(&outside)
            .map(|(px, &weight)| px[c].max(0.0) * weight)
            .collect();
        gaussian_blur(&source, w, h, radius)
    });
    let coverage = gaussian_blur(&outside, w, h, radius);
    let amount = super::diffusion::unit(p.strength) * 2.0;
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let edge = weights[i].clamp(0.0, 1.0) * amount;
        for c in 0..3 {
            px[c] += (light[c][i] - px[c].max(0.0) * coverage[i]).max(0.0) * edge;
        }
    });
}
