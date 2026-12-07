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

#[test]
fn unpad_crops_content_and_clamps() {
    let mut values = vec![0.5f32; INPUT_SIZE * INPUT_SIZE];
    let content = ContentRect {
        side: INPUT_SIZE,
        pad_x: 0,
        pad_y: 256,
        width: 1024,
        height: 512,
    };
    // FP16 drift outside 0..1 must clamp.
    values[256 * INPUT_SIZE] = 1.25;
    values[257 * INPUT_SIZE] = -0.25;
    values[258 * INPUT_SIZE] = f32::NAN;
    let map = unpad_output(&values, content);
    assert_eq!((map.width, map.height), (1024, 512));
    assert_eq!(map.weights.len(), 1024 * 512);
    assert_eq!(map.weights[0], 1.0);
    assert_eq!(map.weights[1024], 0.0);
    assert_eq!(map.weights[1], 0.5);
    assert!(map.weights[2 * 1024].is_nan());
}
