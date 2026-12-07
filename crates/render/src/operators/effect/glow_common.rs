// File - glow_common.rs - shared highlight-glow primitive for the bloom &
// halation effect operators.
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
//    ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//    ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//    ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//
// Bloom and halation are the same layer recipe up to the final tint: isolate
// the highlights with a Levels black point at the threshold, Gaussian-blur that
// layer, and screen it back (see `recipe`). Bloom screens it achromatically;
// halation through a warm channel mix. The gather+blur stage is identical, so
// it lives here once and both operators call it.
//
// Ported piece: the resolution-independent blur sizing comes from darktable's
// bloom.c (GPL-3.0+, https://github.com/darktable-org/darktable). RedLnx code:
// AGPL-3.0.

use rayon::prelude::*;

use crate::filters::{extract_luma, gaussian_blur};
use crate::operators::effect::recipe;
use crate::pipeline::LinearImage;

/// Base blur radius as a fraction of the image diagonal (2%, soften uses 1%),
/// so preview and full-res match.
const GLOW_DIAG_FRACTION: f32 = 0.02;

/// Gather the blurred highlight-excess "glow" plane shared by bloom & halation.
///
/// `threshold` (0..100, 100 ~ white 1.0) is the Levels black point on the
/// encoded luminance: `(Y - thr) / (1 - thr)`, a ramp with no hard edge to
/// ring on. `size` (0..100) scales the blur sigma off
/// [`GLOW_DIAG_FRACTION`] of the image diagonal.
///
/// `source_weight` (same len as the buffer) multiplies the plane before the
/// blur, so the glow radiates from where it is concentrated (halation's
/// highlight edges); weighting after the blur would only paint the edge.
///
/// Returns one value >= 0 per pixel, row-major. The caller guards against an
/// empty image.
pub fn gather_glow(
    image: &LinearImage,
    size: f32,
    threshold: f32,
    source_weight: Option<&[f32]>,
) -> Vec<f32> {
    gather_glow_in(
        image,
        size,
        threshold,
        source_weight,
        (image.width, image.height),
        0.0,
    )
}

/// The glow blur sigma for `size` on a `canvas`: [`GLOW_DIAG_FRACTION`] of its
/// diagonal, scaled by the slider. A region is blurred as its canvas is.
pub(crate) fn glow_sigma(canvas: (u32, u32), size: f32) -> f32 {
    let w = canvas.0 as usize;
    let h = canvas.1 as usize;
    let diag = ((w * w + h * h) as f32).sqrt();
    let mrad = diag * GLOW_DIAG_FRACTION;
    mrad * (size.clamp(0.0, 100.0) + 1.0) / 100.0
}

/// [`gather_glow`] on a buffer cut from a larger `canvas`: the blur is sized on
/// the canvas, never on the buffer.
pub(crate) fn gather_glow_in(
    image: &LinearImage,
    size: f32,
    threshold: f32,
    source_weight: Option<&[f32]>,
    canvas: (u32, u32),
    exposure_ev: f32,
) -> Vec<f32> {
    gather_luma_glow(
        &extract_luma(image),
        (image.width, image.height),
        size,
        threshold,
        source_weight,
        canvas,
        exposure_ev,
    )
}

pub(crate) fn gather_luma_glow(
    luma: &[f32],
    dims: (u32, u32),
    size: f32,
    threshold: f32,
    source_weight: Option<&[f32]>,
    canvas: (u32, u32),
    exposure_ev: f32,
) -> Vec<f32> {
    let (w, h) = (dims.0 as usize, dims.1 as usize);
    let mut light = highlight_light(luma, threshold, exposure_ev);
    if let Some(weight) = source_weight {
        light
            .par_iter_mut()
            .zip(weight.par_iter())
            .for_each(|(l, &wgt)| *l *= wgt);
    }

    gaussian_blur(&light, w, h, glow_sigma(canvas, size))
}

/// The light the glow is gathered from, before the blur: the exposure-shifted
/// encoded luma past the Levels black point at `threshold` (0..100).
pub(crate) fn highlight_light(luma: &[f32], threshold: f32, exposure_ev: f32) -> Vec<f32> {
    let thr = threshold.clamp(0.0, 100.0) * 0.01;
    let gain = recipe::ev_gain(exposure_ev);
    luma.par_iter()
        .map(|&y| recipe::levels_black(recipe::encode(y) * gain, thr))
        .collect()
}
