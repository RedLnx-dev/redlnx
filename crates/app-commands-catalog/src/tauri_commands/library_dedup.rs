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

//! "Optimize catalog": exact-duplicate dedup commands. The group query and the
//! PG membership merge live in `redlnx-catalog::dedup`, the sidecar union in
//! `redlnx-engine::dedup_merge`; this layer owns the journal adapter, the
//! system-trash step (never a direct unlink) and the resumable batch worker
//! (`JobKind::Dedup`, `library-dedup-progress` events), paused like the
//! fingerprint backfill.

use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::batch_journal::{BatchJournalRow, JournalStatus as DbStatus};
use redlnx_catalog::{DuplicateGroup, DuplicateReport, PgPool, Store};
use redlnx_engine::batch_commit::{BatchJournal, CommitStamp, JournalEntry, JournalError};
use redlnx_engine::dedup_merge::merge_group_sidecars;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::Emitter;
use tokio::runtime::Runtime;
use uuid::Uuid;

use super::job_control::JobControl;

const PROGRESS_EVENT: &str = "library-dedup-progress";

fn control() -> &'static JobControl<DedupBatchProgress> {
    static CONTROL: JobControl<DedupBatchProgress> = JobControl::new();
    &CONTROL
}

/// Recap of ONE group merged onto its keeper (the confirm dialog's numbers).
#[derive(Debug, Clone, Serialize)]
pub struct DedupMergeRecap {
    pub absorbed_assets: usize,
    pub reclaimed_bytes: i64,
    /// Files (raw copies + their sidecars) moved to the system trash.
    pub trashed_files: usize,
    /// Per-file trash failures. The asset rows are already merged, so a
    /// leftover file re-registers at the next scan and its group resurfaces.
    pub trash_failures: Vec<String>,
    /// Whether the keeper sidecar was rewritten with merged fields.
    pub sidecar_merged: bool,
    /// Duplicate files left where they are: on a memory card or a network
    /// drive, where there is no system trash to move them to.
    pub left_in_place: usize,
}

/// Live snapshot of the batch pass for the status bus.
#[derive(Debug, Clone, Serialize)]
pub struct DedupBatchProgress {
    /// `dedup` while running, `done` at exhaustion, `paused` on pause,
    /// `error` on failure.
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub reclaimed_bytes: i64,
    pub trashed_files: i64,
    pub failed_groups: i64,
    /// Files left where they are (see [`DedupMergeRecap::left_in_place`]).
    #[serde(default)]
    pub left_in_place: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DedupBatchStatus {
    pub running: bool,
    pub last: Option<DedupBatchProgress>,
}

/// The engine's sync journal port over the PG rows (same adapter shape as
/// `crates/catalog/tests/batch_journal.rs`).
struct StoreJournal<'a> {
    runtime: &'a Runtime,
    store: &'a Store,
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
        self.db(self.store.journal_mark_committed(batch_id, asset_id))
    }

    fn mark_aborted(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        self.db(self.store.journal_mark_aborted(batch_id, asset_id))
    }

    fn entries(&mut self, _batch_id: &str) -> Result<Vec<JournalEntry>, JournalError> {
        Err(JournalError(
            "dedup drives pending + committed only".to_string(),
        ))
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

/// The duplicate-groups view payload (headline number + per-copy paths).
#[tauri::command]
pub async fn library_dedup_groups() -> Result<DuplicateReport, String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .duplicate_groups()
        .await
        .map_err(|error| error.to_string())
}

/// Merge the groups of `keeper_asset_ids`, each onto the copy named, on a
/// resumable background worker: one group per step, pause between groups,
/// progress on `library-dedup-progress`. An explicit choice may cross
/// volumes: the review asked for it group by group, through its folder pair.
#[tauri::command]
pub async fn library_dedup_merge_groups(
    app: tauri::AppHandle,
    keeper_asset_ids: Vec<String>,
) -> Result<(), String> {
    let keepers = keeper_asset_ids
        .iter()
        .map(|id| {
            id.parse()
                .map_err(|error| format!("keeper asset id: {error}"))
        })
        .collect::<Result<Vec<Uuid>, String>>()?;
    start_batch(app, keepers).await
}

async fn start_batch(app: tauri::AppHandle, keepers: Vec<Uuid>) -> Result<(), String> {
    let control = control();
    if control.set_running(true) {
        return Err("dedup batch already running".to_string());
    }
    control.clear_pause();
    let database_url = match super::library::library_database_url().await {
        Ok(url) => url,
        Err(error) => {
            control.set_running(false);
            return Err(error);
        }
    };
    std::thread::Builder::new()
        .name("library-dedup".to_string())
        .spawn(move || {
            let control = self::control();
            if let Err(message) = run_batch_thread(&database_url, &app, keepers) {
                tracing::error!(error = %message, "library dedup batch failed");
                let _ = app.emit(
                    PROGRESS_EVENT,
                    serde_json::json!({ "phase": "error", "message": message }),
                );
            }
            control.set_running(false);
        })
        .map_err(|error| {
            control.set_running(false);
            format!("dedup thread: {error}")
        })?;
    Ok(())
}

/// Cooperative pause at the next group boundary (everything already merged
/// is durable; the remaining groups are still in the query).
#[tauri::command]
pub fn library_dedup_pause() {
    control().request_pause();
}

/// Whether the exact-dedup batch worker is running (guard shared with the
/// near-dup merge so two writers never overlap).
pub(crate) fn batch_running() -> bool {
    control().is_running()
}

#[tauri::command]
pub fn library_dedup_progress() -> DedupBatchStatus {
    let control = control();
    DedupBatchStatus {
        running: control.is_running(),
        last: control.last_cloned(),
    }
}

fn run_batch_thread(
    database_url: &str,
    app: &tauri::AppHandle,
    keepers: Vec<Uuid>,
) -> Result<(), String> {
    let _quota = governor().acquire_blocking(JobKind::Dedup)?;
    let control = self::control();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("dedup runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("dedup pool: {error}"))?;
    let store = Store::new(pool.clone())
        .with_collateral_placement(redlnx_app::collateral::saved_placement());

    let mut progress = DedupBatchProgress {
        phase: "dedup".to_string(),
        done: 0,
        total: keepers.len() as i64,
        reclaimed_bytes: 0,
        trashed_files: 0,
        failed_groups: 0,
        left_in_place: 0,
    };
    let emit = |progress: &DedupBatchProgress| {
        control.set_last(progress.clone());
        let _ = app.emit(PROGRESS_EVENT, progress);
    };
    emit(&progress);

    let mut paused = false;
    for keeper in keepers {
        if control.pause_requested() {
            paused = true;
            break;
        }
        // Re-derive the group at merge time: the review may be minutes old.
        let fresh = runtime
            .block_on(store.duplicate_group_for_asset(keeper))
            .map_err(|error| error.to_string())?;
        let Some(fresh) = fresh else {
            progress.done += 1;
            emit(&progress);
            continue;
        };
        match merge_one_group(&runtime, &store, &fresh, keeper) {
            Ok(recap) => {
                progress.reclaimed_bytes += recap.reclaimed_bytes;
                progress.trashed_files += recap.trashed_files as i64;
                progress.left_in_place += recap.left_in_place as i64;
                if !recap.trash_failures.is_empty() {
                    tracing::warn!(
                        failures = recap.trash_failures.len(),
                        "dedup batch: some duplicates could not be trashed"
                    );
                }
            }
            Err(error) => {
                progress.failed_groups += 1;
                tracing::error!(error = %error, "dedup batch: group merge failed");
            }
        }
        progress.done += 1;
        emit(&progress);
    }

    progress.phase = if paused { "paused" } else { "done" }.to_string();
    emit(&progress);
    runtime.block_on(pool.close());
    Ok(())
}

/// One group, in order: journal, merged keeper sidecar, PG membership merge
/// (and canonical collection re-emit), duplicates to the system trash (per
/// file, failures reported), recap. The near-dup review's per-group merge
/// reuses it.
pub(crate) fn merge_one_group(
    runtime: &Runtime,
    store: &Store,
    group: &DuplicateGroup,
    keeper: Uuid,
) -> Result<DedupMergeRecap, String> {
    let keeper_copy = group
        .copies
        .iter()
        .find(|copy| copy.asset_id == keeper)
        .ok_or_else(|| "keeper is not part of the duplicate group".to_string())?;
    let donor_raws: Vec<PathBuf> = group
        .copies
        .iter()
        .filter(|copy| copy.asset_id != keeper)
        .map(|copy| PathBuf::from(&copy.path))
        .collect();
    let donor_assets: Vec<Uuid> = group
        .copies
        .iter()
        .filter(|copy| copy.asset_id != keeper)
        .map(|copy| copy.asset_id)
        .collect();

    let outcome = {
        let mut journal = StoreJournal { runtime, store };
        merge_group_sidecars(
            Path::new(&keeper_copy.path),
            &donor_raws,
            &mut journal,
            &CommitStamp::generate(),
        )?
    };
    // A keeper saved in RedLnx opens from the catalog: the merged develop
    // goes there too.
    if outcome.wrote {
        let written = [(keeper_copy.path.clone(), outcome.keeper_xmp.clone())];
        if let Err(error) =
            runtime.block_on(store.take_batch_sidecars(&written, chrono::Utc::now()))
        {
            tracing::warn!(%error, "merged sidecar written to the XMP, not to the catalog develop");
        }
    }

    let absorb = runtime
        .block_on(store.absorb_duplicate_assets(keeper, &donor_assets))
        .map_err(|error| error.to_string())?;
    let collections_dir = super::library_collections::collections_dir();
    runtime
        .block_on(store.reemit_collections_for_assets(&collections_dir, &[keeper]))
        .map_err(|error| error.to_string())?;

    let mut trashed_files = 0usize;
    let mut left_in_place = 0usize;
    let mut trash_failures = Vec::new();
    let mounts = redlnx_catalog::media_watcher::mounted_volume_info();
    let trash_targets = absorb
        .removed_files
        .iter()
        .map(|file| PathBuf::from(&file.path))
        .chain(outcome.donor_sidecars.iter().cloned());
    for target in trash_targets {
        if !target.exists() {
            continue;
        }
        if !trash_safe(&mounts, &target) {
            left_in_place += 1;
            continue;
        }
        match trash::delete(&target) {
            Ok(()) => trashed_files += 1,
            Err(error) => trash_failures.push(format!("{}: {error}", target.display())),
        }
    }

    Ok(DedupMergeRecap {
        absorbed_assets: absorb.absorbed_assets,
        reclaimed_bytes: absorb.reclaimed_bytes,
        trashed_files,
        trash_failures,
        sidecar_merged: outcome.wrote,
        left_in_place,
    })
}

/// Whether a duplicate file may go to the system trash. A memory card (a
/// removable volume, or `DCIM` at a volume's root — a card reader can present
/// itself as a fixed disk), a network share, or a volume the OS does not list
/// is left alone: Windows has no recycle bin there, so "trash" would be a
/// permanent delete. The copy leaves the catalog either way.
fn trash_safe(mounts: &[redlnx_catalog::media_watcher::VolumeInfo], path: &Path) -> bool {
    use redlnx_app::volume_kind::{VolumeKind, classify};
    let volume = redlnx_catalog::availability::volume_root(
        &redlnx_catalog::availability::availability_volume(path),
    );
    let on_card = path
        .strip_prefix(&volume)
        .ok()
        .and_then(|rest| rest.components().next())
        .is_some_and(|first| first.as_os_str().eq_ignore_ascii_case("DCIM"));
    !on_card
        && mounts
            .iter()
            .find(|mount| path.starts_with(&mount.mount_path))
            .is_some_and(|mount| {
                matches!(
                    classify(&mount.mount_path, mount.removable, &mount.file_system),
                    VolumeKind::Internal | VolumeKind::External
                )
            })
}
