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
fn retouch_source_fields_are_backward_compatible_and_reject_non_finite_quads() {
    let legacy = r#"{"id":"a","enabled":true,"center":{"x":0.5,"y":0.5},"source_point":{"x":0.6,"y":0.5},"radius":0.03,"feather":0.5,"opacity":1.0,"mode":"heal"}"#;
    let parsed: RetouchSpot = serde_json::from_str(legacy).expect("legacy spot");
    assert_eq!(parsed.source_mode, RetouchSourceMode::Independent);
    assert_eq!(parsed.source_quad, None);

    let mut spot = RetouchSpot {
        source_mode: RetouchSourceMode::Perspective,
        source_quad: Some([
            RetouchPoint { x: 0.1, y: 0.1 },
            RetouchPoint { x: 0.2, y: 0.1 },
            RetouchPoint { x: 0.2, y: 0.2 },
            RetouchPoint {
                x: f32::NAN,
                y: 0.2,
            },
        ]),
        ..Default::default()
    }
    .sanitized();
    assert_eq!(spot.source_quad, None);
    spot.source_mode = RetouchSourceMode::Independent;
    assert!(
        serde_json::to_string(&spot)
            .expect("serialize")
            .contains("\"source_mode\":\"independent\"")
    );
}
