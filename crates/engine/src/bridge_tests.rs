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
use crate::test_support::MemoryJournal;
use redlnx_common::{ImageFeatures, PhotoGenre, PipelineConfig, WhiteBalancePolicy};
use std::path::{Path, PathBuf};

fn test_pipeline() -> ProcessingPipeline {
    let mut config = PipelineConfig::default();
    config.wb_policy = WhiteBalancePolicy::StyleLearned;
    ProcessingPipeline::new(config)
}

fn test_pack() -> StyleProfile {
    let mut style = StyleProfile::new(
        "Bridge Pack".to_string(),
        PhotoGenre::Wedding,
        PathBuf::from("nonexistent.onnx"),
    );
    style.id = Default::default();
    style.pack_id = Some("pack-bridge-e2e".to_string());
    style.sample_adjustments.exposure = 0.3;
    style.sample_adjustments.contrast = 15;
    style
}

fn features_at(brightness: f32) -> ImageFeatures {
    let mut features = ImageFeatures::default();
    features.color_distribution.avg_brightness = brightness * 100.0;
    features
}

/// Synthetic catalog: 4 stand-in RAWs on a tempdir, two time-separated
/// events, one photo without features (the abstention case).
fn synthetic_catalog(dir: &Path) -> Vec<PlanPhotoInput> {
    const HOUR: i64 = 3600;
    [
        ("a1", 10 * HOUR, true),
        ("a2", 10 * HOUR + 600, true),
        ("b1", 15 * HOUR, true),
        ("b2", 15 * HOUR + 300, false),
    ]
    .into_iter()
    .map(|(id, ts, has_features)| {
        let raw = dir.join(format!("{id}.raf"));
        std::fs::write(&raw, b"raw-stand-in").unwrap();
        PlanPhotoInput {
            id: id.to_string(),
            raw_path: raw,
            folder: Some("shoot".to_string()),
            capture_ts: Some(ts),
            features: has_features.then(|| features_at(0.5)),
            ..PlanPhotoInput::default()
        }
    })
    .collect()
}

/// A fake consumer drives the whole flow through this module only
/// (selection → pack → plan → numbers → commit → undo) on a synthetic
/// catalog. The three numbers stay visible at every step and rollback
/// restores the prior state.
#[test]
fn fake_consumer_drives_the_full_flow_through_the_facade() {
    let dir = tempfile::tempdir().unwrap();
    let photos = synthetic_catalog(dir.path());
    let pipeline = test_pipeline();
    let pack = test_pack();

    // plan → numbers: the trio partitions the selection (no adaptive
    // model → featured photos degrade to Prior; featureless abstains).
    let plan = super::plan(&pipeline, &pack, &photos, &[], false, None)
        .expect("an unwatched plan is never cancelled");
    let numbers = super::numbers(&plan);
    assert_eq!(
        (numbers.applied, numbers.prior, numbers.abstained),
        (0, 3, 1)
    );
    assert_eq!(plan.groups.len(), 2, "morning + afternoon");
    for group in &plan.groups {
        assert_eq!(
            group.applied + group.prior + group.abstained,
            group.photos.len(),
            "per-group numbers visible and partitioning"
        );
    }

    // commit: Prior WRITES (ratifica 06-07), Abstain never does; the
    // report re-states the numbers.
    let mut journal = MemoryJournal::default();
    let commit = super::commit(&plan, &mut journal, &mut |_| {});
    assert_eq!(
        (commit.applied, commit.skipped_abstain, commit.skipped_stale),
        (3, 1, 0),
        "{:?}",
        commit.photos
    );
    for photo in ["a1", "a2", "b1"] {
        let xmp = dir.path().join(format!("{photo}.xmp"));
        let written = redlnx_xmp::parse_xmp(&xmp).unwrap();
        let write = written
            .record
            .expect("record stamped")
            .writes
            .pop()
            .unwrap();
        assert_eq!(write.batch_id.as_deref(), Some(commit.batch_id.as_str()));
        assert!(
            matches!(write.by, redlnx_common::Writer::Style { ref pack_id, .. } if pack_id == "pack-bridge-e2e")
        );
    }
    assert!(
        !dir.path().join("b2.xmp").exists(),
        "abstain writes nothing"
    );

    // undo: total rollback restores the prior state (no sidecar existed
    // → the files disappear), history stamped, never deleted.
    let rollback = super::rollback(&mut journal, &commit.batch_id, None).unwrap();
    assert_eq!(rollback.restored, 3);
    for photo in ["a1", "a2", "b1"] {
        assert!(
            !dir.path().join(format!("{photo}.xmp")).exists(),
            "prior state was absence"
        );
    }
    let rows = journal.entries(&commit.batch_id).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.rolled_back_at.is_some()));
}
