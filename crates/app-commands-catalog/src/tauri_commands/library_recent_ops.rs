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

//! Recent destructive operations and the one command that undoes or resumes
//! them, so an undo survives leaving the surface that produced it.
//!
//! The journals are the source of truth and this module never widens what they
//! say. It merges four of them (file operations and cleared Train selections
//! on disk, applied batches and lrcat sync runs in the catalog), states each
//! operation's capability, and refuses an action whose capability is gone: a
//! double undo is refused instead of running a second inverse.

use redlnx_catalog::{OpCapability, OperationSummary, Store};
use redlnx_engine::batch_commit::RollbackReport;
use serde::Serialize;
use uuid::Uuid;

use super::library::library_pool;
use super::library_fileops_apply::journal_dir;

/// Operations read per source before merging and paging: keeps the panel's
/// cost flat as the journals grow.
const SOURCE_CAP: usize = 200;

/// The page an action answers with, so acting and re-reading is one round trip.
const DEFAULT_PAGE: usize = 20;

/// One row of "Recent operations".
///
/// `id` (`<kind>:<key>`) is opaque to the UI, which acts through `capability`
/// instead of choosing a command itself.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentOperation {
    pub id: String,
    pub kind: String,
    pub op: String,
    pub target: String,
    pub photos: usize,
    pub failed: usize,
    pub failed_photos: Vec<FailedPhoto>,
    pub ts: String,
    pub status: String,
    pub capability: String,
    /// The action rewrites files that are on disk right now, so it must be
    /// confirmed. False only for a resume, which finishes what was already
    /// decided rather than reversing anything.
    pub confirm: bool,
    /// The undo copies bytes across a volume instead of renaming them: slow.
    pub crossed_volume: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedPhoto {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentOperations {
    pub operations: Vec<RecentOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rollback_report: Option<RollbackReport>,
    /// Rows the sources hold, capped at what was read (`SOURCE_CAP` each).
    pub total: usize,
}

fn tag<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn from_fileops(summary: &OperationSummary, dir: &std::path::Path) -> RecentOperation {
    let capability = tag(summary.capability);
    let failed_photos = if summary.failed > 0 {
        redlnx_catalog::read_journal(dir, summary.op_id)
            .map(|journal| {
                journal
                    .photos
                    .iter()
                    .filter_map(|photo| {
                        photo.error.as_ref().map(|error| FailedPhoto {
                            path: photo.source.to_string_lossy().into_owned(),
                            error: error.clone(),
                        })
                    })
                    .chain(journal.folder.iter().filter_map(|folder| {
                        folder.error.as_ref().map(|error| FailedPhoto {
                            path: folder.from.to_string_lossy().into_owned(),
                            error: error.clone(),
                        })
                    }))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    RecentOperation {
        id: format!("fileops:{}", summary.op_id),
        kind: "fileops".to_string(),
        op: tag(summary.op),
        target: summary.target.clone(),
        photos: summary.photos,
        failed: summary.failed,
        failed_photos,
        ts: summary.ts.to_rfc3339(),
        status: tag(summary.phase),
        confirm: summary.capability != OpCapability::Resume,
        crossed_volume: summary.crossed_volume,
        capability,
    }
}

fn from_batch(summary: &redlnx_catalog::BatchSummary) -> RecentOperation {
    // A batch is undoable while at least one committed row has not been rolled
    // back: `bridge::rollback` restores the journaled prior sidecar bytes, and
    // a batch already fully rolled back has nothing left to restore.
    let geotag = summary.pack_id == redlnx_app::gpx_geotag::GPX_PACK_ID;
    let total = summary.committed + if geotag { summary.pending } else { 0 };
    let undoable = total > 0 && summary.rolled_back < total;
    let partial = summary.rolled_back > 0 && undoable;
    RecentOperation {
        id: format!("batch:{}", summary.batch_id),
        kind: "batch".to_string(),
        op: if geotag { "gpxGeotag" } else { "batchApply" }.to_string(),
        target: if geotag {
            "GPX".into()
        } else {
            summary.pack_id.clone()
        },
        // A geotag undone before its sidecars were written leaves only aborted rows.
        photos: total.max(summary.rolled_back).max(0) as usize,
        // A geotag's pending rows are sidecars still being written, not failures.
        failed: if partial {
            (total - summary.rolled_back) as usize
        } else {
            0
        },
        failed_photos: Vec::new(),
        ts: summary.ts.clone(),
        status: if partial {
            "partially-rolled-back"
        } else if undoable {
            "committed"
        } else {
            "rolled-back"
        }
        .to_string(),
        capability: if undoable { "undo" } else { "none" }.to_string(),
        confirm: true,
        crossed_volume: false,
    }
}

/// An lrcat sync is reported, not acted on here: its undo stays in the sync
/// dialog, which knows which run is the last one applied.
fn from_lrcat_sync(summary: &redlnx_catalog::LrcatSyncRunSummary) -> RecentOperation {
    RecentOperation {
        id: format!("lrcatSync:{}", summary.run_id),
        kind: "lrcatSync".to_string(),
        op: "lrcatSync".to_string(),
        target: summary.label.clone(),
        photos: summary.photos,
        failed: usize::from(matches!(summary.status.as_str(), "failed" | "stale")),
        failed_photos: summary
            .error
            .iter()
            .map(|error| FailedPhoto {
                path: summary.path.clone(),
                error: error.clone(),
            })
            .collect(),
        ts: summary.ts.to_rfc3339(),
        status: summary.status.clone(),
        capability: "none".to_string(),
        confirm: false,
        crossed_volume: false,
    }
}

/// A cleared Train selection: undoable until its sources are ticked back.
fn from_train_clear(journal: &super::train_clear::TrainClearJournal) -> RecentOperation {
    // A folder's name is its path: the last segment says which one.
    let label = |source: &redlnx_catalog::TrainFlagRow| {
        std::path::Path::new(&source.name)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.name.clone())
    };
    let target = match journal.sources.as_slice() {
        [] => String::new(),
        [only] => label(only),
        [first, rest @ ..] => format!("{} +{}", label(first), rest.len()),
    };
    RecentOperation {
        id: format!("trainClear:{}", journal.op_id),
        kind: "trainClear".to_string(),
        op: "trainClear".to_string(),
        target,
        photos: journal.sources.len(),
        failed: 0,
        failed_photos: Vec::new(),
        ts: journal.ts.clone(),
        status: if journal.restored {
            "rolled-back"
        } else {
            "committed"
        }
        .to_string(),
        capability: if journal.restored { "none" } else { "undo" }.to_string(),
        confirm: false,
        crossed_volume: false,
    }
}

/// Read the journals, newest first.
///
/// A catalog failure drops only the catalog sources: the file operations on
/// disk stay listed and undoable.
async fn merged() -> Vec<RecentOperation> {
    let dir = journal_dir();
    let mut operations: Vec<RecentOperation> = tauri::async_runtime::spawn_blocking(move || {
        redlnx_catalog::recent_operations(&dir, 0, SOURCE_CAP)
            .iter()
            .map(|summary| from_fileops(summary, &dir))
            .collect()
    })
    .await
    .unwrap_or_default();
    let clears =
        tauri::async_runtime::spawn_blocking(|| super::train_clear::recent_clears(SOURCE_CAP))
            .await
            .unwrap_or_default();
    operations.extend(clears.iter().map(from_train_clear));
    if let Ok(pool) = library_pool().await {
        let store = Store::new(pool);
        if let Ok(batches) = store.journal_recent_batches(SOURCE_CAP as i64).await {
            operations.extend(batches.iter().map(from_batch));
        }
        if let Ok(runs) = store.recent_lrcat_sync_runs(SOURCE_CAP as i64).await {
            operations.extend(runs.iter().map(from_lrcat_sync));
        }
    }
    operations.sort_by(|left, right| right.ts.cmp(&left.ts).then_with(|| right.id.cmp(&left.id)));
    operations
}

fn page(operations: Vec<RecentOperation>, offset: usize, limit: usize) -> RecentOperations {
    let total = operations.len();
    RecentOperations {
        operations: operations.into_iter().skip(offset).take(limit).collect(),
        rollback_report: None,
        total,
    }
}

/// The list. Bounded and paged; `limit` is clamped so a caller cannot ask for
/// the whole history by passing a large number.
#[tauri::command]
pub async fn library_recent_operations(
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<RecentOperations, String> {
    let limit = limit.unwrap_or(DEFAULT_PAGE).clamp(1, SOURCE_CAP);
    Ok(page(merged().await, offset.unwrap_or(0), limit))
}

/// Re-read the operation and refuse when what is being asked for is no longer
/// what it can do.
///
/// The idempotency guard: the journal is read again because the operation may
/// have been undone, resumed or finished elsewhere since the UI fetched the
/// list, and acting on that stale row would run a second inverse.
async fn require_capability(id: &str, action: &str) -> Result<(String, String), String> {
    let (kind, key) = id
        .split_once(':')
        .ok_or_else(|| format!("unknown operation id: {id}"))?;
    let capability = match kind {
        "fileops" => {
            let op_id: Uuid = key
                .parse()
                .map_err(|error| format!("bad operation id: {error}"))?;
            let dir = journal_dir();
            let journal = redlnx_catalog::read_journal(&dir, op_id)
                .map_err(|_| "this operation is no longer recorded".to_string())?;
            tag(redlnx_catalog::summarize_journal(&journal).capability)
        }
        "batch" => {
            let pool = library_pool().await?;
            let batches = Store::new(pool)
                .journal_recent_batches(SOURCE_CAP as i64)
                .await
                .map_err(|error| error.to_string())?;
            batches
                .iter()
                .find(|summary| summary.batch_id == key)
                .map(|summary| from_batch(summary).capability)
                .ok_or_else(|| "this batch is no longer recorded".to_string())?
        }
        "trainClear" => {
            let op_id: Uuid = key
                .parse()
                .map_err(|error| format!("bad operation id: {error}"))?;
            from_train_clear(&super::train_clear::read_journal(op_id)?).capability
        }
        other => return Err(format!("unknown operation kind: {other}")),
    };
    if capability != action {
        return Err(format!(
            "this operation can no longer be {action}: it is now {capability}"
        ));
    }
    Ok((kind.to_string(), key.to_string()))
}

/// Act on one operation, then answer with the refreshed first page.
///
/// The commands underneath rewrite their journal before returning, so the
/// page re-read here is current. `action` must name the capability the
/// operation currently advertises (see [`require_capability`]).
#[tauri::command]
pub async fn library_operation_action(
    app: tauri::AppHandle,
    id: String,
    action: String,
    directory: Option<String>,
) -> Result<RecentOperations, String> {
    let (kind, key) = require_capability(&id, &action).await?;
    let mut rollback_report = None;
    match (kind.as_str(), action.as_str()) {
        ("fileops", "undo") => {
            super::library_fileops_apply::library_fileops_undo(app, key).await?;
        }
        ("fileops", "resume") => {
            super::library_fileops_apply::library_fileops_resume(app, key).await?;
        }
        ("fileops", "restoreFolder") => {
            // The OS trash has no per-operation identity, so the scope is the
            // folder the journal named, as the caller read it from this list.
            super::library_trash::library_trash_restore(app, directory).await?;
        }
        ("batch", "undo") => {
            let pool = library_pool().await?;
            let pack_id = Store::new(pool)
                .journal_batch_pack_id(&key)
                .await
                .map_err(|e| e.to_string())?;
            if pack_id.as_deref() == Some(redlnx_app::gpx_geotag::GPX_PACK_ID) {
                let report = super::gpx_geotag::undo_gpx_geotag(app, key).await?;
                if report.failed > 0 {
                    return Err(report.errors.join("\n"));
                }
            } else {
                rollback_report = Some(super::import_apply::undo_import_apply(key).await?);
            }
        }
        ("trainClear", "undo") => {
            let op_id: Uuid = key
                .parse()
                .map_err(|error| format!("bad operation id: {error}"))?;
            super::train_clear::undo_clear(op_id).await?;
        }
        _ => return Err(format!("{action} is not available for {kind} operations")),
    }
    let mut result = page(merged().await, 0, DEFAULT_PAGE);
    result.rollback_report = rollback_report;
    Ok(result)
}
