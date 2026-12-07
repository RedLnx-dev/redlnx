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

use rayon::prelude::*;
use redlnx_common::{CrispSettings, DarkOrtonSettings, ProMistSettings};

use crate::{
    color::luma_linear, filters::gaussian_blur, operators::effect::recipe, pipeline::LinearImage,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    ProMist,
    DarkOrton,
    Crisp,
}

/// Resolved controls shared with the device.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Params {
    pub kind: Kind,
    pub size: f32,
    pub amount: f32,
    pub controls: [f32; 4],
    /// Exposure factor on encoded values (`2^(ev/GAMMA)`, `1` at 0 EV).
    pub ev_gain: f32,
    /// Exposure factor in linear light (`2^ev`, `1` at 0 EV).
    pub linear_gain: f32,
    /// Pro-Mist highlight gate on encoded luma (`0..=1`, default `0.62`).
    pub threshold: f32,
}

pub(crate) fn unit(value: f32) -> f32 {
    value.clamp(0.0, 100.0) * 0.01
}

/// Pro-Mist's diffused copy at Softness 100: a diffusion filter scatters part
/// of the light and keeps a sharp image under it, so the copy never replaces
/// the frame.
const MIST_DIFFUSION_OPACITY: f32 = 0.5;

pub(crate) fn mist(p: &ProMistSettings, exposure_ev: f32) -> Option<Params> {
    (p.enabled && p.strength > 0.0).then(|| Params {
        kind: Kind::ProMist,
        size: p.size,
        amount: unit(p.strength),
        controls: [
            unit(p.veil),
            unit(p.blacks),
            MIST_DIFFUSION_OPACITY * unit(p.softness),
            unit(p.color),
        ],
        ev_gain: recipe::ev_gain(exposure_ev),
        linear_gain: recipe::linear_ev_gain(exposure_ev),
        threshold: unit(p.threshold),
    })
}

/// Dark Orton's Multiply layer opacity at full strength. Multiply squares the
/// encoded tone, so the whole layer takes the shadows four stops down to
/// black; at half, the deepest lose a stop and a half and still read.
const DARK_ORTON_OPACITY: f32 = 0.5;

pub(crate) fn dark(p: &DarkOrtonSettings, exposure_ev: f32) -> Option<Params> {
    (p.enabled && p.strength > 0.0).then(|| Params {
        kind: Kind::DarkOrton,
        size: p.size,
        amount: DARK_ORTON_OPACITY * unit(p.strength),
        controls: [unit(p.density), unit(p.highlights), unit(p.saturation), 0.0],
        ev_gain: recipe::ev_gain(exposure_ev),
        linear_gain: recipe::linear_ev_gain(exposure_ev),
        threshold: 0.0,
    })
}

/// Encoded mid-grey (linear 0.18), the pivot Crisp's midtone pop anchors on.
const CRISP_MID_PIVOT: f32 = 0.46;

/// Crisp: halo-free multi-scale 3D pop. `amount` scales the whole effect
/// smoothly from zero (no step jump when enabled); `controls` carry broad
/// dimensional contrast and fine tactile detail.
pub(crate) fn crisp(p: &CrispSettings, exposure_ev: f32) -> Option<Params> {
    (p.enabled && p.strength > 0.0).then(|| Params {
        kind: Kind::Crisp,
        size: p.size,
        amount: unit(p.strength),
        controls: [unit(p.contrast), unit(p.detail), 0.0, 0.0],
        ev_gain: recipe::ev_gain(exposure_ev),
        linear_gain: recipe::linear_ev_gain(exposure_ev),
        threshold: 0.0,
    })
}

pub(crate) fn sigmas(canvas: (u32, u32), size: f32) -> (f32, f32) {
    let diagonal = (canvas.0 as f32).hypot(canvas.1 as f32);
    let broad = diagonal * (0.0005 + 0.015 * unit(size).powi(2));
    (broad * 0.2, broad)
}

/// Crisp's High Pass radius: the recipes' 2.5-3.5 px on a 24 MP frame and
/// 4-5.5 px on a 42 MP one, as a share of the diagonal.
pub(crate) fn high_pass_sigma(canvas: (u32, u32)) -> f32 {
    ((canvas.0 as f32).hypot(canvas.1 as f32) * 0.00045).max(0.5)
}

/// Redescending edge-safe detail curve: linear for fine texture (`|d| << knee`),
/// rolling smoothly back toward zero on hard high-contrast borders so silhouettes
/// never develop bright or dark ringing halos. Mirrored in `diffusion.wgsl`.
#[inline]
fn edge_safe(delta: f32, knee: f32) -> f32 {
    let r = delta / knee;
    delta / (1.0 + r * r)
}

/// The highlight layer: encoded luma past `threshold`, at `color` saturation.
fn highlight(encoded: [f32; 3], color: f32, threshold: f32) -> [f32; 3] {
    let y = luma_linear(encoded).max(0.0);
    let gate = (y - threshold).max(0.0) / y.max(1e-6);
    encoded.map(|c| (y + (c - y) * color).max(0.0) * gate)
}

/// Dark Orton's multiply layer: the blurred copy at `saturation`, through a
/// Levels midtone of `1 + density`.
fn dark_layer(blurred: [f32; 3], density: f32, saturation: f32) -> [f32; 3] {
    let y = luma_linear(blurred);
    blurred.map(|c| (y + (c - y) * saturation).max(0.0).powf(1.0 + density))
}

/// Effects run on the exposure-shifted opRGB image (`recipe`):
/// Dark Orton: a Gaussian-blurred copy in Multiply at reduced opacity, held off
/// the highlights by a Blend-If style protection.
/// Pro-Mist: a blurred copy in Normal at partial opacity for the diffusion,
/// plus the highlights blurred and screened for the glow, less the light each
/// pixel already has; Black Pro-Mist's preserved blacks are a Blend-If on the
/// darks.
/// Crisp: halo-free multi-scale luma pop (broad volume separation + midtone
/// micro-contrast + fine edge-stopped detail), applied as a chroma-preserving
/// luminance ratio so silhouettes keep no ringing halos.
pub(crate) fn apply(image: &mut LinearImage, p: Params, canvas: (u32, u32)) {
    if image.pixels.is_empty() {
        return;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let (narrow, broad) = sigmas(canvas, p.size);
    let gain = p.ev_gain;
    let inv_gain = 1.0 / gain;
    let blur_rgb = |pixels: &[[f32; 3]], sigma| -> [Vec<f32>; 3] {
        std::array::from_fn(|c| {
            gaussian_blur(
                &pixels.iter().map(|px| px[c]).collect::<Vec<_>>(),
                w,
                h,
                sigma,
            )
        })
    };
    let encoded: Vec<[f32; 3]> = image
        .pixels
        .par_iter()
        .map(|px| px.map(|c| recipe::encode(c) * gain))
        .collect();
    let soft = blur_rgb(&encoded, broad);
    if p.kind == Kind::Crisp {
        let fine = blur_rgb(&encoded, high_pass_sigma(canvas));
        let [contrast, detail, _, _] = p.controls;
        image
            .pixels
            .par_iter_mut()
            .zip(encoded.par_iter())
            .enumerate()
            .for_each(|(i, (px, e))| {
                let y = luma_linear(*e).max(0.0);
                let soft_y = luma_linear([soft[0][i], soft[1][i], soft[2][i]]).max(0.0);
                let fine_y = luma_linear([fine[0][i], fine[1][i], fine[2][i]]).max(0.0);
                let pop_broad = edge_safe(y - soft_y, 0.16) * 0.85 * contrast;
                let mid_offset = y - CRISP_MID_PIVOT;
                let mid_t = (mid_offset / (1.0 - CRISP_MID_PIVOT)).clamp(-1.0, 1.0);
                let mid_curve = mid_offset * (1.0 - mid_t * mid_t) * 0.22 * contrast;
                let pop_fine = edge_safe(y - fine_y, 0.10) * 1.45 * detail;
                let guard = (y / (y + 0.04)) / (1.0 + (y - 0.90).max(0.0) * 4.0);
                let delta = p.amount * guard * (pop_broad + mid_curve + pop_fine);
                let ratio = if y > 1e-4 {
                    (y + delta).max(0.0) / y
                } else {
                    1.0
                };
                for c in 0..3 {
                    px[c] = recipe::decode(e[c] * ratio * inv_gain);
                }
            });
        return;
    }
    if p.kind == Kind::DarkOrton {
        image
            .pixels
            .par_iter_mut()
            .zip(encoded.par_iter())
            .enumerate()
            .for_each(|(i, (px, e))| {
                let y = luma_linear(*px).max(0.0) * p.linear_gain;
                let protect = p.controls[1] * y / (y + 0.5);
                let opacity = p.amount * (1.0 - protect);
                let layer = dark_layer(
                    [soft[0][i], soft[1][i], soft[2][i]],
                    p.controls[0],
                    p.controls[2],
                );
                for c in 0..3 {
                    let multiplied = recipe::multiply(e[c], layer[c]);
                    px[c] = recipe::decode((e[c] + (multiplied - e[c]) * opacity) * inv_gain);
                }
            });
        return;
    }
    let source: Vec<_> = encoded
        .par_iter()
        .map(|&e| highlight(e, p.controls[3], p.threshold))
        .collect();
    let near = blur_rgb(&source, narrow);
    let far = blur_rgb(&source, broad);
    image
        .pixels
        .par_iter_mut()
        .zip(encoded.par_iter())
        .enumerate()
        .for_each(|(i, (px, e))| {
            let y = luma_linear(*px).max(0.0) * p.linear_gain;
            let black_guard = 1.0 - p.controls[1] * (0.18 / (y + 0.18));
            for c in 0..3 {
                let diffused = e[c] + (soft[c][i] - e[c]) * p.controls[2] * black_guard;
                // Only the light received beyond the pixel's own: a bright
                // surface keeps its content and spills past its edges.
                let far_weight = 0.3 + p.controls[0];
                let spill =
                    0.7 * near[c][i] + far_weight * far[c][i] - (0.7 + far_weight) * source[i][c];
                let glow = recipe::light_layer(spill.max(0.0)) * black_guard;
                let mist = recipe::screen(diffused, glow);
                px[c] = recipe::decode((e[c] + (mist - e[c]) * p.amount) * inv_gain);
            }
        });
}
