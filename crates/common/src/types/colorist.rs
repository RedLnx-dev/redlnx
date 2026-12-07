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

//! The Colorist colour mode: six colours moved in scene-linear, with a global
//! saturation, Depth and a skin control.

use serde::{Deserialize, Serialize};

/// Width of each colour's reach at which the six colours are the plain
/// tetrahedral map: neighbouring colours sit 60 degrees apart.
pub const COLORIST_DEFAULT_RANGE_DEG: f32 = 60.0;

/// The move of one of the six colours.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColoristColour {
    /// Turn toward the next colour round the hexagon, degrees.
    pub hue: f32,
    /// Distance from the colour's own luminance, percent (-100 to +100).
    pub saturation: f32,
    /// Light taken away toward black, percent; negative lightens.
    pub density: f32,
    /// Half-width of the hue reach, degrees.
    pub range: f32,
}

impl Default for ColoristColour {
    fn default() -> Self {
        Self {
            hue: 0.0,
            saturation: 0.0,
            density: 0.0,
            range: COLORIST_DEFAULT_RANGE_DEG,
        }
    }
}

impl ColoristColour {
    /// No move, whatever its range.
    pub fn is_still(&self) -> bool {
        self.hue == 0.0 && self.saturation == 0.0 && self.density == 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ColoristSettings {
    pub red: ColoristColour,
    pub yellow: ColoristColour,
    pub green: ColoristColour,
    pub cyan: ColoristColour,
    pub blue: ColoristColour,
    pub magenta: ColoristColour,
    /// Saturation of every colour about its own luminance, percent.
    pub saturation: f32,
    /// Darkening of dense colours, greys untouched, percent (0 to 100).
    pub depth: f32,
    /// Skin by colour alone, percent: positive keeps skin out of the effect,
    /// negative keeps the effect to skin, zero is off.
    pub skin: f32,
}

impl ColoristSettings {
    /// The colours in hue order R, Y, G, C, B, M.
    pub fn colours(&self) -> [&ColoristColour; 6] {
        [
            &self.red,
            &self.yellow,
            &self.green,
            &self.cyan,
            &self.blue,
            &self.magenta,
        ]
    }

    pub fn colours_mut(&mut self) -> [&mut ColoristColour; 6] {
        [
            &mut self.red,
            &mut self.yellow,
            &mut self.green,
            &mut self.cyan,
            &mut self.blue,
            &mut self.magenta,
        ]
    }

    /// Moves no pixel: ranges and the skin control only shape a move.
    pub fn is_identity(&self) -> bool {
        self.colours().iter().all(|colour| colour.is_still())
            && self.saturation == 0.0
            && self.depth == 0.0
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
