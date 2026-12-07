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
use redlnx_common::{PhotoGenre, PipelineConfig, WhiteBalancePolicy};

const HOUR: i64 = 3600;

fn test_pipeline() -> ProcessingPipeline {
    let mut config = PipelineConfig::default();
    config.wb_policy = WhiteBalancePolicy::StyleLearned;
    ProcessingPipeline::new(config)
}

fn test_pack() -> StyleProfile {
    let mut style = StyleProfile::new(
        "Plan Pack".to_string(),
        PhotoGenre::Wedding,
        PathBuf::from("nonexistent.onnx"),
    );
    // Pin the profile id (nil UUID): `StyleProfile::new` draws a random
    // one, which is INPUT to the plan — the byte-identity gate compares
    // plans for the same input, also across processes.
    style.id = Default::default();
    style.pack_id = Some("pack-wedding-airy".to_string());
    style.sample_adjustments.exposure = 0.3;
    style.sample_adjustments.contrast = 15;
    style.confidence = 75.0;
    style
}

fn features_at(brightness: f32) -> ImageFeatures {
    let mut features = ImageFeatures::default();
    features.color_distribution.avg_brightness = brightness * 100.0;
    features
}

/// A synthetic two-event selection: same folder, morning + afternoon.
fn multi_event_selection() -> Vec<PlanPhotoInput> {
    [
        ("a1", 10 * HOUR),
        ("a2", 10 * HOUR + 600),
        ("b1", 15 * HOUR),
        ("b2", 15 * HOUR + 300),
    ]
    .into_iter()
    .map(|(id, ts)| PlanPhotoInput {
        id: id.to_string(),
        raw_path: PathBuf::from(format!("Z:/shoot/card1/{id}.raf")),
        folder: None,
        capture_ts: Some(ts),
        features: Some(features_at(0.5)),
        base: None,
    })
    .collect()
}

/// Groups are correct on the synthetic multi-event fixture.
#[test]
fn groups_split_events_and_carry_the_three_numbers() {
    let pipeline = test_pipeline();
    let pack = test_pack();

    let plan = plan_batch(&pipeline, &pack, &multi_event_selection());

    assert_eq!(plan.groups.len(), 2, "morning + afternoon = two events");
    assert_eq!(plan.groups[0].id, "event-001");
    assert_eq!(plan.groups[0].photos, vec!["a1", "a2"]);
    assert_eq!(plan.groups[1].photos, vec!["b1", "b2"]);
    for group in &plan.groups {
        assert_eq!(
            group.applied + group.prior + group.abstained,
            group.photos.len(),
            "counts partition the group"
        );
    }
    // No adaptive model on the pack → every verdict degrades to Prior.
    assert_eq!(plan.decision_counts(), (0, 4, 0));
    // Every entry belongs to the group that lists it.
    for entry in &plan.entries {
        let group = plan
            .groups
            .iter()
            .find(|group| group.id == entry.group)
            .expect("entry group exists");
        assert!(group.photos.contains(&entry.photo));
    }
}
