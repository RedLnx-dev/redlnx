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
// Colorist: six colours moved in scene-linear ACES AP1, as colourists grade,
// on top of the camera calibration. The working pixel, linear Rec.2020, goes
// to AP1 (Bradford, so the working white is AP1's grey axis); each of AP1's
// primaries and secondaries (R, Y, G, C, B, M) moves its cube vertex (hue,
// saturation, density) over a hue sector of its own width; black and white
// stay. At the default width the map is tetrahedral interpolation of the
// moved vertices: one matrix per sextant, so greys stay grey, the result
// scales with exposure and a mix of two colours of one sextant stays the same
// mix. One saturation matrix for every colour follows, about the Rec.2020
// luminance read in AP1, and the pixel goes back to Rec.2020. Depth and the
// skin weight read the Oklab colour of the incoming Rec.2020 pixel, and the
// move ends at the AP1 bound. Every term but the skin's lightness ceiling
// scales with the pixel, so the tool gives the same picture before or after
// Exposure; the ceiling reads the luminance after it. The develop renders it
// after the calibration, whatever the colour mode. The GPU twin is
// `apply_colorist` in `gpu/spatial/shaders/colorist.wgsl`.

pub mod colorist_vertices;
mod density;
mod depth;
mod params;
mod range;
mod skin;
mod vertices;

use rayon::prelude::*;
use redlnx_common::ColoristSettings;

pub(crate) use depth::FULL_SATURATION as DEPTH_FULL_SATURATION;
pub(crate) use params::sanitized;
pub(crate) use skin::{
    HUE as SKIN_HUE, LIGHTNESS_CEILING as SKIN_LIGHTNESS_CEILING,
    SATURATION_BAND as SKIN_SATURATION_BAND, keep as skin_keep,
    likelihood_lab as skin_likelihood_lab,
};

/// Bounded skin guard control as a signed fraction in `[-1, 1]`.
pub(crate) fn skin_fraction(percent: f32) -> f32 {
    params::fraction(params::bound(percent, -100.0, 100.0))
}

pub(crate) use vertices::VERTICES as AP1_VERTICES;
pub(crate) use vertices::luminance_weights as ap1_luminance_weights;

use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1, mat3_mul_vec3};
use crate::operators::basic::vibrance_saturation::bound_push_to_ap1;
use crate::pipeline::LinearImage;

/// Moves no pixel, read as the operator reads the settings.
pub fn is_identity(settings: &ColoristSettings) -> bool {
    params::sanitized(settings).is_identity()
}

/// Whether the tool reads the Exposure slider: only the skin control does.
pub fn reads_exposure(settings: &ColoristSettings) -> bool {
    let settings = params::sanitized(settings);
    !settings.is_identity() && settings.skin != 0.0
}

/// The controls resolved for the pixel loop and the GPU uniform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resolved {
    /// Per colour: the vertex displacement in AP1 and the sector half-width.
    pub displacement: [[f32; 3]; 6],
    pub range: [f32; 6],
    /// The factor of the saturation matrix.
    pub saturation: f32,
    pub depth: f32,
    pub skin: f32,
    /// Oklab L, before Exposure, where the skin weight starts to fall and
    /// where it is zero.
    pub skin_ceiling: [f32; 2],
}

/// `exposure_ev` is the Exposure slider, which the tone stage applies later.
pub(crate) fn resolve(settings: &ColoristSettings, exposure_ev: f32) -> Option<Resolved> {
    let settings = params::sanitized(settings);
    if settings.is_identity() {
        return None;
    }
    let colours = settings.colours();
    // Oklab L scales with the cube root of the light.
    let gain = exposure_ev.exp2().cbrt();
    Some(Resolved {
        displacement: std::array::from_fn(|k| {
            let colour = colours[k];
            vertices::displacement(
                k,
                colour.hue,
                params::fraction(colour.saturation),
                params::fraction(colour.density),
            )
        }),
        range: colours.map(|colour| colour.range),
        saturation: 1.0 + params::fraction(settings.saturation),
        depth: params::fraction(settings.depth),
        skin: params::fraction(settings.skin),
        skin_ceiling: skin::LIGHTNESS_CEILING.map(|lightness| lightness / gain),
    })
}

/// One pixel. Mirrored in `apply_colorist` of `shaders/colorist.wgsl`.
pub(crate) fn apply_pixel(c: [f32; 3], resolved: &Resolved) -> [f32; 3] {
    let ap1 = mat3_mul_vec3(&LIN_REC2020_TO_AP1, c);
    let (hue, chroma) = range::hue_chroma(ap1);
    let mut moved = ap1;
    for k in 0..6 {
        let w = range::weight(hue, chroma, 60.0 * k as f32, resolved.range[k]);
        for (channel, step) in moved.iter_mut().zip(resolved.displacement[k]) {
            *channel += w * step;
        }
    }
    let y = vertices::luminance(moved);
    let moved = moved.map(|channel| y + (channel - y) * resolved.saturation);
    let moved = mat3_mul_vec3(&AP1_TO_LIN_REC2020, moved);
    let moved = depth::apply(moved, c, resolved.depth);
    let skin = skin::likelihood(c, resolved.skin_ceiling);
    let keep = skin::keep(resolved.skin, skin);
    let out = std::array::from_fn(|i| c[i] + keep * (moved[i] - c[i]));
    bound_push_to_ap1(c, out)
}

pub fn apply(image: &mut LinearImage, settings: &ColoristSettings, exposure_ev: f32) {
    let Some(resolved) = resolve(settings, exposure_ev) else {
        return;
    };
    image
        .pixels
        .par_iter_mut()
        .for_each(|pixel| *pixel = apply_pixel(*pixel, &resolved));
}
