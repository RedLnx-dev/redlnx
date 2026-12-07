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
fn shape_matches_camera_raw_on_held_out_settings() {
    // Settings off the measured grid (values and splits between the table's
    // samples), against the reference ramps measured for them.
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parametric_camera_raw_holdout.json"
    ))
    .unwrap();
    for case in oracle["cases"].as_array().unwrap() {
        let value = |key: &str| case["settings"][key].as_f64().unwrap() as f32 / 100.0;
        let shape = ParametricShape::new(&ParametricParams {
            highlights: value("highlights"),
            lights: value("lights"),
            darks: value("darks"),
            shadows: value("shadows"),
            shadow_split: value("shadow_split"),
            midtone_split: value("midtone_split"),
            highlight_split: value("highlight_split"),
        })
        .unwrap();
        let samples = case["samples"].as_array().unwrap();
        for (index, expected) in samples.iter().enumerate() {
            let x = index as f64 / (samples.len() - 1) as f64;
            let error = (shape.sample(x) - expected.as_f64().unwrap()).abs() * 255.0;
            assert!(error < 1.0, "{}: {error:.2}/255 at {x}", case["name"]);
        }
    }
}
