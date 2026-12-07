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
// The colours the bridge matches, in scene-linear Rec.2020 as the photo holds
// them after Exposure. The fixed set: a hue wheel at five chromas up to dyed
// fabric, near-greys, skin, sky blues, foliage, and LED-like colours just
// inside the AP1 bound. Each chromaticity comes at six luminances from deep
// shadow to highlight, as both equalizers read the luminance after Exposure.
// Chromaticities are set in Oklab at lightness 1, so a hue and a chroma mean
// the same at every level; any outside AP1, the gamut the colour rows work
// in, are left out. When the caller has the photo's own colours, they lead
// and the fixed set counts less.

use std::sync::OnceLock;

use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1, LUMA_B, LUMA_G, LUMA_R, mat3_mul_vec3};
use crate::oklab::oklab_to_linear_rgb;
use crate::operators::colour::colorist::AP1_VERTICES;

/// Luminance levels, in EV from mid grey.
const LEVELS_EV: [f32; 6] = [-4.0, -2.5, -1.0, 0.0, 1.0, 2.5];
const MID_GREY: f32 = 0.18;
/// At most this many of a photo's colours, evenly picked: as many as the fixed
/// set.
pub const PHOTO_SAMPLES: usize = 1500;
/// With a photo's colours the fixed set still counts, at this weight: enough
/// to keep the controls the photo barely sees from running to their ends, too
/// little to pull the photo's own colours off.
const FIXED_WEIGHT_WITH_PHOTO: f32 = 0.3;

/// Which kind of photo colour a sample stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Wheel,
    NearGrey,
    Skin,
    Sky,
    Foliage,
    /// Saturated light sources, just inside the edges of the AP1 cube.
    Bound,
    /// The photo's own colours.
    Photo,
}

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub rgb: [f32; 3],
    pub family: Family,
    /// How much the sample's colour difference counts in the solve.
    pub weight: f32,
}

fn luminance(rgb: [f32; 3]) -> f32 {
    LUMA_R * rgb[0] + LUMA_G * rgb[1] + LUMA_B * rgb[2]
}

/// Oklab hue (degrees) and chroma at lightness 1, as Rec.2020 of unit luminance.
fn oklab_chromaticity(hue: f32, chroma: f32) -> [f32; 3] {
    let (sin, cos) = hue.to_radians().sin_cos();
    let rgb = oklab_to_linear_rgb(1.0, chroma * cos, chroma * sin);
    let y = luminance(rgb);
    rgb.map(|c| c / y)
}

fn wheel(family: Family, hues: &[f32], chromas: &[f32]) -> Vec<(Family, [f32; 3])> {
    hues.iter()
        .flat_map(|&hue| chromas.iter().map(move |&chroma| (hue, chroma)))
        .map(|(hue, chroma)| (family, oklab_chromaticity(hue, chroma)))
        .collect()
}

/// Mixes of neighbouring AP1 vertices, just inside the bound and further in.
fn bound() -> Vec<(Family, [f32; 3])> {
    let mut out = Vec::new();
    for (k, from) in AP1_VERTICES.iter().enumerate() {
        let to = AP1_VERTICES[(k + 1) % 6];
        for t in [0.0, 1.0 / 3.0, 2.0 / 3.0] {
            // Off the bound by a hair: exactly on it, whether a move outward is
            // kept turns on the last bit of the AP1 conversion.
            for lift in [0.01, 0.05] {
                let ap1 = std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t + lift);
                let rgb = mat3_mul_vec3(&AP1_TO_LIN_REC2020, ap1);
                let y = luminance(rgb);
                out.push((Family::Bound, rgb.map(|c| c / y)));
            }
        }
    }
    out
}

fn inside_ap1(rgb: [f32; 3]) -> bool {
    let ap1 = mat3_mul_vec3(&LIN_REC2020_TO_AP1, rgb);
    let top = ap1.iter().fold(0.0_f32, |a, &b| a.max(b));
    ap1.iter().all(|&c| c >= -1e-5 * top)
}

/// The sample set, built once.
pub(super) fn all() -> &'static [Sample] {
    static SAMPLES: OnceLock<Vec<Sample>> = OnceLock::new();
    SAMPLES.get_or_init(|| {
        let every_15: Vec<f32> = (0..24).map(|i| i as f32 * 15.0).collect();
        let every_30: Vec<f32> = (0..12).map(|i| i as f32 * 30.0).collect();
        let mut chromaticities = vec![(Family::NearGrey, [1.0; 3])];
        chromaticities.extend(wheel(
            Family::Wheel,
            &every_15,
            &[0.04, 0.09, 0.15, 0.22, 0.3],
        ));
        chromaticities.extend(wheel(Family::NearGrey, &every_30, &[0.008, 0.02]));
        chromaticities.extend(wheel(
            Family::Skin,
            &[35.0, 42.0, 49.0, 56.0, 63.0],
            &[0.04, 0.07, 0.1, 0.13],
        ));
        chromaticities.extend(wheel(
            Family::Sky,
            &[225.0, 235.0, 245.0, 255.0, 265.0],
            &[0.04, 0.08, 0.12, 0.17],
        ));
        chromaticities.extend(wheel(
            Family::Foliage,
            &[105.0, 115.0, 125.0, 135.0, 145.0],
            &[0.05, 0.09, 0.14],
        ));
        chromaticities.extend(bound());
        chromaticities
            .into_iter()
            .filter(|(_, rgb)| inside_ap1(*rgb))
            .flat_map(|(family, rgb)| {
                LEVELS_EV.iter().map(move |ev| Sample {
                    rgb: rgb.map(|c| c * MID_GREY * ev.exp2()),
                    family,
                    weight: 1.0,
                })
            })
            .collect()
    })
}

/// A photo's colours, as the colour rows read them, then the fixed set at
/// `FIXED_WEIGHT_WITH_PHOTO`. `exposure_gain` brings them to after Exposure,
/// where samples live. Empty when no colour is finite.
pub(super) fn photo(colours: &[[f32; 3]], exposure_gain: f32) -> Vec<Sample> {
    let stride = colours.len().div_ceil(PHOTO_SAMPLES).max(1);
    let mut out: Vec<Sample> = colours
        .iter()
        .step_by(stride)
        .filter(|rgb| rgb.iter().all(|c| c.is_finite()))
        .map(|rgb| Sample {
            rgb: rgb.map(|c| c * exposure_gain),
            family: Family::Photo,
            weight: 1.0,
        })
        .collect();
    if !out.is_empty() {
        out.extend(all().iter().map(|sample| Sample {
            weight: FIXED_WEIGHT_WITH_PHOTO,
            ..*sample
        }));
    }
    out
}
