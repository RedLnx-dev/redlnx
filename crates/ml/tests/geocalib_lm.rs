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

use redlnx_ml::{PerspectiveFields, geocalib::lm};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Reference {
    name: String,
    width: usize,
    height: usize,
    prior_focal: Option<f64>,
    roll_degrees: f64,
    pitch_degrees: f64,
    focal_pixels: f64,
}

fn read_field(root: &Path, name: &str, field: &str) -> Vec<f32> {
    std::fs::read(root.join(format!("{name}-{field}.f32le")))
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

#[test]
#[ignore = "requires the five PyTorch fields in REDLNX_GEOCALIB_LM_FIXTURES"]
fn geocalib_lm_python_parity() {
    let root = std::env::var_os("REDLNX_GEOCALIB_LM_FIXTURES").expect("fixture directory");
    let root = Path::new(&root);
    let cases: Vec<Reference> =
        serde_json::from_slice(&std::fs::read(root.join("references.json")).unwrap()).unwrap();
    assert_eq!(cases.len(), 5);
    for case in cases {
        let up = read_field(root, &case.name, "up_field");
        let pixels = case.width * case.height;
        let fields = PerspectiveFields {
            width: case.width,
            height: case.height,
            up: (0..pixels).map(|i| [up[i], up[pixels + i]]).collect(),
            up_confidence: read_field(root, &case.name, "up_confidence"),
            latitude: read_field(root, &case.name, "latitude_field"),
            latitude_confidence: read_field(root, &case.name, "latitude_confidence"),
        };
        let fit = lm::solve(&fields, case.prior_focal).expect("LM must converge");
        let roll = (fit.roll_degrees - case.roll_degrees).abs();
        let pitch = (fit.pitch_degrees - case.pitch_degrees).abs();
        let focal = (fit.focal_pixels / case.focal_pixels - 1.0).abs();
        println!(
            "{}: roll_delta={roll:.6} pitch_delta={pitch:.6} focal_relative={focal:.6} iterations={}",
            case.name, fit.iterations
        );
        assert!(roll <= 0.05, "{}: roll error {roll}", case.name);
        assert!(pitch <= 0.05, "{}: pitch error {pitch}", case.name);
        assert!(focal <= 0.01, "{}: focal relative error {focal}", case.name);
    }
}
