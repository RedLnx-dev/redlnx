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

fn freeze_item(path: &str, event: Option<&str>, exposure: f32) -> FreezeItem {
    FreezeItem {
        raw_path: path.to_string(),
        content_fingerprint: Some(format!("blake3:{}", "0".repeat(64))),
        fingerprint_absent_reason: None,
        adjustments: DevelopSettings {
            exposure,
            ..Default::default()
        },
        provenance: Some(EditProvenance::Adjusted {
            delta_from_preset: None,
        }),
        source_event_key: event.map(|e| e.to_string()),
        capture_time_seconds: Some(1_700_000_000),
        sample_weight: 1.0,
    }
}

fn representative_input() -> FreezeInput {
    // 10 events x 10 items: enough structure for quota-based assignment.
    let mut items = Vec::new();
    for event in 0..10 {
        for photo in 0..10 {
            items.push(freeze_item(
                &format!("N:/shoot{event}/img{photo}.raf"),
                Some(&format!("event-{event:02}")),
                0.1 * photo as f32,
            ));
        }
    }
    FreezeInput {
        benchmark_id: "wedding-test".to_string(),
        taxonomy: BenchmarkTaxonomy::Representative,
        inclusion_criteria: "test corpus".to_string(),
        source_dump: Some(SourceDump {
            path_hint: "target/dump.json".to_string(),
            dump_hash: "blake3:feed".to_string(),
        }),
        items,
    }
}

/// Roles are event-disjoint and every role class is populated at this size.
#[test]
fn representative_roles_are_event_disjoint_and_exclusive() {
    let manifest = freeze_dataset_manifest(representative_input(), "2026-07-15T00:00:00Z".into());
    let mut roles_per_event: std::collections::HashMap<&str, std::collections::HashSet<ItemRole>> =
        std::collections::HashMap::new();
    for item in &manifest.items {
        roles_per_event
            .entry(item.event_id.as_str())
            .or_default()
            .insert(item.role);
    }
    for (event, roles) in &roles_per_event {
        assert_eq!(roles.len(), 1, "event {event} has mixed roles: {roles:?}");
    }
    let count = |role: ItemRole| {
        manifest
            .items
            .iter()
            .filter(|item| item.role == role)
            .count()
    };
    // 100 items, 15% quotas at event granularity (10-item events): 20/20/60.
    assert_eq!(count(ItemRole::RepresentativeHoldout), 20);
    assert_eq!(count(ItemRole::Calibration), 20);
    assert_eq!(count(ItemRole::AnchorTrain), 60);
    // Folds exist, are event-disjoint by construction (hash of event key).
    assert!(manifest.items.iter().all(|item| item.split_fold.is_some()));
}
