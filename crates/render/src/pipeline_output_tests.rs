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
use crate::color::OutputProfile;

/// The default sRGB OutputProfile must quantize byte-identically to the
/// `to_srgb_*` u8/u16 quantizers.
#[test]
fn srgb_output_profile_is_byte_identical() {
    let pixels = vec![
        [0.4, 0.25, 0.1],
        [1.4, 0.5, 0.3],
        [-0.1, 0.8, 1.2],
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.62, 0.30, 0.15],
    ];
    let mut a = LinearImage {
        width: pixels.len() as u32,
        height: 1,
        pixels,
    };
    to_srgb_output(&mut a);
    assert_eq!(
        to_srgb_u8(&a).into_raw(),
        to_output_u8(&a, OutputProfile::Srgb).into_raw(),
        "u8 quantizer drifted"
    );
    assert_eq!(
        to_srgb_u16(&a).into_raw(),
        to_output_u16(&a, OutputProfile::Srgb).into_raw(),
        "u16 quantizer drifted"
    );
}
