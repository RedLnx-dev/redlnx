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
fn replacing_effective_profile_matrix_does_not_move_capture_wb_anchor() {
    let embedded = [
        [1.1466619, 0.40473044, -0.07106755, 0.0],
        [0.4138752, 1.0101198, -0.40869159, 0.0],
        [-0.00836267, -0.15283085, 1.7743125, 0.0],
    ];
    let wb = [1.6201172, 1.0, 2.1835938, f32::NAN];
    let mut frame =
        RawLinearFrame::new_synthetic_for_test(1, 1, vec![0.25; 3], embedded, wb, "Canon");
    frame.capture_white = super::super::CaptureWhite::from_cam_to_xyz(&embedded, &wb);
    let capture_anchor = frame.as_shot_neutral();
    let capture_white = frame.capture_white();
    assert!(
        capture_white.is_some(),
        "native capture white must be populated"
    );

    frame.cam_to_xyz = [
        [0.7511933, 0.2848, 0.4712175, 0.0],
        [0.4183133, 0.6732, 0.1498336, 0.0],
        [0.1748097, 0.0007, 1.564407, 0.0],
    ];
    let profile_derived =
        super::super::wb_color::compute_camera_neutral_estimate(&wb, &frame.cam_to_xyz);

    assert_eq!(frame.as_shot_neutral(), capture_anchor);
    assert_eq!(frame.capture_white(), capture_white);
    assert!(
        capture_anchor.0.abs_diff(profile_derived.0) > 500,
        "test fixture must distinguish the capture anchor from D50"
    );
}
