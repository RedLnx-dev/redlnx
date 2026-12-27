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
use redlnx_common::{EmbeddedLensCorrection, LensSpline};

#[test]
fn provenance_tracks_spatial_changes_and_preserves_color_edits() {
    let source = "blake3:source-content";
    let mut lens = LensCorrections::default();
    let negative = FilmNegativeSettings::default();
    let original = geometry_key(source, &lens, &negative, None);
    lens.vignetting_amount = 0.0;
    lens.manual.vignette_amount = 50.0;
    lens.defringe.purple_amount = 30.0;
    assert_eq!(geometry_key(source, &lens, &negative, None), original);
    lens.manual.distortion = 10.0;
    assert_ne!(geometry_key(source, &lens, &negative, None), original);
    lens.manual.distortion = 0.0;
    let curve = LensSpline::new(&[0.0, 1.0], &[1.0, 1.1]).unwrap();
    let resolved = ResolvedLensCorrection {
        embedded: Some(EmbeddedLensCorrection {
            distortion: Some(curve),
            ..Default::default()
        }),
        ..Default::default()
    };
    let embedded = geometry_key(source, &lens, &negative, Some(&resolved));
    assert_ne!(embedded, original);
    let mut same = resolved;
    same.embedded
        .as_mut()
        .unwrap()
        .distortion
        .as_mut()
        .unwrap()
        .values[15] = 9.0;
    assert_eq!(
        geometry_key(source, &lens, &negative, Some(&same)),
        embedded
    );
    same.embedded
        .as_mut()
        .unwrap()
        .distortion
        .as_mut()
        .unwrap()
        .values[1] = 1.2;
    assert_ne!(
        geometry_key(source, &lens, &negative, Some(&same)),
        embedded
    );
    assert_ne!(
        geometry_key("blake3:other-source", &lens, &negative, None),
        original
    );
}
