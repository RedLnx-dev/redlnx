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

use crate::{
    PostLut,
    operators::lut3d::{Lut3D, LutEncoding},
};
use redlnx_common::BleachBypassSettings;
use std::sync::{Arc, OnceLock};

/// A neutral silver layer increases print density while reducing chroma.
/// This display look is independent of camera profiles and their calibrations.
fn cube() -> Arc<Lut3D> {
    static CUBE: OnceLock<Arc<Lut3D>> = OnceLock::new();
    CUBE.get_or_init(|| {
        let mut lut = Lut3D::identity(65);
        lut.encoding = LutEncoding::Srgb;
        lut.title = Some("RedLnx Bleach Bypass".into());
        for px in &mut lut.data {
            let y = px
                .iter()
                .zip(crate::color::REC709_LUMA)
                .map(|(c, w)| c * w)
                .sum::<f32>();
            for c in px {
                let base = y + (*c - y) * 0.65;
                let silver = if y <= 0.5 {
                    2.0 * base * y
                } else {
                    1.0 - 2.0 * (1.0 - base) * (1.0 - y)
                };
                *c = base + (silver - base) * 0.6;
            }
        }
        Arc::new(lut)
    })
    .clone()
}

pub(crate) fn look(settings: &BleachBypassSettings) -> Option<PostLut> {
    (settings.enabled && settings.strength > 0.0).then(|| PostLut {
        lut: cube(),
        weight: super::diffusion::unit(settings.strength),
    })
}
