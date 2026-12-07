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

//! Crop rectangle encoding — the single source for both writer paths.
//!
//! `crs:HasCrop` is the flag readers use to decide whether the rect is live.
//! The four `crs:Crop*` values are emitted only while the crop is on and are
//! never cleared, so a reset leaves the rect inert instead of erasing framing
//! the document may still need. `crs:CropAngle` carries
//! `crop.angle` with the opposite sign (the parser's inverse); the
//! straighten is a different field (`crs:StraightenAngle`).

use super::format::*;
use redlnx_common::DevelopSettings;

pub(crate) fn crop_attr_pairs(adj: &DevelopSettings) -> Vec<(&'static str, String)> {
    let crop = &adj.transform.crop;
    let mut pairs = vec![("crs:HasCrop", bool_to_xmp_word(crop.enabled))];
    if crop.enabled {
        pairs.push(("crs:CropLeft", format!("{:.6}", crop.left)));
        pairs.push(("crs:CropTop", format!("{:.6}", crop.top)));
        pairs.push(("crs:CropRight", format!("{:.6}", crop.right)));
        pairs.push(("crs:CropBottom", format!("{:.6}", crop.bottom)));
        pairs.push(("crs:CropAngle", format!("{:.2}", -crop.angle)));
    }
    pairs
}
