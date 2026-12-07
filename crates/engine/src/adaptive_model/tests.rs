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
use redlnx_common::{AdaptiveRegressionModel, CameraProfile, DevelopSettings, ImageFeatures};

#[test]
fn every_slider_survives_xmp_write_parse_round_trip() {
    // Every learnable slider, set to a non-default value, must survive a
    // write→parse XMP round-trip. A slider the writer drops or the parser
    // ignores would come back at its default — caught here.
    use redlnx_xmp::{XmpWriter, parse_xmp};

    let writer = XmpWriter::new();
    let tmp = std::env::temp_dir();
    let mut failures: Vec<String> = Vec::new();

    for (i, spec) in SLIDER_SPECS.iter().enumerate() {
        let default_val = (spec.getter)(&DevelopSettings::default());
        let span = spec.max - spec.min;
        // A non-default target on the positive side: `clarity` is 0..100 and a
        // negative imported clarity is reinterpreted as a soft look, so only
        // the positive side round-trips. Nudge off the default if hit.
        let mut target = spec.min + span * 0.68;
        if (target - default_val).abs() < span * 0.02 {
            target = spec.min + span * 0.81;
        }

        let mut adj = DevelopSettings::default();
        (spec.setter)(&mut adj, target);
        // The value the model actually holds after the setter's rounding /
        // gating — this is what the round-trip must reproduce.
        let expected = (spec.getter)(&adj);

        let path = tmp.join(format!(
            "redlnx-slider-rt-{}-{}-{}.xmp",
            std::process::id(),
            i,
            spec.key
        ));
        let _ = std::fs::remove_file(&path);
        writer.write(&path, &adj).expect("write xmp");
        let parsed = parse_xmp(&path).expect("parse xmp");
        let _ = std::fs::remove_file(&path);

        let got = (spec.getter)(&parsed);
        let tol = (span * 1e-3).max(0.02);
        if (got - expected).abs() > tol {
            failures.push(format!(
                "{}: set {target:.4} → held {expected:.4} → round-tripped {got:.4} (tol {tol:.4})",
                spec.key
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{}/{} sliders did not survive the XMP round-trip:\n{}",
        failures.len(),
        SLIDER_SPECS.len(),
        failures.join("\n")
    );
}

/// A minimal model with a feature schema so `predict_style` produces a
/// parametric surface; the decision plan is layered on top.
fn model_with_plan(plan: redlnx_common::DecisionPlan) -> AdaptiveRegressionModel {
    AdaptiveRegressionModel {
        feature_names: crate::adaptive_model::schema::assembled_feature_names(),
        training_samples: 30,
        decision_plan: plan,
        ..Default::default()
    }
}

fn wedding_features() -> ImageFeatures {
    let mut f = ImageFeatures::default();
    f.axis_scores = vec![("event".to_string(), "wedding".to_string(), 0.9)];
    f
}

#[test]
fn decision_plan_below_threshold_abstains_byte_identical() {
    // 5 B&W wedding observations — over consistency, UNDER MIN_SUPPORT (15).
    let mut plan = redlnx_common::DecisionPlan::default();
    for _ in 0..5 {
        plan.black_and_white.observe(Some("wedding"), true);
    }
    let model = model_with_plan(plan);
    let features = wedding_features();
    let base = DevelopSettings::default();

    let pred =
        crate::predict_style::compose_style_prediction(&base, &model, &features, None, 1.0, false);
    // Abstains → no discrete layer → composing changes nothing beyond the
    // (identical) parametric surface: byte-identical to today.
    assert!(pred.discrete.is_none());

    let empty = crate::predict_style::compose_style_prediction(
        &base,
        &model_with_plan(Default::default()),
        &features,
        None,
        1.0,
        false,
    );
    assert_eq!(pred.parametric, empty.parametric);
}

#[test]
fn decision_plan_above_threshold_decides_and_applies() {
    use redlnx_common::FilmSimulation;
    let mut plan = redlnx_common::DecisionPlan::default();
    for _ in 0..18 {
        plan.black_and_white.observe(Some("wedding"), true);
        plan.camera_profile
            .observe(Some("wedding"), &CameraProfile::FujifilmAcros);
        plan.film_simulation
            .observe(Some("wedding"), &Some(FilmSimulation::Acros));
    }
    for _ in 0..2 {
        plan.black_and_white.observe(Some("wedding"), false);
        plan.camera_profile
            .observe(Some("wedding"), &CameraProfile::FujifilmClassicChrome);
        plan.film_simulation.observe(Some("wedding"), &None);
    }
    let model = model_with_plan(plan);
    let features = wedding_features();

    // Fuji body → the Fuji profile passes the brand guard.
    let mut base = DevelopSettings::default();
    base.camera_make = Some("FUJIFILM".to_string());

    let pred =
        crate::predict_style::compose_style_prediction(&base, &model, &features, None, 1.0, false);
    let discrete = pred.discrete.clone().expect("decision should fire");
    assert!(discrete.monochrome);
    assert_eq!(discrete.camera_profile, Some(CameraProfile::FujifilmAcros));
    assert_eq!(discrete.film_simulation, Some(FilmSimulation::Acros));

    apply_style_prediction(&mut base, &pred);
    assert!(base.convert_to_grayscale);
    assert_eq!(base.camera_profile, CameraProfile::FujifilmAcros);
    assert_eq!(base.film_simulation, Some(FilmSimulation::Acros));
}

#[test]
fn decision_plan_brand_guard_blocks_cross_brand_profile() {
    use redlnx_common::{DiscreteChoices, StylePrediction};
    // Plan decides a Fuji profile for "wedding" (no B&W signal).
    let mut plan = redlnx_common::DecisionPlan::default();
    for _ in 0..18 {
        plan.camera_profile
            .observe(Some("wedding"), &CameraProfile::FujifilmClassicChrome);
    }
    let model = model_with_plan(plan);
    let features = wedding_features();

    // Canon body → the Fuji profile must NEVER be emitted, and with no other
    // branch firing the whole discrete layer abstains (byte-identical).
    let mut base = DevelopSettings::default();
    base.camera_make = Some("Canon".to_string());
    let pred =
        crate::predict_style::compose_style_prediction(&base, &model, &features, None, 1.0, false);
    assert!(
        pred.discrete.is_none(),
        "Fuji profile must not reach a Canon raw"
    );

    // Defense-in-depth: even a hand-built prediction is blocked at apply.
    let forced = StylePrediction {
        parametric: base.clone(),
        discrete: Some(DiscreteChoices {
            monochrome: false,
            camera_profile: Some(CameraProfile::FujifilmClassicChrome),
            film_simulation: None,
        }),
    };
    let before = base.camera_profile.clone();
    apply_style_prediction(&mut base, &forced);
    assert_eq!(
        base.camera_profile, before,
        "apply must re-check the brand guard"
    );
}
