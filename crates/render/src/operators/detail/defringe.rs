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
// Edge-localized purple/green defringe on unbounded linear Rec.2020.
// Chroma-edge detection and one-pixel growth follow darktable defringe.c (GPL-3.0+).
// Hue selection is RedLnx-native; correction preserves luminance and neutral pixels.

use rayon::prelude::*;
use redlnx_common::DefringeSettings;

use super::DetailScale;
use crate::color::{LIN_REC2020_TO_LIN_SRGB, luma_linear, mat3_mul_vec3, rgb_to_hsl};
use crate::pipeline::LinearImage;

#[path = "defringe_auto.rs"]
pub(crate) mod auto;
#[path = "defringe_edges.rs"]
mod edges;
#[cfg(feature = "gpu")]
pub(crate) use edges::lab_matrix;

pub(crate) const EDGE_SIGMA: f32 = 2.0;
pub(crate) const EDGE_GATE_K: f32 = 3.0;
// HSL saturation assumes bounded RGB and becomes negative above white.
pub(crate) const MIN_SAT: f32 = 0.10;
// The outer half feathers the band (about 16 degrees at the default ends);
// interior hues keep the full Amount.
pub(crate) const BAND_CORE: f32 = 0.5;

pub fn apply(image: &mut LinearImage, defringe: &DefringeSettings) {
    apply_scaled(image, defringe, DetailScale::NATIVE);
}

/// Only the spatial detector scales with resolution; hue and Amount are dimensionless.
pub fn apply_scaled(image: &mut LinearImage, defringe: &DefringeSettings, scale: DetailScale) {
    let (purple, green) = hue_bands(defringe);
    if (purple.is_none() && green.is_none()) || image.pixels.is_empty() {
        return;
    }
    let w = image.width as usize;
    let h = image.height as usize;
    let edge = edges::chroma_edges(image, scale.px(EDGE_SIGMA));
    let mean = edge.par_iter().map(|&v| f64::from(v)).sum::<f64>() / edge.len() as f64;
    let inv_scale = 1.0 / (mean as f32 * EDGE_GATE_K).max(1e-6);
    let weights: Vec<f32> = image
        .pixels
        .par_iter()
        .map(|px| {
            let Some(selection) = selection_rgb(*px) else {
                return 0.0;
            };
            let hue = rgb_to_hsl(selection).0;
            [purple, green]
                .into_iter()
                .flatten()
                .map(|b| band_weight(hue, b) * b.amount)
                .fold(0.0_f32, f32::max)
        })
        .collect();
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        if selection_rgb(*px).is_none() {
            return;
        }
        // Hue support grows with the detector; mixed boundary hues cannot veto a selected fringe.
        let t = (edges::neighborhood_max(&edge, w, h, i) * inv_scale).clamp(0.0, 1.0);
        let desat = edges::neighborhood_max(&weights, w, h, i) * t * t * (3.0 - 2.0 * t);
        if desat > 0.0 {
            let neutral = luma_linear(*px);
            for c in px {
                *c = *c * (1.0 - desat) + neutral * desat;
            }
        }
    });
}

fn selection_rgb(pixel: [f32; 3]) -> Option<[f32; 3]> {
    // Hue anchors are defined in linear sRGB, independently of the working primaries.
    let selection = mat3_mul_vec3(&LIN_REC2020_TO_LIN_SRGB, pixel);
    let value = selection[0].max(selection[1]).max(selection[2]);
    let chroma = value - selection[0].min(selection[1]).min(selection[2]);
    (value > 1e-6 && chroma / value >= MIN_SAT).then_some(selection)
}

#[derive(Clone, Copy)]
pub(crate) struct HueBand {
    pub(crate) amount: f32,
    pub(crate) center: f32,
    pub(crate) half_width: f32,
}

/// The hue arcs (linear-sRGB HSL turns) the 0..100 Purple and Green Hue
/// controls span: blue to pink, yellow to cyan. Native anchors, not a
/// calibration to another tool's scale; the panel paints the same arcs.
pub(crate) const PURPLE_ARC: [f32; 2] = [190.0 / 360.0, 350.0 / 360.0];
pub(crate) const GREEN_ARC: [f32; 2] = [40.0 / 360.0, 200.0 / 360.0];
/// The two Hue ends stay at least 10 apart.
const MIN_SPAN: f32 = 10.0;

/// Band resolution shared by CPU and GPU: the two Hue ends
/// are the band's edges on the arc.
pub(crate) fn hue_bands(defringe: &DefringeSettings) -> (Option<HueBand>, Option<HueBand>) {
    let band = |amount: f32, low: f32, high: f32, [start, end]: [f32; 2]| {
        let low = low.min(high).clamp(0.0, 100.0 - MIN_SPAN);
        let high = high.max(low + MIN_SPAN).min(100.0);
        let hue = |value: f32| start + (end - start) * value / 100.0;
        HueBand {
            amount: (amount / 100.0).clamp(0.0, 1.0),
            center: (hue(low) + hue(high)) * 0.5,
            half_width: (hue(high) - hue(low)) * 0.5,
        }
    };
    let purple = (defringe.enable_purple && defringe.purple_amount > 0.0).then(|| {
        band(
            defringe.purple_amount,
            defringe.purple_hue_low,
            defringe.purple_hue_high,
            PURPLE_ARC,
        )
    });
    let green = (defringe.enable_green && defringe.green_amount > 0.0).then(|| {
        band(
            defringe.green_amount,
            defringe.green_hue_low,
            defringe.green_hue_high,
            GREEN_ARC,
        )
    });
    (purple, green)
}

/// The `defringe` row: automatic fringe removal when `automatic`, and the
/// manual Purple / Green bands, in one edge-gated pass. Local mask Defringe
/// keeps [`apply_scaled`].
pub fn apply_row(
    image: &mut LinearImage,
    defringe: &DefringeSettings,
    automatic: bool,
    scale: DetailScale,
) {
    auto::apply_scaled(image, scale, &auto::Bands::of(automatic, defringe));
}

/// Automatic fringe removal has its own switch, apart from lateral CA, and
/// runs on camera renders only: the inversion of a film negative turns the
/// lens fringes it looks for into their complements.
pub(crate) fn auto_enabled(adj: &redlnx_common::DevelopSettings) -> bool {
    !crate::op_table::CHROMATIC_ABERRATION_DISABLED
        && !adj.rendered_source
        && crate::operators::basic::film_negative::is_identity(&adj.film_negative)
        && adj.lens_corrections.defringe.automatic
}

pub(crate) fn is_active(defringe: &DefringeSettings) -> bool {
    let (purple, green) = hue_bands(defringe);
    purple.is_some() || green.is_some()
}

fn band_weight(hue: f32, band: HueBand) -> f32 {
    let d = (hue - band.center)
        .rem_euclid(1.0)
        .min((band.center - hue).rem_euclid(1.0));
    if d >= band.half_width {
        return 0.0;
    }
    let t = ((d / band.half_width - BAND_CORE) / (1.0 - BAND_CORE)).max(0.0);
    (t * std::f32::consts::FRAC_PI_2).cos().powi(2)
}
