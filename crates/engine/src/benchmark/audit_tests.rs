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
use crate::adaptive_model::EditProvenance;
use crate::benchmark::dataset::{
    BenchmarkTaxonomy, FreezeInput, FreezeItem, freeze_dataset_manifest,
};
use redlnx_common::DevelopSettings;

fn item(path: &str, event: &str, exposure: f32, time: i64) -> FreezeItem {
    FreezeItem {
        raw_path: path.to_string(),
        // Content stands in for the path in tests: same path, same
        // fingerprint; distinct paths, distinct fingerprints.
        content_fingerprint: Some(format!("blake3:{}", blake3::hash(path.as_bytes()).to_hex())),
        fingerprint_absent_reason: None,
        adjustments: DevelopSettings {
            exposure,
            ..Default::default()
        },
        provenance: Some(EditProvenance::Adjusted {
            delta_from_preset: None,
        }),
        source_event_key: Some(event.to_string()),
        capture_time_seconds: Some(time),
        sample_weight: 1.0,
    }
}

fn healthy_manifest() -> DatasetManifest {
    let mut items = Vec::new();
    for event in 0..10 {
        for photo in 0..10 {
            items.push(item(
                &format!("N:/e{event}/p{photo}.raf"),
                &format!("event-{event:02}"),
                0.05 * (event * 10 + photo) as f32,
                1_700_000_000 + (event * 100_000 + photo * 60) as i64,
            ));
        }
    }
    freeze_dataset_manifest(
        FreezeInput {
            benchmark_id: "healthy".into(),
            taxonomy: BenchmarkTaxonomy::Representative,
            inclusion_criteria: "test".into(),
            source_dump: None,
            items,
        },
        "2026-07-15T00:00:00Z".into(),
    )
}

/// The wedding/Katatonia case: identical content trains one benchmark and
/// judges another — the cross audit must name it.
#[test]
fn cross_benchmark_leakage_is_detected() {
    let train = healthy_manifest();
    // Build a holdout benchmark reusing 5 of the trainer's RAW paths
    // (identical fingerprints by construction of the test fixture).
    let shared_paths: Vec<String> = train
        .items
        .iter()
        .filter(|item| item.role.is_train_side())
        .take(5)
        .map(|item| item.raw_path_hint.clone())
        .collect();
    let mut items: Vec<FreezeItem> = shared_paths
        .iter()
        .map(|path| item(path, "ood-event", 0.7, 1_750_000_000))
        .collect();
    for photo in 0..20 {
        items.push(item(
            &format!("N:/ood/p{photo}.raf"),
            "ood-event",
            0.02 * photo as f32,
            1_750_001_000 + photo as i64 * 60,
        ));
    }
    let holdout = freeze_dataset_manifest(
        FreezeInput {
            benchmark_id: "ood-bench".into(),
            taxonomy: BenchmarkTaxonomy::Ood,
            inclusion_criteria: "test".into(),
            source_dump: None,
            items,
        },
        "2026-07-15T00:00:00Z".into(),
    );
    let results = audit_cross_benchmark(&[&train, &holdout]);
    let leak = results
        .iter()
        .find(|g| g.gate == "cross_leakage:healthy->ood-bench")
        .unwrap();
    assert!(!leak.pass);
    assert!(leak.detail.contains("5 items"));
}
