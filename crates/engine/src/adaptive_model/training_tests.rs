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
use redlnx_common::DevelopSettings;

fn make_samples(exposures: &[f32]) -> Vec<TrainingSample> {
    exposures
        .iter()
        .map(|&e| {
            let mut adj = DevelopSettings::default();
            adj.exposure = e;
            TrainingSample::new(vec![0.5f32; 24], adj, None)
        })
        .collect()
}

#[test]
fn train_adaptive_model_excludes_untouched_samples() {
    // 30 edited samples + 5 untouched: the untouched ones are absence of
    // data, not a neutral choice, and must not reach the regression.
    let mut samples = make_samples(&(0..30).map(|i| i as f32 * 0.01).collect::<Vec<_>>());
    for _ in 0..5 {
        samples.push(
            TrainingSample::new(vec![0.5f32; 24], DevelopSettings::default(), None)
                .with_provenance(EditProvenance::Untouched),
        );
    }

    let model = train_adaptive_model(&samples).expect("edited samples should still train");
    assert_eq!(model.training_samples, 30);
}

#[test]
fn train_learns_lift_blacks_and_protect_highlights() {
    // 30 samples that all share the same point curve: blacks lifted to 0.08
    // (gray) and whites rolled off to 0.92 (highlight protection).
    // The look carries the tc_point_y_0 and tc_point_y_100 sliders aimed at
    // those values.
    use redlnx_common::ToneCurvePoint;

    let mut samples: Vec<TrainingSample> = Vec::new();
    for i in 0..30 {
        let mut adj = DevelopSettings::default();
        // Each sample lifts blacks to 0.08 and protects highlights to 0.92.
        // The intermediate diagonal points keep the rest neutral.
        adj.tone_curve_settings.point_curve.points = vec![
            ToneCurvePoint::new(0.0, 0.08),
            ToneCurvePoint::new(0.5, 0.5),
            ToneCurvePoint::new(1.0, 0.92),
        ];
        adj.tone_curve_settings.use_point_curve = true;
        let mut fv = vec![0.5f32; 24];
        fv[0] = 0.3 + (i as f32) * 0.01;
        samples.push(TrainingSample::new(fv, adj, None));
    }

    let model = train_adaptive_model(&samples).expect("model should train");

    let predicted_lift = model.global_look["tc_point_y_0"];
    let predicted_protect = model.global_look["tc_point_y_100"];

    assert!(
        (predicted_lift - 0.08).abs() < 0.02,
        "expected lift ~0.08, got {predicted_lift}"
    );
    assert!(
        (predicted_protect - 0.92).abs() < 0.02,
        "expected protect ~0.92, got {predicted_protect}"
    );
}
