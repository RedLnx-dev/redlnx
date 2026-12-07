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

//! Batch journal integration: the engine's `commit_batch` / `resume_batch` /
//! `rollback_batch` against the real `batch_apply_journal` table on an
//! ephemeral embedded PostgreSQL, with synthetic sidecars on a tempdir.
//!
//! `StoreJournal` wires the engine's sync [`BatchJournal`] port over the async
//! catalog row ops: a dedicated tokio runtime, `block_on` per call.
#![allow(clippy::field_reassign_with_default)] // fixtures build adjustments field-by-field

use std::path::{Path, PathBuf};

use redlnx_catalog::batch_journal::{BatchJournalRow, JournalStatus as DbStatus};
use redlnx_catalog::{Catalog, Store};
use redlnx_engine::batch_commit::{
    BatchJournal, CommitStamp, JournalEntry, JournalError, JournalStatus, commit_batch,
    resume_batch, rollback_batch,
};
use redlnx_engine::batch_plan::{BatchPlan, PLAN_SCHEMA_VERSION, PlanEntry, PlanSource};
use redlnx_engine::predict_style::{StyleDecision, StyleVerdict};
use tokio::runtime::Runtime;

/// The engine port over the PG rows: every call is one `block_on` on a
/// runtime the adapter owns (the engine side is sync by design).
struct StoreJournal<'a> {
    runtime: &'a Runtime,
    store: &'a Store,
    /// Injected failure on finalize: simulates the process dying between the
    /// sidecar write and the PG row — the §7 crash window — on the REAL spine.
    fail_mark_committed: bool,
}

impl StoreJournal<'_> {
    fn db<T>(
        &self,
        fut: impl Future<Output = redlnx_catalog::Result<T>>,
    ) -> Result<T, JournalError> {
        self.runtime
            .block_on(fut)
            .map_err(|error| JournalError(error.to_string()))
    }
}

impl BatchJournal for StoreJournal<'_> {
    fn record_pending(&mut self, entry: &JournalEntry) -> Result<(), JournalError> {
        let row = BatchJournalRow {
            batch_id: entry.provenance.batch_id.clone(),
            asset_id: entry.asset_id.clone(),
            xmp_path: entry.xmp_path.to_string_lossy().into_owned(),
            prior_xmp: entry.prior_xmp.clone(),
            prior_state: entry.prior_state.clone(),
            applied_state: entry.applied_state.clone(),
            pack_id: entry.provenance.pack_id.clone(),
            pack_hash: entry.provenance.pack_hash.clone(),
            model_id: entry.provenance.model_id.clone(),
            seam_version: entry.provenance.seam_version.clone(),
            confidence: entry.provenance.confidence,
            ts: entry.provenance.ts.clone(),
            status: DbStatus::Pending,
            rolled_back_at: None,
        };
        self.db(self.store.journal_record_pending(&row))
    }

    fn mark_committed(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        if self.fail_mark_committed {
            return Err(JournalError("injected crash before finalize".to_string()));
        }
        self.db(self.store.journal_mark_committed(batch_id, asset_id))
    }

    fn mark_aborted(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        self.db(self.store.journal_mark_aborted(batch_id, asset_id))
    }

    fn entries(&mut self, batch_id: &str) -> Result<Vec<JournalEntry>, JournalError> {
        let rows = self.db(self.store.journal_entries(batch_id))?;
        Ok(rows.into_iter().map(entry_from_row).collect())
    }

    fn mark_rolled_back(
        &mut self,
        batch_id: &str,
        asset_id: &str,
        rolled_back_at: &str,
    ) -> Result<(), JournalError> {
        self.db(self
            .store
            .journal_mark_rolled_back(batch_id, asset_id, rolled_back_at))
    }
}

fn entry_from_row(row: BatchJournalRow) -> JournalEntry {
    JournalEntry {
        asset_id: row.asset_id,
        xmp_path: PathBuf::from(row.xmp_path),
        prior_xmp: row.prior_xmp,
        prior_state: row.prior_state,
        applied_state: row.applied_state,
        provenance: redlnx_common::AppliedByProvenance {
            pack_id: row.pack_id,
            pack_hash: row.pack_hash,
            model_id: row.model_id,
            seam_version: row.seam_version,
            batch_id: row.batch_id,
            ts: row.ts,
            confidence: row.confidence,
        },
        status: match row.status {
            DbStatus::Pending => JournalStatus::Pending,
            DbStatus::Committed => JournalStatus::Committed,
            DbStatus::Aborted => JournalStatus::Aborted,
        },
        rolled_back_at: row.rolled_back_at,
    }
}

fn photo_on_disk(dir: &Path, id: &str, prior_exposure: f32) -> PathBuf {
    let raw = dir.join(format!("{id}.raf"));
    std::fs::write(&raw, b"raw-stand-in").unwrap();
    let mut prior = redlnx_common::DevelopSettings::default();
    prior.exposure = prior_exposure;
    redlnx_xmp::XmpWriter::new()
        .write(&raw.with_extension("xmp"), &prior)
        .unwrap();
    raw
}

fn plan_for(raws: &[(&str, &PathBuf)], exposure: f32) -> BatchPlan {
    let verdict = |_: &str| {
        let mut adjustments = redlnx_common::DevelopSettings::default();
        adjustments.exposure = exposure;
        StyleVerdict {
            adjustments,
            confidence: 1.0,
            decision: StyleDecision::Apply,
            shift: Default::default(),
            light: None,
        }
    };
    BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::FixedPreset,
        pack_id: "pack-pg-test".to_string(),
        pack_hash: "blake3:pg-test".to_string(),
        model_id: "model-pg-test".to_string(),
        seam_version: "lr-native-v0".to_string(),
        entries: raws
            .iter()
            .map(|(id, raw)| PlanEntry {
                photo: (*id).to_string(),
                raw_path: raw.to_string_lossy().into_owned(),
                verdict: verdict(id),
                // Same tagged-BLAKE3 evidence `plan_batch` records; the
                // commit recomputes it through the same core helper.
                sidecar_fingerprint: redlnx_core::content_identity::fingerprint_file_tagged(
                    &raw.with_extension("xmp"),
                )
                .ok(),
                group: "event-001".to_string(),
            })
            .collect(),
        groups: Vec::new(),
        work_anchors: 0,
    }
}
#[test]
#[ignore = "heavy-catalog"]
fn heavy_catalog_commit_crash_resume_rollback_on_real_pg() {
    let runtime = Runtime::new().expect("runtime");
    let catalog = runtime
        .block_on(Catalog::open(None))
        .expect("boot embedded catalog");
    let store = Store::new(catalog.pool().clone());
    let dir = tempfile::tempdir().unwrap();

    let raw_a = photo_on_disk(dir.path(), "pg-a", -0.4);
    let raw_b = photo_on_disk(dir.path(), "pg-b", -0.8);
    let prior_a = std::fs::read(raw_a.with_extension("xmp")).unwrap();
    let prior_b = std::fs::read(raw_b.with_extension("xmp")).unwrap();

    // --- Commit with an injected crash between XMP and PG-finalize on pg-b.
    let stamp = CommitStamp {
        batch_id: "pg-batch-001".to_string(),
        ts: "2026-07-06T10:00:00Z".to_string(),
    };
    // pg-a commits clean first (entries run in plan order), then the
    // injected failure hits pg-b's finalize: sidecar written, row pending.
    let mut clean = StoreJournal {
        runtime: &runtime,
        store: &store,
        fail_mark_committed: false,
    };
    let report_a = commit_batch(&plan_for(&[("pg-a", &raw_a)], 0.7), &mut clean, &stamp);
    assert_eq!(report_a.applied, 1);
    let mut crashing = StoreJournal {
        runtime: &runtime,
        store: &store,
        fail_mark_committed: true,
    };
    let report_b = commit_batch(&plan_for(&[("pg-b", &raw_b)], 0.7), &mut crashing, &stamp);
    assert_eq!(report_b.failed, 1, "finalize crash surfaces: {report_b:?}");

    // The §7 window, verified on the REAL rows: canonical ahead, row pending.
    let rows = runtime
        .block_on(store.journal_entries("pg-batch-001"))
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, DbStatus::Committed, "pg-a finalized");
    assert_eq!(rows[1].status, DbStatus::Pending, "pg-b caught mid-crash");
    assert!(
        redlnx_xmp::parse_xmp(&raw_b.with_extension("xmp"))
            .unwrap()
            .record
            .is_some(),
        "pg-b's sidecar IS written (canonical first)"
    );

    // --- Resume: the marker in the XMP is the pivot; the row finalizes.
    let mut journal = StoreJournal {
        runtime: &runtime,
        store: &store,
        fail_mark_committed: false,
    };
    let resume = resume_batch(&mut journal, "pg-batch-001").unwrap();
    assert_eq!((resume.finalized, resume.aborted), (1, 0));
    let rows = runtime
        .block_on(store.journal_entries("pg-batch-001"))
        .unwrap();
    assert!(rows.iter().all(|row| row.status == DbStatus::Committed));

    // --- Rollback, total: both sidecars byte-identical to the prior.
    let rollback =
        rollback_batch(&mut journal, "pg-batch-001", None, "2026-07-06T11:00:00Z").unwrap();
    assert_eq!(rollback.restored, 2, "{rollback:?}");
    assert_eq!(std::fs::read(raw_a.with_extension("xmp")).unwrap(), prior_a);
    assert_eq!(std::fs::read(raw_b.with_extension("xmp")).unwrap(), prior_b);
    let rows = runtime
        .block_on(store.journal_entries("pg-batch-001"))
        .unwrap();
    assert!(
        rows.iter().all(|row| row.rolled_back_at.is_some()),
        "history stamped, never deleted"
    );
}
