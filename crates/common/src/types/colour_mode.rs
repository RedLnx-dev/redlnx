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

//! Which colour panels the editor shows for a photo.

use serde::{Deserialize, Serialize};

/// The colour mode of a photo picks the panels the editor shows: Classic
/// (`hsl` and `calibration`), Perceptual (`hsl_perceptual` and `calibration`)
/// or Colorist (`colorist`). Every mode's values are stored and rendered
/// whatever the mode, so the render never reads it and switching it never
/// changes a pixel. Classic is the type default: a develop stored or imported
/// without the field is Classic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColourMode {
    #[default]
    Classic,
    Perceptual,
    Colorist,
}

impl ColourMode {
    pub fn is_classic(&self) -> bool {
        *self == Self::Classic
    }

    /// The `redlnx:ColourMode` token.
    pub fn token(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Perceptual => "Perceptual",
            Self::Colorist => "Colorist",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim() {
            "Classic" => Some(Self::Classic),
            "Perceptual" => Some(Self::Perceptual),
            "Colorist" => Some(Self::Colorist),
            _ => None,
        }
    }
}
