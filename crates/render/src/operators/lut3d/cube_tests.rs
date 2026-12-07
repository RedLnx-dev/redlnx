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
use crate::operators::lut3d::bake::bake_lut_from_chain;
use crate::operators::lut3d::test_exposure;

#[test]
fn cube_round_trip_is_lossless() {
    let mut lut = bake_lut_from_chain(|img| test_exposure(img, 0.37), 9);
    lut.title = Some("redlnx bake test".into());
    let text = to_cube_string(&lut);
    let back = from_cube_str(&text).expect("parse");
    assert_eq!(lut, back, "cube round-trip changed the LUT");
}

#[test]
fn wrong_sample_count_is_an_error() {
    let src = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n"; // only 2 of 8 rows
    assert!(matches!(
        from_cube_str(src),
        Err(LutError::SampleCount {
            expected: 8,
            got: 2
        })
    ));
}
