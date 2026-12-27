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

//! The inversion of a photographed film negative.

use serde::{Deserialize, Serialize};

/// What the negative is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FilmNegativeStock {
    /// Three dye layers on an orange base: one exponent per channel.
    #[default]
    Color,
    /// Silver: one exponent, and the picture comes out neutral.
    BlackAndWhite,
}

/// Inversion of a photographed or scanned film negative, persisted via
/// `redlnx:FilmNegative`: the levels of a film scanner, per channel, on the
/// density above the clear film. It runs on linear light ahead of the white
/// balance and prints a scene-linear positive.
///
/// Every number the render needs is stored: Auto measures the frame once and
/// writes them here, so preview, export and a paste on the rest of the roll
/// agree.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmNegativeSettings {
    pub enabled: bool,
    pub stock: FilmNegativeStock,
    /// The black point: colour of the clear film, in the linear working space
    /// the inversion runs in. Zeros until measured: the inversion then leaves
    /// the photo as it is.
    pub base: [f32; 3],
    /// The white point: density above `base` that prints white, per channel.
    /// Zeros until measured, as `base`. Silver film reads the green one.
    pub white: [f32; 3],
    /// The midtone (0..1): where scene grey falls between the two.
    pub grey: f32,
}

impl Default for FilmNegativeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            stock: FilmNegativeStock::Color,
            base: [0.0; 3],
            white: [0.0; 3],
            grey: 0.5,
        }
    }
}
