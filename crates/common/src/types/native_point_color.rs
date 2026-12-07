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

use serde::{Deserialize, Serialize};

/// A RedLnx-native local Point Color sample.
///
/// `sample_rgb` is the picked pixel in scene-linear Rec.2020 at the immutable
/// pre-mask seam. Kept apart from the imported `crs:` Point Color payload,
/// which stays opaque for a lossless round-trip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativePointColorSample {
    /// Stable UI identity. It has no effect on rendering.
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Scene-linear Rec.2020 RGB sampled before any local mask adjustment.
    pub sample_rgb: [f32; 3],
    /// Display-referred sRGB bytes retained only for the editor swatch.
    #[serde(default)]
    pub display_srgb: [u8; 3],
    /// Hue rotation in degrees, clamped to `[-180, 180]`.
    #[serde(default)]
    pub hue: f32,
    /// Chroma multiplier, clamped to `[0, 2]`.
    #[serde(default = "default_one")]
    pub saturation: f32,
    /// Linear-light gain, clamped to `[0, 2]` and represented in Oklab by its
    /// signed-cube-root scale.
    #[serde(default = "default_one")]
    pub brightness: f32,
    /// Contracts or expands the selected colour cloud, `[-100, 100]`.
    #[serde(default)]
    pub variance: f32,
    /// Contracts or expands the cloud on one axis alone, `[-100, 100]`, after
    /// `variance`: blotches even out in hue and chroma while lightness keeps
    /// the texture.
    #[serde(default)]
    pub hue_variance: f32,
    #[serde(default)]
    pub chroma_variance: f32,
    #[serde(default)]
    pub lightness_variance: f32,
    /// Base Oklab colour-distance range, `[0, 100]`.
    #[serde(default = "default_range")]
    pub range: f32,
    /// Existing RedLnx skin-uniformity correction inside this colour sample.
    #[serde(default)]
    pub skin_tone: f32,
    /// The selection's shape on each axis. Without bars the selection is the
    /// original Oklab sphere, so a sample made before them renders unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<PointColorBars>,
}

/// Selection bars, each `[lower_none, lower_full, upper_full, upper_none]` as
/// offsets from the picked colour at Range 50: hue in degrees, chroma and
/// lightness in Oklab units. Full membership between the two `full` points,
/// none beyond the `none` points, a smooth step in between. Range scales the
/// offsets, so re-picking the colour keeps the shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointColorBars {
    pub hue: [f32; 4],
    pub chroma: [f32; 4],
    pub lightness: [f32; 4],
}

impl PointColorBars {
    /// The bars a fresh pick starts with, for a colour of Oklab chroma
    /// `chroma`: narrow in hue, wide in chroma and lightness, as measured on
    /// default `crs:` Point Color selections.
    pub fn for_chroma(chroma: f32) -> Self {
        let full = (0.3 * chroma).max(0.015);
        let none = (0.9 * chroma).max(0.04);
        Self {
            hue: [-40.0, -12.0, 12.0, 40.0],
            chroma: [-none, -full, full, none],
            lightness: [-0.45, -0.15, 0.15, 0.45],
        }
    }
}

impl Default for NativePointColorSample {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: true,
            sample_rgb: [0.0; 3],
            display_srgb: [0; 3],
            hue: 0.0,
            saturation: 1.0,
            brightness: 1.0,
            variance: 0.0,
            hue_variance: 0.0,
            chroma_variance: 0.0,
            lightness_variance: 0.0,
            range: default_range(),
            skin_tone: 0.0,
            bars: None,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_one() -> f32 {
    1.0
}

const fn default_range() -> f32 {
    50.0
}
