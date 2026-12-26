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

//! `commit_batch`, its journal and `rollback_batch`: the only writer of
//! apply-by-pack.
//!
//! The commit applies the plan and never recomputes: an entry whose sidecar
//! changed after `plan_batch` (fingerprint mismatch) is skipped with a report.
//!
//! Write order per photo (D3), no exception:
//! 1. snapshot the prior sidecar into the journal as `pending`, durable before
//!    the canonical is touched;
//! 2. write the new sidecar via `atomic_write_canonical` (the apply happened
//!    once it is in the XMP);
//! 3. mark the journal row `committed`.
//!
//! [`resume_batch`] converges a crash in any window by comparing the batch on
//! the sidecar's record with the `pending` rows: this batch finalizes (crash
//! between 2 and 3), another or none aborts (crash before 2).
//!
//! Rollback restores the journaled prior byte-stream, byte-identical (a
//! promise on canonical files, never on pixels). Selective per subset, total by
//! default; history is never deleted. A photo rewritten by a newer batch is
//! still restored, last write wins, with a warning (D6).
//!
//! The journal port ([`BatchJournal`]) is sync and dumb: production drives
//! `redlnx-catalog::batch_journal` through a block_on adapter (reference wiring
//! in `crates/catalog/tests/batch_journal.rs`).

use std::path::{Path, PathBuf};

use redlnx_common::AppliedByProvenance;
use serde::{Deserialize, Serialize};

use crate::batch_plan::{BatchPlan, PlanEntry, PlanPhotoId, PlanSource};
use crate::predict_style::StyleDecision;
use redlnx_core::photo_files::RawSidecarOwners;
use redlnx_xmp::{claim_locked, existing_sidecar_path, writable_sidecar_path};

/// Journal-side status of one photo's apply (mirrors
/// `redlnx-catalog::batch_journal::JournalStatus`, migration `0008`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalStatus {
    Pending,
    Committed,
    Aborted,
}

/// One journal entry as the engine sees it. `provenance` carries the
/// `batch_id` and `ts` the commit also puts on the sidecar's record.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalEntry {
    pub asset_id: PlanPhotoId,
    pub xmp_path: PathBuf,
    /// Full pre-write sidecar bytes; `None` = no sidecar existed (rollback
    /// removes the file). Bytes, not text, for byte-identical restore.
    pub prior_xmp: Option<Vec<u8>>,
    /// Parsed prior develop state, best-effort (inspection only).
    pub prior_state: Option<serde_json::Value>,
    /// The develop state the commit wrote (adjustments + marker).
    pub applied_state: serde_json::Value,
    pub provenance: AppliedByProvenance,
    pub status: JournalStatus,
    pub rolled_back_at: Option<String>,
}

/// Journal port error: the engine only needs to report it, never inspect it.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalError(pub String);

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "journal error: {}", self.0)
    }
}

impl std::error::Error for JournalError {}

/// The journal port the commit drives (PG in production, in-memory in tests).
/// Order and repair semantics live in the engine; implementations only move rows.
pub trait BatchJournal {
    /// Step 1: persist the pre-write snapshot as pending. Must be durable
    /// before returning: the canonical is overwritten right after.
    fn record_pending(&mut self, entry: &JournalEntry) -> Result<(), JournalError>;
    /// D3 step 3: finalize after the sidecar write.
    fn mark_committed(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError>;
    /// Resume found no marker in the sidecar: the apply never happened.
    fn mark_aborted(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError>;
    /// All entries of one batch, deterministic order.
    fn entries(&mut self, batch_id: &str) -> Result<Vec<JournalEntry>, JournalError>;
    /// Stamp one entry rolled back (history is never deleted).
    fn mark_rolled_back(
        &mut self,
        batch_id: &str,
        asset_id: &str,
        rolled_back_at: &str,
    ) -> Result<(), JournalError>;
}

/// Commit identity, minted once per commit and stamped into every sidecar
/// record and journal row of the batch. The clock lives here, never in the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitStamp {
    pub batch_id: String,
    pub ts: String,
}

impl CommitStamp {
    /// Production stamp: fresh UUID + wall-clock RFC3339. Tests construct
    /// explicit stamps instead.
    pub fn generate() -> Self {
        CommitStamp {
            batch_id: uuid::Uuid::new_v4().to_string(),
            ts: chrono::Utc::now().to_rfc3339(),
        }
    }
}

/// Per-photo commit outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CommitOutcome {
    Applied,
    /// The plan abstained — the bridge never writes blind.
    SkippedAbstain {
        reason: String,
    },
    /// Sidecar changed after the plan (fingerprint mismatch): skipped.
    SkippedStale,
    /// I/O or journal failure; `resume_batch` converges whatever half-state
    /// the failure left behind.
    Failed {
        error: String,
        #[serde(default)]
        published: bool,
        #[serde(default)]
        durability_uncertain: bool,
    },
}

impl CommitOutcome {
    fn failed(error: impl ToString) -> Self {
        Self::Failed {
            error: error.to_string(),
            published: false,
            durability_uncertain: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoCommitReport {
    pub photo: PlanPhotoId,
    pub xmp_path: String,
    pub outcome: CommitOutcome,
    /// The earlier batch whose marker the prior sidecar carried. The prior
    /// state is journaled like any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlapped_batch: Option<String>,
}

/// `commit_batch` return value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchReport {
    pub batch_id: String,
    pub ts: String,
    pub applied: usize,
    pub skipped_stale: usize,
    pub skipped_abstain: usize,
    pub failed: usize,
    /// Photos with an `overlapped_batch`, declared, never hidden.
    #[serde(default)]
    pub overlapped: usize,
    /// Other non-fatal conditions, declared, never hidden.
    pub warnings: Vec<String>,
    pub photos: Vec<PhotoCommitReport>,
}

/// Crash-injection points: stop the per-photo commit right after the named
/// step, leaving disk and journal as a kill would. Test-only; production
/// passes `None`.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommitAbort {
    /// Journal snapshot persisted (pending), sidecar NOT written.
    AfterSnapshot,
    /// Sidecar written, journal row not finalized: the crash window `resume_batch` repairs.
    AfterXmp,
}

/// Applies the plan photo by photo in D3 order; one failing photo never blocks
/// the rest.
pub fn commit_batch(
    plan: &BatchPlan,
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
) -> BatchReport {
    commit_photos(plan, journal, stamp, None, &mut |_| {})
}

/// [`commit_batch`], `on_photo` hearing each photo of the plan once done.
pub fn commit_batch_watched(
    plan: &BatchPlan,
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
    on_photo: &mut dyn FnMut(&Path),
) -> BatchReport {
    commit_photos(plan, journal, stamp, None, on_photo)
}

#[cfg_attr(not(test), allow(dead_code))]
fn commit_batch_with_abort(
    plan: &BatchPlan,
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
    abort: Option<(&str, CommitAbort)>,
) -> BatchReport {
    commit_photos(plan, journal, stamp, abort, &mut |_| {})
}

// The real protocol, so the failpoint exercises production code. `abort` =
// (photo id, point): the commit stops mid-photo as a crash would.
fn commit_photos(
    plan: &BatchPlan,
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
    abort: Option<(&str, CommitAbort)>,
    on_photo: &mut dyn FnMut(&Path),
) -> BatchReport {
    let mut photos = Vec::with_capacity(plan.entries.len());
    let mut owners = RawSidecarOwners::default();
    let mut destinations = std::collections::HashSet::new();
    let collision = plan.entries.iter().find_map(|entry| {
        if owners.owns_sidecar_of(Path::new(&entry.raw_path)) {
            return None;
        }
        let path = writable_sidecar_path(Path::new(&entry.raw_path));
        match redlnx_common::canonical_io::canonical_path_key(&path) {
            Ok(key) => (!destinations.insert(key))
                .then(|| format!("duplicate sidecar destination: {}", path.display())),
            Err(error) => Some(format!(
                "cannot validate destination {}: {error}",
                path.display()
            )),
        }
    });
    for entry in &plan.entries {
        let photo_abort = abort
            .filter(|(photo, _)| *photo == entry.photo)
            .map(|(_, point)| point);
        let mut overlapped_batch = None;
        let (xmp_path, outcome) = if let Some(error) = &collision {
            (
                writable_sidecar_path(Path::new(&entry.raw_path)),
                CommitOutcome::failed(error),
            )
        } else if owners.owns_sidecar_of(Path::new(&entry.raw_path)) {
            (
                writable_sidecar_path(Path::new(&entry.raw_path)),
                CommitOutcome::failed("a RAW beside this photo owns its XMP sidecar"),
            )
        } else {
            commit_photo(
                plan,
                entry,
                journal,
                stamp,
                photo_abort,
                &mut overlapped_batch,
            )
        };
        photos.push(PhotoCommitReport {
            photo: entry.photo.clone(),
            xmp_path: xmp_path.to_string_lossy().into_owned(),
            outcome,
            overlapped_batch,
        });
        on_photo(Path::new(&entry.raw_path));
        if photo_abort.is_some() {
            break; // the simulated crash kills the whole commit
        }
    }
    let count = |target: fn(&CommitOutcome) -> bool| {
        photos.iter().filter(|photo| target(&photo.outcome)).count()
    };
    BatchReport {
        batch_id: stamp.batch_id.clone(),
        ts: stamp.ts.clone(),
        applied: count(|outcome| matches!(outcome, CommitOutcome::Applied)),
        skipped_stale: count(|outcome| matches!(outcome, CommitOutcome::SkippedStale)),
        skipped_abstain: count(|outcome| matches!(outcome, CommitOutcome::SkippedAbstain { .. })),
        failed: count(|outcome| matches!(outcome, CommitOutcome::Failed { .. })),
        overlapped: photos
            .iter()
            .filter(|photo| photo.overlapped_batch.is_some())
            .count(),
        warnings: Vec::new(),
        photos,
    }
}

/// One photo, D3 order. Returns the resolved sidecar path with the outcome.
fn commit_photo(
    plan: &BatchPlan,
    entry: &PlanEntry,
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
    abort: Option<CommitAbort>,
    overlapped_batch: &mut Option<String>,
) -> (PathBuf, CommitOutcome) {
    let raw_path = Path::new(&entry.raw_path);
    let xmp_path = writable_sidecar_path(raw_path);

    if let StyleDecision::Abstain { reason } = &entry.verdict.decision {
        return (
            xmp_path,
            CommitOutcome::SkippedAbstain {
                reason: reason.clone(),
            },
        );
    }

    let guard = match redlnx_common::canonical_io::lock_canonical_path(&xmp_path) {
        Ok(guard) => guard,
        Err(error) => return (xmp_path, CommitOutcome::failed(error)),
    };
    // The one it reads now: shared with a namesake until the write.
    let read_path = existing_sidecar_path(raw_path).unwrap_or_else(|| xmp_path.clone());
    let prior_xmp = match read_prior(&read_path) {
        Ok(prior) => prior,
        Err(error) => return (xmp_path, CommitOutcome::failed(error)),
    };
    // Stale-plan gate on the snapshot itself, the plan's fingerprint of the
    // same file; `None == None` covers a photo still without sidecar.
    let fingerprint = prior_xmp
        .as_deref()
        .map(redlnx_core::content_identity::fingerprint_bytes_tagged);
    if fingerprint != entry.sidecar_fingerprint {
        return (xmp_path, CommitOutcome::SkippedStale);
    }
    // Parsed BEFORE the write: the prior's batch is the overlap evidence,
    // and its state feeds the journal's inspection column.
    let prior_parsed = prior_xmp
        .as_ref()
        .and_then(|_| redlnx_xmp::parse_xmp(&read_path).ok());
    *overlapped_batch = prior_parsed
        .as_ref()
        .and_then(|parsed| parsed.record.as_ref()?.batch_id())
        .filter(|batch| *batch != stamp.batch_id)
        .map(str::to_string);

    let adjustments = committed_adjustments(plan, entry, stamp);
    let applied_state = match serde_json::to_value(&adjustments) {
        Ok(value) => value,
        Err(error) => {
            return (xmp_path, CommitOutcome::failed(error));
        }
    };

    // D3 step 1: snapshot journaled (pending) BEFORE the canonical is touched.
    let journal_entry = JournalEntry {
        asset_id: entry.photo.clone(),
        xmp_path: xmp_path.clone(),
        prior_state: prior_parsed
            .as_ref()
            .and_then(|parsed| serde_json::to_value(parsed).ok()),
        prior_xmp,
        applied_state,
        provenance: plan.applied_by(entry, &stamp.batch_id, &stamp.ts),
        status: JournalStatus::Pending,
        rolled_back_at: None,
    };
    if let Err(error) = journal.record_pending(&journal_entry) {
        return (xmp_path, CommitOutcome::failed(error));
    }
    if abort == Some(CommitAbort::AfterSnapshot) {
        return (
            xmp_path,
            CommitOutcome::failed("injected crash after snapshot"),
        );
    }

    // Step 2: the canonical, atomic and durable. External writers ignore our
    // lock: recheck after the journal call that the file still holds the
    // snapshot's bytes (not a filesystem CAS).
    if read_prior(&read_path).ok().as_ref() != Some(&journal_entry.prior_xmp) {
        return (xmp_path, CommitOutcome::SkippedStale);
    }
    if let Err(error) = claim_locked(raw_path, &guard) {
        return (xmp_path, CommitOutcome::failed(error));
    }
    if let Err(error) = redlnx_xmp::XmpWriter::new().write_locked(&guard, &adjustments) {
        // Keep pending: resume inspects the canonical marker, including when
        // publication succeeded but the directory sync failed.
        let published = matches!(&error, redlnx_common::PhotoStyleError::Io(io) if redlnx_common::canonical_io::was_published(io));
        return (
            xmp_path,
            CommitOutcome::Failed {
                error: error.to_string(),
                published,
                durability_uncertain: published,
            },
        );
    }
    if abort == Some(CommitAbort::AfterXmp) {
        return (
            xmp_path,
            CommitOutcome::Failed {
                error: "injected crash after sidecar write".to_string(),
                published: true,
                durability_uncertain: false,
            },
        );
    }

    // Step 3. On failure the canonical is ahead and the row pending: the
    // window `resume_batch` repairs.
    if let Err(error) = journal.mark_committed(&stamp.batch_id, &entry.photo) {
        return (
            xmp_path,
            CommitOutcome::Failed {
                error: format!("sidecar written, journal finalize failed: {error}"),
                published: true,
                durability_uncertain: false,
            },
        );
    }
    (xmp_path, CommitOutcome::Applied)
}

/// The develop the commit writes for `entry`: its record names the batch,
/// its clock, what the style's learned correction and the job added (its
/// shift) and the photo's light the style read. A style writes every lever; a
/// fixed preset's write is the one its planner left for the levers it moved,
/// or an empty one when it moved none: the sidecar always names the batch that
/// wrote it last.
pub fn committed_adjustments(
    plan: &BatchPlan,
    entry: &PlanEntry,
    stamp: &CommitStamp,
) -> redlnx_common::DevelopSettings {
    let mut adjustments = entry.verdict.adjustments.clone();
    let (by, every_lever) = (plan.writer(entry), plan.source == PlanSource::Predicted);
    let record = adjustments.record.get_or_insert_default();
    let planned = matches!(record.writes.last(), Some(w) if w.by == by && w.batch_id.is_none());
    if every_lever || !planned {
        crate::develop_record::stamp(&mut adjustments, by, |_| every_lever);
    }
    if let Some(write) = adjustments
        .record
        .as_mut()
        .and_then(|r| r.writes.last_mut())
    {
        write.batch_id = Some(stamp.batch_id.clone());
        write.ts = Some(stamp.ts.clone());
        write.shift = entry.verdict.shift.clone();
        write.light = entry.verdict.light.clone();
    }
    adjustments
}

fn read_prior(xmp_path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(xmp_path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot snapshot prior sidecar: {error}")),
    }
}

/// Post-crash convergence report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResumeReport {
    pub batch_id: String,
    /// Pending rows whose sidecar carries this batch's marker (crash between
    /// write and finalize): finalized.
    pub finalized: usize,
    /// Pending rows whose sidecar lacks the marker (apply never reached the
    /// canonical): aborted, nothing to undo.
    pub aborted: usize,
}

/// Converge every `pending` row of a crashed batch by comparing the batch on
/// the sidecar's record with the journal. Idempotent: a clean batch reports zeros.
pub fn resume_batch(
    journal: &mut dyn BatchJournal,
    batch_id: &str,
) -> Result<ResumeReport, JournalError> {
    let mut finalized = 0;
    let mut aborted = 0;
    for entry in journal.entries(batch_id)? {
        if entry.status != JournalStatus::Pending {
            continue;
        }
        let _guard = redlnx_common::canonical_io::lock_canonical_path(&entry.xmp_path)
            .map_err(|error| JournalError(error.to_string()))?;
        let sidecar = redlnx_xmp::parse_xmp(&entry.xmp_path).ok();
        let sidecar_batch = sidecar.as_ref().and_then(|a| a.record.as_ref()?.batch_id());
        if sidecar_batch == Some(batch_id) {
            journal.mark_committed(batch_id, &entry.asset_id)?;
            finalized += 1;
        } else {
            journal.mark_aborted(batch_id, &entry.asset_id)?;
            aborted += 1;
        }
    }
    Ok(ResumeReport {
        batch_id: batch_id.to_string(),
        finalized,
        aborted,
    })
}

/// Why a photo was not restored by [`rollback_batch`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RollbackSkip {
    /// Asked for in the subset, but this batch never journaled it.
    NotInBatch,
    /// Already rolled back by a previous call.
    AlreadyRolledBack,
    /// Row still `pending` — run [`resume_batch`] first.
    PendingUnresolved,
    /// Row `aborted`: the apply never happened, nothing to undo.
    Aborted,
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoRollbackReport {
    pub photo: PlanPhotoId,
    pub skip: Option<RollbackSkip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RollbackReport {
    pub batch_id: String,
    pub restored: usize,
    pub skipped: usize,
    /// A newer batch rewrote the photo; the rollback still restored this
    /// batch's prior (last write wins).
    pub warnings: Vec<String>,
    pub photos: Vec<PhotoRollbackReport>,
}

/// Roll a batch, or only `subset`, back to the journaled prior: the snapshot
/// byte-stream via `atomic_write_canonical`, or sidecar removal when there was
/// none. Rows are stamped `rolled_back_at`, never deleted.
pub fn rollback_batch(
    journal: &mut dyn BatchJournal,
    batch_id: &str,
    subset: Option<&[PlanPhotoId]>,
    rolled_back_at: &str,
) -> Result<RollbackReport, JournalError> {
    let entries = journal.entries(batch_id)?;
    let mut warnings = Vec::new();
    let mut photos = Vec::new();

    if let Some(subset) = subset {
        for asked in subset {
            if !entries.iter().any(|entry| &entry.asset_id == asked) {
                photos.push(PhotoRollbackReport {
                    photo: asked.clone(),
                    skip: Some(RollbackSkip::NotInBatch),
                });
            }
        }
    }

    for entry in &entries {
        if let Some(subset) = subset
            && !subset.contains(&entry.asset_id)
        {
            continue;
        }
        let skip = rollback_photo(entry, journal, batch_id, rolled_back_at, &mut warnings);
        photos.push(PhotoRollbackReport {
            photo: entry.asset_id.clone(),
            skip,
        });
    }

    Ok(RollbackReport {
        batch_id: batch_id.to_string(),
        restored: photos.iter().filter(|photo| photo.skip.is_none()).count(),
        skipped: photos.iter().filter(|photo| photo.skip.is_some()).count(),
        warnings,
        photos,
    })
}

/// One photo's restore; `None` = restored, `Some(skip)` = why not.
fn rollback_photo(
    entry: &JournalEntry,
    journal: &mut dyn BatchJournal,
    batch_id: &str,
    rolled_back_at: &str,
    warnings: &mut Vec<String>,
) -> Option<RollbackSkip> {
    let _guard = match redlnx_common::canonical_io::lock_canonical_path(&entry.xmp_path) {
        Ok(guard) => guard,
        Err(error) => {
            return Some(RollbackSkip::Failed {
                error: error.to_string(),
            });
        }
    };
    if entry.rolled_back_at.is_some() {
        return Some(RollbackSkip::AlreadyRolledBack);
    }
    match entry.status {
        JournalStatus::Pending => return Some(RollbackSkip::PendingUnresolved),
        JournalStatus::Aborted => return Some(RollbackSkip::Aborted),
        JournalStatus::Committed => {}
    }

    // Another batch on the record means a newer write: proceed (last write
    // wins) with a warning.
    let current = redlnx_xmp::parse_xmp(&entry.xmp_path).ok();
    if current.as_ref().and_then(|a| a.record.as_ref()?.batch_id()) != Some(batch_id) {
        warnings.push(format!(
            "photo {}: sidecar was rewritten after batch {batch_id}; rollback overwrote the newer state (last write wins)",
            entry.asset_id
        ));
    }

    let restore = match &entry.prior_xmp {
        Some(bytes) => redlnx_common::canonical_io::atomic_write_canonical(&entry.xmp_path, bytes),
        None => match std::fs::remove_file(&entry.xmp_path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    };
    if let Err(error) = restore {
        return Some(RollbackSkip::Failed {
            error: error.to_string(),
        });
    }

    if let Err(error) = journal.mark_rolled_back(batch_id, &entry.asset_id, rolled_back_at) {
        return Some(RollbackSkip::Failed {
            error: error.to_string(),
        });
    }
    None
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build adjustments field-by-field
#[path = "batch_commit_tests.rs"]
mod tests;
