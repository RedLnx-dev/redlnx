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

//! The equalizer of the Perceptual colour mode: eight evenly spaced bands
//! with values of their own, in their own units.

use serde::{Deserialize, Serialize};

/// One band: Hue in degrees (-180 to +180), Saturation and Brightness in
/// percent (-100 to +100).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HslPerceptualBand {
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
}

/// Bands every 45 degrees of hue, red to magenta. Zero everywhere is the
/// identity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HslPerceptual {
    pub red: HslPerceptualBand,
    pub orange: HslPerceptualBand,
    pub yellow: HslPerceptualBand,
    pub green: HslPerceptualBand,
    pub cyan: HslPerceptualBand,
    pub blue: HslPerceptualBand,
    pub lavender: HslPerceptualBand,
    pub magenta: HslPerceptualBand,
}

impl HslPerceptual {
    pub fn bands(&self) -> [&HslPerceptualBand; 8] {
        [
            &self.red,
            &self.orange,
            &self.yellow,
            &self.green,
            &self.cyan,
            &self.blue,
            &self.lavender,
            &self.magenta,
        ]
    }

    pub fn bands_mut(&mut self) -> [&mut HslPerceptualBand; 8] {
        [
            &mut self.red,
            &mut self.orange,
            &mut self.yellow,
            &mut self.green,
            &mut self.cyan,
            &mut self.blue,
            &mut self.lavender,
            &mut self.magenta,
        ]
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }
}
