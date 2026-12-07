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
fn capture_white_reads_and_rebalances_like_the_dng_sdk() {
    // Oracle: a denoised DNG of a Sony A7 II whose
    // reference As Shot reads 3000 K / +13. Its ColorMatrix1/2 (StdA, D65)
    // times its CameraCalibration diag(0.9854, 1, 0.9681), and its
    // AsShotNeutral.
    let calibrated = |m: [f32; 9]| -> Vec<f32> {
        (0..9)
            .map(|i| m[i] * [0.9854, 1.0, 0.9681][i / 3])
            .collect()
    };
    let mut pair = HashMap::new();
    pair.insert(
        Illuminant::A,
        calibrated([
            0.7491, -0.3027, 0.0351, -0.4231, 1.1579, 0.3031, -0.0818, 0.1721, 0.7466,
        ]),
    );
    pair.insert(
        Illuminant::D65,
        calibrated([
            0.5271, -0.0712, -0.0347, -0.6153, 1.3653, 0.2763, -0.1601, 0.2366, 0.7242,
        ]),
    );
    let wb = [1.0 / 0.608076, 1.0, 1.0 / 0.396899, f32::NAN];
    let capture = CaptureWhite::from_color_matrices(&pair, &HashMap::new(), &wb).unwrap();
    let (kelvin, tint) = capture.temperature_tint();
    assert!(
        (kelvin - 3000.0).abs() < 25.0 && (tint - 13.0).abs() < 0.5,
        "{kelvin} / {tint}"
    );

    // Rebalancing to the capture's own white is the identity, and a surface
    // the camera sees as the neutral of another white comes out on D50.
    let near = |a: Mat3, b: Mat3| {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(x, y)| (x - y).abs() < 1e-5)
    };
    let own = capture
        .rebalance_d50(capture.white_xy())
        .unwrap()
        .map(|r| r.map(f64::from));
    assert!(near(
        own,
        std::array::from_fn(|r| std::array::from_fn(|c| f64::from(r == c)))
    ));
    let decoded = capture.camera_to_pcs(capture.white_xy()).unwrap();
    for (k, t) in [(2800.0, -20.0), (5500.0, 10.0), (9000.0, 35.0)] {
        let xy = super::super::dng_temperature::temperature_tint_to_xy(k, t);
        let neutral = apply(&capture.matrix_at(xy), xy_to_xyz(xy).unwrap());
        let surface = apply(&decoded, neutral).map(|v| v as f32);
        let out = apply(
            &capture.rebalance_d50(xy).unwrap().map(|r| r.map(f64::from)),
            surface.map(f64::from),
        );
        let pcs = xy_to_xyz(PCS_WHITE_XY).unwrap();
        assert!(
            (0..3).all(|i| (out[i] / out[1] - pcs[i]).abs() < 1e-4),
            "{k}/{t}: {out:?}"
        );
        // The eyedropper solve names that white back.
        let back = capture.white_neutralizing(surface).unwrap();
        assert!((back.0 - xy.0).abs() < 1e-5 && (back.1 - xy.1).abs() < 1e-5);
    }
}
