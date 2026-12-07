// File - soften.rs - Orton effect (sharp copy times blurred copy, tone-neutral) on the encoded scene-linear buffer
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
// The Orton sandwich: two overexposed slides of the same frame, one sharp and
// one out of focus, projected together. The layer recipes write it as a
// Gaussian-blurred copy in Multiply over the sharp one, at the stack's opacity.
//   s   = sqrt(e)                      e = encoded pixel (see `recipe`)
//   b   = blur(desaturate(s) * gain)   gain = the brightness lift, in stops
//   out = e + mix * (s*b - e)
// The square root is the overexposure whose sandwich returns a flat tone to
// itself, so the effect is the glow alone. The recipes overexpose with Screen,
// whose sandwich is the tone curve (2e - e^2)^2: it closes everything below
// mid-grey and darkens the frame with the opacity.
// The blur is sized on the canvas diagonal so preview and export match: size 50
// is the recipes' 15-25 px radius on a 20-45 MP frame, reading
// their radius as the Gaussian sigma. The diagonal-relative size curve derives from
// darktable's soften.c (GPL-3.0+, https://github.com/darktable-org/darktable);
// RedLnx code: AGPL-3.0.
//
// X-Trans: the copy is low-passed before it touches the image, and every other
// step is pointwise on each pixel's own channels, so no 6x6 structure is
// injected.

use rayon::prelude::*;
use redlnx_common::SoftenSettings;

use crate::color::luma_linear;
use crate::filters::gaussian_blur;
use crate::operators::effect::recipe;
use crate::pipeline::LinearImage;

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the fast path below returns on.
pub fn is_identity(p: &SoftenSettings) -> bool {
    !p.enabled || (p.mix * 0.01).clamp(0.0, 1.0) <= 0.0
}

pub fn apply(image: &mut LinearImage, p: &SoftenSettings) {
    apply_in(image, p, (image.width, image.height), 0.0);
}

/// [`apply`] on a buffer cut from a larger `canvas`: the blur is sized on the
/// canvas diagonal, and the Orton sandwich runs in exposure-shifted opRGB.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    p: &SoftenSettings,
    canvas: (u32, u32),
    exposure_ev: f32,
) {
    let amt = (p.mix * 0.01).clamp(0.0, 1.0);
    if is_identity(p) {
        return;
    }
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    let sat = (p.saturation * 0.01).clamp(0.0, 1.0);
    let gain = recipe::ev_gain(p.brightness);
    let ev_gain = recipe::ev_gain(exposure_ev);
    let inv_ev_gain = 1.0 / ev_gain;
    let sigma = blur_sigma(canvas.0, canvas.1, p.size);

    let sharp: Vec<[f32; 3]> = image
        .pixels
        .par_iter()
        .map(|px| px.map(|c| (recipe::encode(c) * ev_gain).max(0.0).sqrt()))
        .collect();
    let plane = |sel: usize| -> Vec<f32> {
        sharp
            .par_iter()
            .map(|&s| {
                let y = luma_linear(s);
                (y + (s[sel] - y) * sat) * gain
            })
            .collect()
    };
    let glow = [
        gaussian_blur(&plane(0), w, h, sigma),
        gaussian_blur(&plane(1), w, h, sigma),
        gaussian_blur(&plane(2), w, h, sigma),
    ];

    image
        .pixels
        .par_iter_mut()
        .zip(sharp.par_iter())
        .enumerate()
        .for_each(|(i, (px, s))| {
            for c in 0..3 {
                let e = recipe::encode(px[c]) * ev_gain;
                let orton = s[c] * glow[c][i];
                px[c] = recipe::decode((e + (orton - e) * amt) * inv_ev_gain);
            }
        });
}

/// Linear + quadratic size curve: responsive even at low sizes (size 0 = 0.048%
/// of diagonal, size 25 = 0.20%, size 50 = 0.44%, size 100 = 1.20%).
pub(crate) fn blur_sigma(width: u32, height: u32, size: f32) -> f32 {
    let n = size.clamp(0.0, 100.0) * 0.01;
    (width as f32).hypot(height as f32) * 0.012 * (0.04 + 0.36 * n + 0.60 * n * n)
}
