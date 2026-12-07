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
fn slider_transfer_holds_its_calibration() {
    // The transfer is the calibration: re-inlining `slider / 100.0` at any
    // boundary would silently re-render every existing edit, and no pixel
    // test upstream of the operator would notice.
    assert_eq!(slider_to_amount(0.0), 0.0);
    for (slider, want) in [(50.0, 0.5), (100.0, 1.0), (250.0, 1.0)] {
        assert_eq!(
            slider_to_amount(slider),
            want,
            "the positive side is proportional and clamped at full travel"
        );
    }
    // The negative knots are the measured medians of NEGATIVE_VEIL_TRANSFER;
    // the interpolation must pass through them, not near them.
    for (slider, want) in [
        (-25.0, 0.043),
        (-50.0, 0.126),
        (-75.0, 0.267),
        (-100.0, 0.578),
    ] {
        let got = slider_to_amount(slider);
        assert!(
            (got + want).abs() < 1e-6,
            "negative knot {slider} must reproduce the measured amount {want}, got {got}"
        );
    }
    assert!(
        (slider_to_amount(-250.0) + 0.578).abs() < 1e-6,
        "past full travel the negative side holds its last knot"
    );
    // Strict monotonicity over the whole UI travel: a dip would make the
    // slider run backwards, which the Fritsch-Carlson limiter exists to
    // prevent and which an unlimited spline through these knots would do.
    let mut prev = slider_to_amount(-100.0);
    for s in -99..=100 {
        let got = slider_to_amount(s as f32);
        assert!(
            got > prev,
            "slider {s} must deliver strictly more amount than {}: {prev} -> {got}",
            s - 1
        );
        prev = got;
    }
}
