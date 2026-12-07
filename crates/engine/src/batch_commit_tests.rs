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
use crate::batch_plan::{BatchPlan, PLAN_SCHEMA_VERSION, PlanSource, sidecar_fingerprint_for_raw};
use crate::predict_style::StyleVerdict;
use crate::test_support::MemoryJournal;
use redlnx_common::DevelopSettings;
use std::path::PathBuf;

fn stamp(n: u32) -> CommitStamp {
    CommitStamp {
        batch_id: format!("batch-{n:03}"),
        ts: format!("2026-07-06T00:00:0{n}Z"),
    }
}

#[test]
fn concurrent_commits_recheck_staleness_under_transaction_lock() {
    let dir = tempfile::tempdir().unwrap();
    let raw = photo_on_disk(dir.path(), "concurrent", Some(0.0));
    let plan = plan_for(&[("photo", &raw)], &[verdict(0.8)]);
    let barrier = std::sync::Barrier::new(2);
    let reports = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=2)
            .map(|n| {
                let plan = &plan;
                let barrier = &barrier;
                scope.spawn(move || {
                    let mut journal = MemoryJournal::default();
                    barrier.wait();
                    commit_batch(plan, &mut journal, &stamp(n))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(reports.iter().map(|r| r.applied).sum::<usize>(), 1);
    assert_eq!(reports.iter().map(|r| r.skipped_stale).sum::<usize>(), 1);
}

#[test]
fn external_edit_during_snapshot_is_preserved_and_pending_row_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let raw = photo_on_disk(dir.path(), "target", Some(0.0));
    let external = photo_on_disk(dir.path(), "external", Some(1.5));
    let bytes = std::fs::read(external.with_extension("xmp")).unwrap();
    let plan = plan_for(&[("target", &raw)], &[verdict(0.8)]);
    let mut journal = MemoryJournal::default();
    journal.external_write_after_pending = Some((raw.with_extension("xmp"), bytes.clone()));
    let report = commit_batch(&plan, &mut journal, &stamp(1));
    assert_eq!(report.skipped_stale, 1);
    assert_eq!(std::fs::read(raw.with_extension("xmp")).unwrap(), bytes);
    let recovered = resume_batch(&mut journal, &stamp(1).batch_id).unwrap();
    assert_eq!(recovered.aborted, 1);
    assert_eq!(std::fs::read(raw.with_extension("xmp")).unwrap(), bytes);
}

fn verdict(exposure: f32) -> StyleVerdict {
    let mut adjustments = DevelopSettings::default();
    adjustments.exposure = exposure;
    StyleVerdict {
        adjustments,
        confidence: 1.0,
        decision: StyleDecision::Apply,
        shift: Default::default(),
        light: None,
    }
}

/// A raw file (empty stand-in) + optionally a REAL prior sidecar written
/// through the production writer, so prior bytes are realistic.
fn photo_on_disk(dir: &Path, id: &str, prior_exposure: Option<f32>) -> PathBuf {
    photo_on_disk_with_extension(dir, id, "raf", prior_exposure)
}

fn photo_on_disk_with_extension(
    dir: &Path,
    id: &str,
    extension: &str,
    prior_exposure: Option<f32>,
) -> PathBuf {
    let photo = dir.join(format!("{id}.{extension}"));
    std::fs::write(&photo, b"photo-stand-in").unwrap();
    if let Some(exposure) = prior_exposure {
        let mut prior = DevelopSettings::default();
        prior.exposure = exposure;
        redlnx_xmp::XmpWriter::new()
            .write(&photo.with_extension("xmp"), &prior)
            .unwrap();
    }
    photo
}

/// Hand-built plan over on-disk photos: fingerprints computed NOW, the
/// way `plan_batch` records them (the commit compares against these).
fn plan_for(raws: &[(&str, &PathBuf)], verdicts: &[StyleVerdict]) -> BatchPlan {
    BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::FixedPreset,
        pack_id: "pack-test".to_string(),
        pack_hash: "blake3:test".to_string(),
        model_id: "model-test".to_string(),
        seam_version: "lr-native-v0".to_string(),
        entries: raws
            .iter()
            .zip(verdicts)
            .map(|((id, raw), verdict)| PlanEntry {
                photo: (*id).to_string(),
                raw_path: raw.to_string_lossy().into_owned(),
                verdict: verdict.clone(),
                sidecar_fingerprint: sidecar_fingerprint_for_raw(raw),
                group: "event-001".to_string(),
            })
            .collect(),
        groups: Vec::new(),
        work_anchors: 0,
    }
}

/// Apply → rollback → sidecar byte-identical to the prior canonical file.
#[test]
fn apply_then_rollback_restores_byte_identical_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    let raw = photo_on_disk(dir.path(), "a1", Some(-0.5));
    let xmp = raw.with_extension("xmp");
    let prior_bytes = std::fs::read(&xmp).unwrap();

    let plan = plan_for(&[("a1", &raw)], &[verdict(0.8)]);
    let mut journal = MemoryJournal::default();
    let report = commit_batch(&plan, &mut journal, &stamp(1));

    assert_eq!(report.applied, 1, "photo applied: {:?}", report.photos);
    let written = redlnx_xmp::parse_xmp(&xmp).unwrap();
    assert_eq!(written.exposure, 0.8);
    let write = written
        .record
        .expect("record stamped")
        .writes
        .pop()
        .unwrap();
    assert_eq!(write.batch_id.as_deref(), Some("batch-001"));
    assert_eq!(write.by, redlnx_common::Writer::Paste, "a fixed preset");
    let row = &journal.entries("batch-001").unwrap()[0];
    assert_eq!(row.provenance.pack_id, "pack-test");
    assert_ne!(std::fs::read(&xmp).unwrap(), prior_bytes);

    let rollback = rollback_batch(&mut journal, "batch-001", None, "2026-07-06T01:00:00Z").unwrap();
    assert_eq!(rollback.restored, 1);
    assert!(rollback.warnings.is_empty(), "{:?}", rollback.warnings);
    assert_eq!(
        std::fs::read(&xmp).unwrap(),
        prior_bytes,
        "rollback must restore the prior BYTE-STREAM"
    );
    let rows = journal.entries("batch-001").unwrap();
    assert!(
        rows[0].rolled_back_at.is_some(),
        "history stamped, not deleted"
    );
}

#[test]
fn jpg_batch_writes_and_reopens_three_sidecars() {
    let dir = tempfile::tempdir().unwrap();
    let photos: Vec<PathBuf> = (1..=3)
        .map(|index| photo_on_disk_with_extension(dir.path(), &format!("jpg-{index}"), "jpg", None))
        .collect();
    let rows: Vec<(String, PathBuf)> = photos
        .iter()
        .enumerate()
        .map(|(index, photo)| (format!("jpg-{index}"), photo.clone()))
        .collect();
    let refs: Vec<(&str, &PathBuf)> = rows
        .iter()
        .map(|(id, photo)| (id.as_str(), photo))
        .collect();
    let edits = [verdict(0.25), verdict(0.5), verdict(0.75)];
    let plan = plan_for(&refs, &edits);
    let mut journal = MemoryJournal::default();

    let report = commit_batch(&plan, &mut journal, &stamp(1));

    assert_eq!(report.applied, 3, "JPG recap: {report:?}");
    for (photo, expected) in photos.iter().zip([0.25, 0.5, 0.75]) {
        let sidecar = photo.with_extension("xmp");
        assert!(sidecar.exists(), "missing {}", sidecar.display());
        assert_eq!(redlnx_xmp::parse_xmp(&sidecar).unwrap().exposure, expected);
    }
}

/// §1: a sidecar mutated after the plan is SKIPPED, never overwritten.
#[test]
fn stale_plan_entry_is_skipped_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let raw = photo_on_disk(dir.path(), "c1", Some(-0.5));
    let xmp = raw.with_extension("xmp");

    let plan = plan_for(&[("c1", &raw)], &[verdict(0.8)]);
    // The photographer edits after the plan: the fingerprint does not match.
    let mut edited = DevelopSettings::default();
    edited.exposure = 1.5;
    redlnx_xmp::XmpWriter::new().write(&xmp, &edited).unwrap();
    let edited_bytes = std::fs::read(&xmp).unwrap();

    let mut journal = MemoryJournal::default();
    let report = commit_batch(&plan, &mut journal, &stamp(1));

    assert_eq!(report.skipped_stale, 1);
    assert_eq!(report.applied, 0);
    assert_eq!(std::fs::read(&xmp).unwrap(), edited_bytes, "untouched");
    assert!(journal.entries("batch-001").unwrap().is_empty());
}

/// Kill between the sidecar write and the journal
/// finalize -> resume converges (marker present -> row finalized) and the
/// rollback oracle still holds byte-identically.
#[test]
fn crash_between_xmp_and_journal_converges_and_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let raw = photo_on_disk(dir.path(), "e1", Some(-0.25));
    let xmp = raw.with_extension("xmp");
    let prior_bytes = std::fs::read(&xmp).unwrap();

    let plan = plan_for(&[("e1", &raw)], &[verdict(0.6)]);
    let mut journal = MemoryJournal::default();
    commit_batch_with_abort(
        &plan,
        &mut journal,
        &stamp(1),
        Some(("e1", CommitAbort::AfterXmp)),
    );

    // The crash left the §7 window: canonical ahead, journal pending.
    assert!(redlnx_xmp::parse_xmp(&xmp).unwrap().record.is_some());
    assert_eq!(
        journal.entries("batch-001").unwrap()[0].status,
        JournalStatus::Pending
    );

    let resume = resume_batch(&mut journal, "batch-001").unwrap();
    assert_eq!((resume.finalized, resume.aborted), (1, 0));
    assert_eq!(
        journal.entries("batch-001").unwrap()[0].status,
        JournalStatus::Committed
    );
    // Idempotent: a second resume finds nothing pending.
    let again = resume_batch(&mut journal, "batch-001").unwrap();
    assert_eq!((again.finalized, again.aborted), (0, 0));

    let rollback = rollback_batch(&mut journal, "batch-001", None, "2026-07-06T01:00:00Z").unwrap();
    assert_eq!(rollback.restored, 1);
    assert_eq!(std::fs::read(&xmp).unwrap(), prior_bytes);
}

/// §6/§9: selective rollback — a subset of the batch, the rest stays
/// applied; unknown ids and repeats are reported, never silent.
#[test]
fn selective_rollback_restores_only_the_subset() {
    let dir = tempfile::tempdir().unwrap();
    let raw_a = photo_on_disk(dir.path(), "s1", Some(-0.1));
    let raw_b = photo_on_disk(dir.path(), "s2", Some(-0.2));
    let raw_c = photo_on_disk(dir.path(), "s3", Some(-0.3));
    let prior_b = std::fs::read(raw_b.with_extension("xmp")).unwrap();

    let plan = plan_for(
        &[("s1", &raw_a), ("s2", &raw_b), ("s3", &raw_c)],
        &[verdict(0.1), verdict(0.2), verdict(0.3)],
    );
    let mut journal = MemoryJournal::default();
    assert_eq!(commit_batch(&plan, &mut journal, &stamp(1)).applied, 3);

    let subset = vec!["s2".to_string(), "ghost".to_string()];
    let partial = rollback_batch(
        &mut journal,
        "batch-001",
        Some(&subset),
        "2026-07-06T01:00:00Z",
    )
    .unwrap();
    assert_eq!(partial.restored, 1);
    assert_eq!(std::fs::read(raw_b.with_extension("xmp")).unwrap(), prior_b);
    assert!(
        partial.photos.iter().any(|photo| {
            photo.photo == "ghost" && photo.skip == Some(RollbackSkip::NotInBatch)
        })
    );
    // The others are still applied.
    for raw in [&raw_a, &raw_c] {
        assert!(
            redlnx_xmp::parse_xmp(&raw.with_extension("xmp"))
                .unwrap()
                .record
                .is_some()
        );
    }

    // Total rollback afterwards: the subset photo is already done.
    let total = rollback_batch(&mut journal, "batch-001", None, "2026-07-06T02:00:00Z").unwrap();
    assert_eq!(total.restored, 2);
    assert!(total.photos.iter().any(|photo| {
        photo.photo == "s2" && photo.skip == Some(RollbackSkip::AlreadyRolledBack)
    }));
}
