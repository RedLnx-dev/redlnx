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

use super::adapt_cam_to_xyz_to_d50;

/// Same fixture style as `as_shot_neutral_tests::cam_to_xyz`.
fn cam_to_xyz() -> [[f32; 4]; 3] {
    [
        [0.45, 0.36, 0.18, 0.0],
        [0.22, 0.71, 0.07, 0.0],
        [0.02, 0.11, 0.95, 0.0],
    ]
}

fn wb() -> [f32; 4] {
    [2.0, 1.0, 1.7, f32::NAN]
}

#[test]
fn adapted_matrix_maps_capture_neutral_to_d50() {
    let m = cam_to_xyz();
    let adapted = adapt_cam_to_xyz_to_d50(m, &wb());
    let capture_neutral = [1.0 / wb()[0], 1.0, 1.0 / wb()[2], 0.0];
    let mut xyz = [0.0_f32; 3];
    for (i, out) in xyz.iter_mut().enumerate() {
        *out = (0..4).map(|j| adapted[i][j] * capture_neutral[j]).sum();
    }
    let expected_d50 = [0.9643_f32, 1.0, 0.8251];
    for (actual, expected) in xyz.into_iter().zip(expected_d50) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "got {actual}, want {expected}"
        );
    }
}
