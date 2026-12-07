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

fn sample_doc() -> AlterEgo {
    let mut parametric = AdaptiveRegressionModel {
        feature_names: vec!["brightness".to_string()],
        ..Default::default()
    };
    parametric.training_samples = 42;

    AlterEgo {
        created_at_unix: 1_750_000_000,
        sources: ProvenanceSummary {
            total_photos: 120,
            excluded_untouched: 30,
            excluded_adaptive_profile: 5,
            excluded_bridge_applied: 3,
            preset_bulk_groups: 2,
            preset_bulk_collapsed_members: 8,
            recency_half_life_days: 730.0,
            source: "xmp".to_string(),
            source_grade: None,
            ..Default::default()
        },
        ..AlterEgo::default()
    }
    .with_parametric(parametric)
    .with_looks(vec![
        LookEntry {
            axis: "event".to_string(),
            value: "wedding".to_string(),
            layer: LookLayer {
                lut_ref: "extracted/event_wedding".to_string(),
                weight: 0.8,
            },
            support: 40,
            consistency: 0.9,
            weight: 0.8,
            fitted: true,
            base: Some(crate::LookBase::RedlnxNeutral),
            residual_de_p50: Some(0.01),
            residual_de_p95: Some(0.04),
            fit_quality: None,
            prototype: None,
        },
        LookEntry {
            axis: "event".to_string(),
            value: "none".to_string(),
            layer: LookLayer {
                lut_ref: "extracted/event_none".to_string(),
                weight: 0.5,
            },
            support: 80,
            consistency: 0.6,
            weight: 0.5,
            fitted: false,
            base: None,
            residual_de_p50: None,
            residual_de_p95: None,
            fit_quality: None,
            prototype: None,
        },
    ])
}

#[test]
fn forward_compat_unknown_and_missing_fields() {
    // Unknown fields (a future additive block) are ignored.
    let json = serde_json::to_string(&sample_doc()).unwrap();
    let injected = json.replacen('{', r#"{"modi_firma":{"v":1},"#, 1);
    let back: AlterEgo = serde_json::from_str(&injected).unwrap();
    assert_eq!(back, sample_doc());

    // A minimal document (everything missing) deserializes to defaults.
    let minimal: AlterEgo = serde_json::from_str("{}").unwrap();
    assert_eq!(minimal.schema_version, ALTER_EGO_SCHEMA_VERSION);
    assert_eq!(minimal.model_kind, ADAPTIVE_MODEL_KIND_LINEAR_V1);
    assert!(!minimal.has_parametric());
    assert!(minimal.looks.is_empty());
    // Legacy pack without a grade = readable, grade absent.
    assert_eq!(minimal.sources.source_grade, None);

    // A graded pack round-trips its grade.
    let mut graded = sample_doc();
    graded.sources.source_grade = Some(crate::SourceGrade::C1);
    let back: AlterEgo = serde_json::from_str(&serde_json::to_string(&graded).unwrap()).unwrap();
    assert_eq!(back.sources.source_grade, Some(crate::SourceGrade::C1));

    // A look entry missing the optional metrics still loads — legacy
    // pack: no `base` field, reads as None (readers fall back to infer).
    let entry: LookEntry = serde_json::from_str(
            r#"{"axis":"event","value":"concert","layer":{"lut_ref":"extracted/event_concert","weight":0.3}}"#,
        )
        .unwrap();
    assert!(!entry.fitted);
    assert_eq!(entry.residual_de_p50, None);
    assert_eq!(entry.base, None);

    // A C2 pair-fit entry round-trips its declared base as the ratified
    // kebab-case string.
    let mut c2 = sample_doc().looks[0].clone();
    c2.base = Some(crate::LookBase::SoocJpeg);
    let json = serde_json::to_string(&c2).unwrap();
    assert!(json.contains(r#""base":"sooc-jpeg""#));
    let back: LookEntry = serde_json::from_str(&json).unwrap();
    assert_eq!(back.base, Some(crate::LookBase::SoocJpeg));
}

#[test]
fn merge_preserves_the_other_writers_block() {
    let full = sample_doc();

    // The looks writer (style_extract) produces a looks-only doc: merging
    // onto the full doc keeps the parametric block and its sources.
    let looks_only = AlterEgo::default().with_looks(full.looks.clone());
    let merged = looks_only.merged_preserving(Some(full.clone()));
    assert!(merged.has_parametric());
    assert_eq!(merged.sources.source, "xmp");
    assert_eq!(merged.looks, full.looks);

    // The parametric writer (profiling) produces a parametric-only doc:
    // merging keeps the existing looks.
    let parametric_only = AlterEgo::default()
        .with_parametric(full.parametric.clone())
        .with_sources(full.sources.clone());
    let merged = parametric_only.merged_preserving(Some(full.clone()));
    assert_eq!(merged.looks, full.looks);
    assert_eq!(merged.sources, full.sources);

    // No existing file → the document passes through unchanged.
    let fresh = AlterEgo::default().with_looks(full.looks.clone());
    assert_eq!(fresh.clone().merged_preserving(None), fresh);
}
