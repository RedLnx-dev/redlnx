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

fn repo_model() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/open_closed_eye.onnx")
}

/// The shipped graph and its I/O contract. The graph's softmax has no max
/// subtraction: un-normalized input (a flat 127 crop) overflows it into
/// NaN, so a finite answer on that crop proves the normalization runs; a
/// featureless patch reads closed, the `[closed, open]` order; and a
/// malformed or non-finite output never becomes a probability.
#[test]
fn eye_state_model_contract_and_class_order_ort() {
    assert_eq!(parse_open_probability(&[0.9, 0.1]).ok(), Some(0.1));
    assert!(parse_open_probability(&[f32::NAN, 1.0]).is_err());
    assert!(parse_open_probability(&[0.9]).is_err());
    assert!(parse_open_probability(&[0.3, 0.3, 0.4]).is_err());

    let Some(dylib) = crate::runtime::test_ort_dylib() else {
        println!("SKIPPED eye_state_model_contract_and_class_order_ort: no ONNX Runtime dylib");
        return;
    };
    crate::runtime::initialize_onnxruntime(Some(&dylib)).expect("initialize ORT");
    let model = CullEyeStateModel::load(&repo_model()).expect("bundled eye-state model");
    assert!(
        model.open_probability(&RgbImage::new(16, 16)).is_err(),
        "wrong crop size is refused"
    );
    let flat = RgbImage::from_pixel(32, 32, image::Rgb([127, 127, 127]));
    let probability = model
        .open_probability(&flat)
        .expect("normalized flat crop stays finite");
    assert!(
        probability < 0.5,
        "a featureless patch is no open eye, got P(open) {probability}"
    );
}
