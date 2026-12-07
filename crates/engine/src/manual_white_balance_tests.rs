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
use redlnx_render::color::{inv3, mat3_mul_vec3};

fn capture() -> Option<redlnx_core::CaptureWhite> {
    redlnx_core::RawLinearFrame::new_synthetic_cfa_for_test(
        2,
        2,
        "RGGB",
        vec![0.2; 4],
        [
            [0.45, 0.36, 0.18, 0.0],
            [0.22, 0.71, 0.07, 0.0],
            [0.02, 0.11, 0.95, 0.0],
        ],
        [1.9, 1.0, 1.6, f32::NAN],
        "Test",
    )
    .capture_white()
}

#[test]
fn picker_roundtrip_neutralizes_after_optional_seam_and_process_guard() {
    for pv in [ProcessVersion::V2010, ProcessVersion::V2012] {
        for seam in [SeamVersion::V0Identity, SeamVersion::V1Calibrated] {
            for (k, tint) in [(3200, -30), (5800, 25), (11000, 60)] {
                for native in [None, capture()] {
                    let anchor = (5600.0, -8.0);
                    let matrix = white_balance::resolve_matrix_with_white(
                        k, tint, anchor.0, anchor.1, native,
                    )
                    .unwrap();
                    let sample = mat3_mul_vec3(&inv3(&matrix).unwrap(), [0.3; 3]);
                    let mut adj = DevelopSettings::default();
                    adj.calibration.process_version = pv;
                    let original = adj.clone();
                    let solution =
                        fit_with_white(sample, anchor.0, anchor.1, native, &adj, seam).unwrap();
                    adj.temperature = solution.temperature;
                    adj.tint = solution.tint;
                    let (render, _) = translate_for_render(&adj, seam);
                    assert!(
                        (render.temperature - k).abs() <= 3,
                        "{pv:?}/{seam:?}: expected {k}/{tint}, got {}/{}",
                        render.temperature,
                        render.tint
                    );
                    assert!((render.tint - tint).abs() <= 1);
                    assert!(solution.neutral_residual < 0.02);
                    assert_eq!(original.temperature, 0);
                }
            }
        }
    }
}
