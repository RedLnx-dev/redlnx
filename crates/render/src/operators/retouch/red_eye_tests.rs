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

fn working(srgb_encoded: [f32; 3]) -> [f32; 3] {
    let linear = srgb_encoded.map(srgb_decode);
    let to_rec2020 = crate::color::inv3(&LIN_REC2020_TO_LIN_SRGB).expect("invertible");
    mat3_mul_vec3(&to_rec2020, linear)
}

#[test]
fn red_pupils_neutralize_while_catchlight_skin_iris_and_neutral_eyes_stay_exact() {
    let to_rec2020 = crate::color::inv3(&LIN_REC2020_TO_LIN_SRGB).expect("invertible");
    for (row, expected) in to_rec2020.iter().zip(SRGB_RED_IN_REC2020) {
        assert!((row[0] - expected).abs() < 1.0e-6);
    }
    for (label, encoded) in [
        ("catchlight", [0.97, 0.96, 0.95]),
        ("overexposed catchlight", [1.4, 1.35, 1.3]),
        ("skin", [0.88, 0.67, 0.55]),
        ("sunburnt skin", [0.8, 0.45, 0.35]),
        ("brown iris", [0.45, 0.3, 0.2]),
        ("blue iris", [0.3, 0.4, 0.6]),
        ("already neutral pupil", [0.08, 0.08, 0.09]),
    ] {
        let pixel = working(encoded);
        assert_eq!(correct(pixel), pixel, "{label}");
    }
    for (label, encoded) in [
        ("flash pupil", [0.85, 0.18, 0.16]),
        ("dim pupil", [0.3, 0.05, 0.05]),
        ("saturated HDR pupil", [1.3, 0.35, 0.3]),
    ] {
        let pixel = working(encoded);
        let out = mat3_mul_vec3(&LIN_REC2020_TO_LIN_SRGB, correct(pixel)).map(encode);
        let expected = (encoded[1] + BLUE_FACTOR * encoded[2]) / (2.0 * RED_FACTOR);
        assert!((out[0] - expected).abs() < 2.0e-4, "{label}: {out:?}");
        assert!((out[1] - encoded[1]).abs() < 2.0e-4 && (out[2] - encoded[2]).abs() < 2.0e-4);
    }
}
