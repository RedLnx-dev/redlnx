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

fn features_at(brightness: f32, dynamic_range: f32) -> ImageFeatures {
    let mut features = ImageFeatures::default();
    features.color_distribution.avg_brightness = brightness * 100.0;
    features.dynamic_range = dynamic_range * 12.0;
    features
}

/// A trained pack of one coherent style: `contrast` and `clarity` both carry
/// a look of 40.
fn single_style_model() -> AdaptiveRegressionModel {
    let mut model = AdaptiveRegressionModel {
        model_kind: ADAPTIVE_MODEL_KIND_LINEAR_MODES_V1.to_string(),
        estimator_version: ADAPTIVE_ESTIMATOR_MODE_FIRST_V1,
        feature_names: vec!["brightness".to_string(), "dynamic_range".to_string()],
        training_samples: 120,
        ..Default::default()
    };
    model.global_look.insert("contrast".to_string(), 40.0);
    model.global_look.insert("clarity".to_string(), 40.0);
    model
}

#[test]
fn single_style_pack_applies_the_look_in_full() {
    let model = single_style_model();

    // Both sliders land ON the look, whatever the photo's state.
    for brightness in [0.2, 0.5, 0.9] {
        let mut predicted = DevelopSettings::default();
        apply_regression_prediction(
            &mut predicted,
            &model,
            &features_at(brightness, 0.5),
            1.0,
            false,
        );
        assert_eq!(predicted.clarity, 40, "one style applies at full strength");
        assert_eq!(predicted.contrast, 40, "every slider takes the look");
    }
}
