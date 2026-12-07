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

use super::*;
use crate::operators::lut3d::Lut3D;
use std::sync::Arc;

const WIDE: [OutputProfile; 3] = [
    OutputProfile::AdobeRgb,
    OutputProfile::DisplayP3,
    OutputProfile::Rec2020,
];

fn look(weight: f32) -> Vec<PostLut> {
    vec![PostLut {
        lut: Arc::new(Lut3D::identity(8)),
        weight,
    }]
}

/// An engaged sRGB look pins the transform to sRGB and marks the
/// buffer for the remap. Without the marker the look would be sampled on
/// wide coordinates it was never baked for.
#[test]
fn an_engaged_look_pins_the_transform_to_srgb() {
    for profile in WIDE {
        let target = DisplayTailTarget::resolve(profile, &look(1.0));
        assert_eq!(
            target,
            DisplayTailTarget {
                odt: OutputProfile::Srgb,
                domain: DisplayLinearDomain::SrgbCompatibility,
            },
            "{} kept a wide limit under an sRGB look",
            profile.token()
        );
    }
}

/// The seam remaps once, never twice, and never on a guess. Each of
/// the three answers is a different colour on the encoded file, and the
/// wrong one is silent.
#[test]
fn the_seam_remaps_once_and_refuses_a_mismatch() {
    for profile in [OutputProfile::Srgb, OutputProfile::Rec2020] {
        assert_eq!(
            DisplayLinearDomain::Output(profile).remap_for(profile),
            SeamRemap::Nothing
        );
        assert_eq!(
            DisplayLinearDomain::SrgbCompatibility.remap_for(profile),
            SeamRemap::SrgbToOutput
        );
    }
    assert_eq!(
        DisplayLinearDomain::Output(OutputProfile::Srgb).remap_for(OutputProfile::Rec2020),
        SeamRemap::Mismatch {
            carried: OutputProfile::Srgb
        }
    );
    assert_eq!(
        DisplayLinearDomain::Output(OutputProfile::Rec2020).remap_for(OutputProfile::DisplayP3),
        SeamRemap::Mismatch {
            carried: OutputProfile::Rec2020
        }
    );
}
