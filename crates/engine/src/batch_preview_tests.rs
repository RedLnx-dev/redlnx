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
use crate::batch_commit::{CommitStamp, commit_batch};
use crate::batch_plan::{
    BatchPlan, PLAN_SCHEMA_VERSION, PlanEntry, PlanGroup, PlanSource, sidecar_fingerprint_for_raw,
};
use crate::predict_style::{StyleDecision, StyleVerdict};
use crate::test_support::MemoryJournal;
use std::collections::BTreeMap;
use std::path::PathBuf;

const SYNTH_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [0.4124, 0.3576, 0.1805, 0.0],
    [0.2126, 0.7152, 0.0722, 0.0],
    [0.0193, 0.1192, 0.9505, 0.0],
];

fn synthetic_frame(width: usize, height: usize, tint: f32) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width.max(2) - 1) as f32;
            let fy = y as f32 / (height.max(2) - 1) as f32;
            rgb.push(0.10 + 0.55 * fx);
            rgb.push(0.10 + 0.55 * fy * tint);
            rgb.push(0.10 + 0.30 * (fx + fy));
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        SYNTH_CAM_TO_XYZ,
        [1.0, 1.0, 1.0, 1.0],
        "TestCam",
    )
}

/// Fixed path→frame map: the synthetic stand-in RAWs on disk are not
/// decodable, so every test render takes its frame from here.
struct MapTap(BTreeMap<PathBuf, RawLinearFrame>);

impl MapTap {
    fn resident_frame(&self, raw_path: &Path) -> Option<(RawLinearFrame, Option<u16>)> {
        self.0.get(raw_path).map(|frame| (frame.clone(), None))
    }
}

fn verdict(exposure: f32, decision: StyleDecision) -> StyleVerdict {
    let mut adjustments = DevelopSettings::default();
    adjustments.exposure = exposure;
    adjustments.contrast = 20;
    StyleVerdict {
        adjustments,
        confidence: 1.0,
        decision,
        shift: Default::default(),
        light: None,
    }
}

/// A synthetic multi-group fixture on a tempdir: RAW stand-ins on disk
/// (fingerprint evidence only — pixels come from the tap), two events,
/// per-photo verdicts as given.
fn fixture_plan(
    dir: &Path,
    photos: &[(&str, &str, StyleVerdict)],
) -> (BatchPlan, MapTap, Vec<PathBuf>) {
    let mut entries = Vec::new();
    let mut groups: BTreeMap<String, PlanGroup> = BTreeMap::new();
    let mut frames = BTreeMap::new();
    let mut raws = Vec::new();
    for (index, (id, group, verdict)) in photos.iter().enumerate() {
        let raw = dir.join(format!("{id}.raf"));
        std::fs::write(&raw, b"raw-stand-in").unwrap();
        frames.insert(
            raw.clone(),
            synthetic_frame(96, 64, 0.8 + 0.05 * index as f32),
        );
        entries.push(PlanEntry {
            photo: (*id).to_string(),
            raw_path: raw.to_string_lossy().into_owned(),
            verdict: verdict.clone(),
            sidecar_fingerprint: sidecar_fingerprint_for_raw(&raw),
            group: (*group).to_string(),
        });
        let slot = groups.entry((*group).to_string()).or_insert(PlanGroup {
            id: (*group).to_string(),
            folders: vec![dir.to_string_lossy().into_owned()],
            photos: Vec::new(),
            applied: 0,
            prior: 0,
            abstained: 0,
        });
        slot.photos.push((*id).to_string());
        match verdict.decision {
            StyleDecision::Apply => slot.applied += 1,
            StyleDecision::Prior { .. } => slot.prior += 1,
            StyleDecision::Abstain { .. } => slot.abstained += 1,
        }
        raws.push(raw);
    }
    let plan = BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::FixedPreset,
        pack_id: "pack-test".to_string(),
        pack_hash: "blake3:test".to_string(),
        model_id: "model-test".to_string(),
        seam_version: "lr-native-v0".to_string(),
        entries,
        groups: groups.into_values().collect(),
        work_anchors: 0,
    };
    (plan, MapTap(frames), raws)
}

fn apply() -> StyleDecision {
    StyleDecision::Apply
}

/// Both seam versions: the pre-commit sample equals the post-commit render of
/// the same photo through the same render path (committed sidecar parsed back,
/// marker included). On the CPU path the tolerance is zero: identical JPEGs.
#[test]
fn wysiwyg_sample_matches_post_commit_render() {
    for seam in [SeamVersion::V0Identity, SeamVersion::V1Calibrated] {
        let dir = tempfile::tempdir().unwrap();
        let (plan, tap, raws) = fixture_plan(
            dir.path(),
            &[
                ("a1", "event-001", verdict(0.8, apply())),
                ("a2", "event-001", verdict(0.8, apply())),
                ("b1", "event-002", verdict(-0.6, apply())),
            ],
        );
        let samples: Vec<PathBuf> = plan
            .entries
            .iter()
            .map(|entry| {
                let (frame, orientation) = tap.resident_frame(Path::new(&entry.raw_path)).unwrap();
                let sample = dir.path().join(format!("pre-{}.jpg", entry.photo));
                render_sample_to_file(
                    &frame,
                    orientation,
                    &entry.verdict.adjustments,
                    seam,
                    &[],
                    &sample,
                )
                .unwrap();
                sample
            })
            .collect();

        let stamp = CommitStamp {
            batch_id: "batch-wysiwyg".to_string(),
            ts: "2026-07-15T00:00:00Z".to_string(),
        };
        let commit = commit_batch(&plan, &mut MemoryJournal::default(), &stamp);
        assert_eq!(commit.applied, 3, "{:?}", commit.photos);

        for ((sample, raw), entry) in samples.iter().zip(&raws).zip(&plan.entries) {
            let committed = redlnx_xmp::parse_xmp(&raw.with_extension("xmp")).unwrap();
            assert!(committed.record.is_some(), "record stamped");
            let (frame, orientation) = tap.resident_frame(raw).unwrap();
            let post = dir.path().join(format!("post-{}.jpg", entry.photo));
            render_sample_to_file(&frame, orientation, &committed, seam, &[], &post).unwrap();
            assert_eq!(
                std::fs::read(sample).unwrap(),
                std::fs::read(&post).unwrap(),
                "sample != post-commit render for {} (seam {seam:?})",
                entry.photo
            );
        }

        // Sanity: the two groups' adjustments actually bite differently.
        assert_ne!(
            std::fs::read(&samples[0]).unwrap(),
            std::fs::read(&samples[2]).unwrap(),
            "different group adjustments must render differently"
        );
    }
}
