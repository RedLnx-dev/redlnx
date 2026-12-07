// File - vignette.rs - `crs:` PV2012 Post-Crop Vignetting (6-param, 3 style modes) on the scene-linear Rec.2020 f32 buffer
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
// Post-crop vignette on the XMP `crs:PostCropVignette*` parameters: Amount /
// Midpoint / Feather / Roundness, Style (Highlight Priority / Color Priority /
// Paint Overlay) and Highlight Contrast. Original RedLnx implementation: a
// radial smoothstep falloff on a superellipse radius (Roundness -100 rounded
// rectangle, 0 the ellipse of the frame, +100 a circle; Feather 0 a hard
// edge). Inspired by darktable's
// vignette.c (GPL-3.0+, https://github.com/darktable-org/darktable).
// No darktable code is copied: vignette.c is a scale/falloff +
// brightness(-1..1) + saturation(-1..1) + shape radial model with no
// Style enum / Highlight-Contrast / Midpoint, a different param
// surface. Only the radial-weight + brightness/saturation-split idea
// informs the design. RedLnx code: AGPL-3.0.
//
// X-Trans safe: the weight is a smooth function of position only, ~constant
// over the 6x6 maze period. Highlight Priority and Paint Overlay are equal-RGB
// (multiply or lerp to a constant); Color Priority lerps chroma about the
// pixel's own grey mean under the same weight, so it is chroma-monotone.
//
// Pixel-wise, no neighbour access: budget <100 ms at 24 MP.

use rayon::prelude::*;
use redlnx_common::utils::smoothstep;
use redlnx_common::{VignetteSettings, VignetteStyle};

use crate::pipeline::LinearImage;

/// Color Priority: how far chroma is lifted back in the darkened falloff,
/// against the desaturation a plain multiply causes near black. Tuned by eye.
pub(crate) const COLOR_PRIORITY_SAT_K: f32 = 0.9;
/// Highlight Contrast: max fraction of the darkening pulled back on the
/// brightest pixels at slider 100, so speculars keep their punch. Tuned by eye.
pub(crate) const HL_CONTRAST_MAX: f32 = 0.85;
/// Radius of the falloff's half-way line at Midpoint 0 and 100, in units of
/// the inscribed ellipse (1.0 touches the frame edges, sqrt(2) the corners).
/// Tuned by eye.
const MIDPOINT_RADIUS: (f32, f32) = (0.4, 1.3);
/// Superellipse exponent at Roundness -100 (2 is the ellipse): the rounded
/// rectangle. Tuned by eye.
const RECT_EXPONENT: f32 = 16.0;
/// Falloff half-width at Feather 0, as a fraction of the midpoint radius: an
/// anti-aliased hard edge.
const HARD_EDGE: f32 = 0.005;

/// Symmetric photographic stop range at ±100 (`±2.5 EV`): corners darken
/// deeply without crushing to dead 0.0 and lighten symmetrically.
pub(crate) const VIGNETTE_MAX_STOPS: f32 = 2.5;

/// Identity gate matching [`resolve`].
pub fn is_identity(v: &VignetteSettings) -> bool {
    !v.enabled || v.amount.abs() < 0.5
}

/// Post-crop vignette. Identity when disabled or the amount is ~0.
pub fn apply(image: &mut LinearImage, v: &VignetteSettings) {
    apply_in(image, v, (image.width, image.height), (0, 0), 0.0);
}

/// [`apply`] on a buffer that is the rectangle at `origin` of a `canvas`: the
/// falloff is centred on the canvas and each pixel is placed at its canvas
/// coordinate, so a region carries exactly the pixels the whole canvas has
/// there. Highlight protection and white paint target track `exposure_ev`.
pub(crate) fn apply_in(
    image: &mut LinearImage,
    v: &VignetteSettings,
    canvas: (u32, u32),
    origin: (u32, u32),
    exposure_ev: f32,
) {
    let Some(terms) = resolve(v, exposure_ev) else {
        return; // identity no-op fast path (matches the flat)
    };
    let VignetteTerms {
        mode,
        inner,
        outer,
        exponent,
        circle,
        strength,
        hl_contrast,
        paint,
        linear_gain,
    } = terms;

    let cx = canvas.0 as f32 * 0.5;
    let cy = canvas.1 as f32 * 0.5;
    let (max_x, max_y) = half_extents(canvas, circle);
    let inv_exponent = 1.0 / exponent;
    let pw = image.width as usize;
    let (ox, oy) = (origin.0 as usize, origin.1 as usize);

    image
        .pixels
        .par_chunks_mut(pw)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = (((y + oy) as f32) - cy).abs() / max_y;
            let dy_n = dy.powf(exponent);
            for (x, px) in row.iter_mut().enumerate() {
                let dx = (((x + ox) as f32) - cx).abs() / max_x;
                // Superellipse radius: no crease on the diagonals.
                let r = (dx.powf(exponent) + dy_n).powf(inv_exponent);
                let t = smoothstep(inner, outer, r);
                if t <= 0.0 {
                    continue; // inside the clear centre: untouched
                }

                match mode {
                    Mode::HighlightPriority => {
                        let mut factor = (strength * t * VIGNETTE_MAX_STOPS).exp2();
                        if strength < 0.0 && hl_contrast > 0.0 {
                            // Keep exposed highlights punchy: pull the factor
                            // back toward 1 in proportion to exposed luma.
                            let luma = crate::color::luma_linear(*px) * linear_gain;
                            let protect = luma.clamp(0.0, 1.0);
                            let protect = protect * protect * hl_contrast;
                            factor = factor * (1.0 - protect) + protect;
                        }
                        px[0] *= factor;
                        px[1] *= factor;
                        px[2] *= factor;
                    }
                    Mode::ColorPriority => {
                        // As Highlight Priority, then re-lift chroma about
                        // the grey mean so the falloff stays saturated.
                        let factor = (strength * t * VIGNETTE_MAX_STOPS).exp2();
                        let mean = (px[0] + px[1] + px[2]) * (1.0 / 3.0);
                        let sat_gain = if strength < 0.0 {
                            1.0 + (-strength) * t * COLOR_PRIORITY_SAT_K
                        } else {
                            1.0
                        };
                        for v in px.iter_mut() {
                            let dark = *v * factor;
                            let dmean = mean * factor;
                            *v = dmean + (dark - dmean) * sat_gain;
                        }
                    }
                    Mode::PaintOverlay => {
                        // Flat overlay: blend toward the exposure-matched paint colour.
                        let a = (strength.abs() * t).clamp(0.0, 1.0);
                        px[0] = px[0] * (1.0 - a) + paint * a;
                        px[1] = px[1] * (1.0 - a) + paint * a;
                        px[2] = px[2] * (1.0 - a) + paint * a;
                    }
                }
            }
        });
}

/// The vignette style as a backend-neutral value.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mode {
    HighlightPriority,
    ColorPriority,
    PaintOverlay,
}

/// The vignette terms resolved from the settings, shared by the CPU kernel and
/// the GPU payload.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VignetteTerms {
    pub(crate) mode: Mode,
    pub(crate) inner: f32,
    pub(crate) outer: f32,
    /// Superellipse exponent of the radius: 2 an ellipse, higher a rectangle.
    pub(crate) exponent: f32,
    /// 0 = the ellipse of the canvas, 1 = a circle on its short side.
    pub(crate) circle: f32,
    pub(crate) strength: f32,
    pub(crate) hl_contrast: f32,
    pub(crate) paint: f32,
    pub(crate) linear_gain: f32,
}

/// The half-extents the radius is normalised by: the canvas's own, both
/// converging on its short side as `circle` goes to 1.
pub(crate) fn half_extents(canvas: (u32, u32), circle: f32) -> (f32, f32) {
    let half_w = (canvas.0 as f32 * 0.5).max(1.0);
    let half_h = (canvas.1 as f32 * 0.5).max(1.0);
    let short = half_w.min(half_h);
    (
        half_w + (short - half_w) * circle,
        half_h + (short - half_h) * circle,
    )
}

/// Resolve the slider normalization, the falloff geometry and the paint target
/// once; [`apply`] documents the semantics.
pub(crate) fn resolve(v: &VignetteSettings, exposure_ev: f32) -> Option<VignetteTerms> {
    if is_identity(v) {
        return None;
    }
    let linear_gain = super::recipe::linear_ev_gain(exposure_ev);
    let strength = (v.amount / 100.0).clamp(-1.0, 1.0); // <0 darken edges, >0 lighten
    let mid = v.midpoint.clamp(0.0, 100.0) / 100.0;
    let feather = v.feather.clamp(0.0, 100.0) / 100.0;
    // The falloff is centred on the midpoint radius and widens with the
    // feather on both sides, from a hard edge to a ramp that starts at the
    // centre of the frame.
    let centre = MIDPOINT_RADIUS.0 + (MIDPOINT_RADIUS.1 - MIDPOINT_RADIUS.0) * mid;
    let half_width = centre * feather.max(HARD_EDGE);
    let inner = centre - half_width;
    let outer = centre + half_width;
    let roundness = v.roundness.clamp(-100.0, 100.0) / 100.0;
    let exponent = 2.0 * (RECT_EXPONENT / 2.0).powf((-roundness).max(0.0));
    let circle = roundness.max(0.0);
    let hl_contrast = (v.highlight_contrast.clamp(0.0, 100.0) / 100.0) * HL_CONTRAST_MAX;

    // XMP PostCropVignetteStyle: 1 Highlight Priority, 2 Color Priority,
    // 3 Paint Overlay. The other VignetteStyle variants (PostCrop / Soft /
    // Hard) fall back to Highlight Priority.
    let mode = match v.style {
        VignetteStyle::ColorPriority => Mode::ColorPriority,
        VignetteStyle::PaintOverlay => Mode::PaintOverlay,
        _ => Mode::HighlightPriority,
    };
    // Paint Overlay target: corners painted toward black (darken) or
    // exposed white (lighten).
    let paint = if strength < 0.0 {
        0.0_f32
    } else {
        1.0_f32 / linear_gain
    };
    Some(VignetteTerms {
        mode,
        inner,
        outer,
        exponent,
        circle,
        strength,
        hl_contrast,
        paint,
        linear_gain,
    })
}
