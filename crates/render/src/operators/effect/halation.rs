// File - halation.rs - warm film-halation glow (Levels-gated highlights, blur,
// screened through a warm channel mix) on the encoded scene-linear buffer.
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
// Film halation: light crossing the emulsion reflects off the back of the
// support and re-exposes it from behind; the short wavelengths are absorbed on
// the way, so a red/orange halo bleeds out of the brightest highlights. Original
// RedLnx model, no darktable analog.
//
// The image-editor recipe (discuss.pixls.us "CineStill 800T on a budget"):
// crush a desaturated copy to its highlights, blur, tint red, screen back. Here:
//   glow = light_layer(blur(levels_black(Y_e, threshold) * edge_weight))
//   out  = screen(e, strength * glow * (1, kg, kb))      e = encoded pixel
// The glow plane is bloom's (`glow_common::gather_glow`); the edge weight keeps
// the halo at highlight borders instead of over bright flats.
//
// X-Trans safe: the glow is a low-pass of luminance (the 6x6 maze is
// attenuated) and the tint is a per-channel constant, so no spatial structure
// is injected.

use rayon::prelude::*;
use redlnx_common::{DevelopSettings, HalationSettings};

use crate::color::luma_linear;
use crate::filters::{edge_mask, gaussian_blur};
use crate::operators::detail::DetailScale;
use crate::operators::effect::glow_common::gather_luma_glow;
use crate::operators::effect::recipe;
use crate::pipeline::LinearImage;

/// Smoothing sigma (native px) of the highlight-edge mask that concentrates the
/// source at high-contrast borders; small, so it hugs real edges. Tuned by eye.
///
/// The glow radius is already a fraction of the diagonal
/// (`glow_common::GLOW_DIAG_FRACTION`); this sigma rides the pipe scale
/// (`DetailScale`) and is floored, not skipped: without the mask the halo
/// would cover bright flats.
pub(crate) const SIGMA_EDGE: f32 = 1.5;

/// Minimum source weight of bright, non-clipped highlight interiors, so a halo
/// does not need a clipped border to appear.
pub(crate) const LIVE_HIGHLIGHT_WEIGHT: f32 = 0.10;

/// Size 0..100 maps to the same 0..5% short-side radius used by selection
/// feathering; radius/3 is its Gaussian sigma. Feathers the edge weight before
/// the light is gathered, not the final glow.
pub(crate) fn edge_feather_sigma(width: u32, height: u32, size: f32) -> f32 {
    let feather_pct = size.clamp(0.0, 100.0) * 0.05;
    let radius = (feather_pct * width.min(height) as f32 * 0.01).round();
    if radius < 1.0 { 0.0 } else { radius / 3.0 }
}

pub(crate) fn tint_factors(warmth: f32) -> (f32, f32) {
    let warmth = warmth.clamp(0.0, 100.0) * 0.01;
    (1.0 - 0.65 * warmth, 1.0 - 0.98 * warmth)
}

/// The halation a photo takes. A black and white photo has no colour for the
/// halo to carry: its glow is neutral, as on black and white film.
pub(crate) fn of(adj: &DevelopSettings) -> HalationSettings {
    let mut settings = adj.halation;
    if adj.convert_to_grayscale && !adj.colorize_grayscale {
        settings.warmth = 0.0;
    }
    settings
}

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the fast path below returns on.
pub fn is_identity(p: &HalationSettings) -> bool {
    !p.enabled || (p.strength * 0.01).clamp(0.0, 1.0) <= 0.0
}

/// Warm halation glow on the scene-linear buffer, in place; only adds light.
pub fn apply(image: &mut LinearImage, p: &HalationSettings, scale: DetailScale) {
    apply_in(image, p, scale, (image.width, image.height), 0.0);
}

/// [`apply`] on a buffer cut from a larger `canvas`: the feather and the glow
/// are sized on the canvas, and the threshold and Screen blend evaluate at the
/// photo's `exposure_ev`.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    p: &HalationSettings,
    scale: DetailScale,
    canvas: (u32, u32),
    exposure_ev: f32,
) {
    let strength = (p.strength * 0.01).clamp(0.0, 1.0);
    if is_identity(p) {
        return; // identity no-op fast path
    }
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    let gain = recipe::ev_gain(exposure_ev);
    let inv_gain = 1.0 / gain;

    // Edge-weight the highlight source before the blur, so the halo starts at
    // bright/dark borders and radiates out instead of washing bright flats.
    let luma: Vec<f32> = image.pixels.iter().map(|&px| luma_linear(px)).collect();
    let mut source_weight = edge_mask(&luma, w, h, scale.px_floored(SIGMA_EDGE));
    let feather_sigma = edge_feather_sigma(canvas.0, canvas.1, p.size);
    if feather_sigma > 0.0 {
        source_weight = gaussian_blur(&source_weight, w, h, feather_sigma);
    }
    let threshold = p.threshold.clamp(0.0, 100.0) * 0.01;
    let highlight_span = (1.0 - threshold).max(0.1);
    source_weight
        .par_iter_mut()
        .zip(luma.par_iter())
        .for_each(|(weight, &y)| {
            // Interior support ramps from the threshold to its floor at scene
            // white; `max`, not a sum, with the edge weight.
            let t = ((recipe::encode(y) * gain - threshold) / highlight_span).clamp(0.0, 1.0);
            let live = t * t * (3.0 - 2.0 * t) * LIVE_HIGHLIGHT_WEIGHT;
            *weight = weight.max(live);
        });
    let glow = gather_luma_glow(
        &luma,
        (image.width, image.height),
        p.size,
        p.threshold,
        Some(&source_weight),
        canvas,
        exposure_ev,
    );

    // Channel Mixer tint: red carries the full glow, green and blue attenuate
    // as warmth rises. Constant per-channel factors inject no spatial
    // structure. At warmth 100, green keeps 35% and blue 2% of the glow.
    let (kg, kb) = tint_factors(p.warmth);
    let tint = [1.0, kg, kb];
    image
        .pixels
        .par_iter_mut()
        .zip(glow.par_iter())
        .for_each(|(px, &g)| {
            let layer = recipe::light_layer(g) * strength;
            for c in 0..3 {
                px[c] = recipe::decode(
                    recipe::screen(recipe::encode(px[c]) * gain, layer * tint[c]) * inv_gain,
                );
            }
        });
}
