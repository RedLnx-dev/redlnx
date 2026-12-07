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

//! Camera calibration types: primary hue/saturation and shadow tint.

use serde::{Deserialize, Serialize};

/// Camera calibration settings for color adjustments.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraCalibration {
    /// Primary color adjustments for red, green, and blue.
    pub primaries: PrimaryAdjustments,
    /// Shadow tint adjustment.
    pub shadows: ShadowsTint,
    /// Red primary hue adjustment (-100 to +100).
    pub red_hue: f32,
    /// Red primary saturation adjustment (-100 to +100).
    pub red_saturation: f32,
    /// Green primary hue adjustment (-100 to +100).
    pub green_hue: f32,
    /// Green primary saturation adjustment (-100 to +100).
    pub green_saturation: f32,
    /// Blue primary hue adjustment (-100 to +100).
    pub blue_hue: f32,
    /// Blue primary saturation adjustment (-100 to +100).
    pub blue_saturation: f32,
    /// Process version for compatibility.
    pub process_version: ProcessVersion,
}

impl Default for CameraCalibration {
    fn default() -> Self {
        Self {
            primaries: PrimaryAdjustments::default(),
            shadows: ShadowsTint::default(),
            red_hue: 0.0,
            red_saturation: 0.0,
            green_hue: 0.0,
            green_saturation: 0.0,
            blue_hue: 0.0,
            blue_saturation: 0.0,
            process_version: ProcessVersion::V6,
        }
    }
}

/// Primary color adjustments for red, green, and blue channels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrimaryAdjustments {
    /// Red hue shift (-100 to +100).
    /// Shifts red toward orange (positive) or magenta (negative).
    pub red_hue: f32,
    /// Red saturation (-100 to +100).
    pub red_saturation: f32,
    /// Green hue shift (-100 to +100).
    /// Shifts green toward yellow (positive) or aqua (negative).
    pub green_hue: f32,
    /// Green saturation (-100 to +100).
    pub green_saturation: f32,
    /// Blue hue shift (-100 to +100).
    /// Shifts blue toward purple (positive) or cyan (negative).
    pub blue_hue: f32,
    /// Blue saturation (-100 to +100).
    pub blue_saturation: f32,
}

impl Default for PrimaryAdjustments {
    fn default() -> Self {
        Self {
            red_hue: 0.0,
            red_saturation: 0.0,
            green_hue: 0.0,
            green_saturation: 0.0,
            blue_hue: 0.0,
            blue_saturation: 0.0,
        }
    }
}

/// Shadow tint adjustment for color cast in shadows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShadowsTint {
    /// Shadow tint amount (-100 to +100).
    /// Negative adds green, positive adds magenta.
    pub tint: f32,
    /// Shadow tint hue angle (0-360 degrees).
    pub hue: f32,
    /// Shadow tint saturation (0-100).
    pub saturation: f32,
}

impl Default for ShadowsTint {
    fn default() -> Self {
        Self {
            tint: 0.0,
            hue: 0.0,
            saturation: 20.0,
        }
    }
}

/// Process version for compatibility with different raw processors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessVersion {
    /// Legacy process version 2010.
    V2010,
    /// Process version 2012.
    V2012,
    /// Process version 2017.
    V2017,
    /// Process version 6 (current).
    V6,
    /// Process version 7.
    V7,
}

/// Color matrix for camera calibration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorMatrix {
    /// 3x3 color matrix values for RGB to XYZ or RGB to RGB transformation.
    pub matrix: [[f32; 3]; 3],
    /// White balance multipliers.
    pub white_balance: [f32; 3],
}

impl Default for ColorMatrix {
    fn default() -> Self {
        Self {
            matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            white_balance: [1.0, 1.0, 1.0],
        }
    }
}
