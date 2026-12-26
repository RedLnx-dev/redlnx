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

//! The half of the file operations that writes: move, rename a folder, resume,
//! undo.
//!
//! Order is the contract: journal, then bytes, then catalog. Bytes moved before
//! the journal cannot be resumed or undone; a catalog repointed before the
//! bytes describes files that do not exist yet. A cross-volume move then erases
//! the copied sources, only once the catalog addresses the copies.
//!
//! The operation refuses without the Governor's foreground lease: an export or
//! training pass reads `file.path` from the catalog and then opens the file,
//! and the lease keeps a move from happening in between. Background stages are
//! not covered: one that hits a moved file records a transient failure and is
//! retried ([`redlnx_catalog::retry`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use super::library_fileops_progress::TransferProgress;
use redlnx_catalog::{
    CarryOps, CatalogFileTarget, CatalogRelocation, CollateralKind, DestinationVolume,
    DiscardOutcome, FileOp, FileOpJournal, FileOpPhase, MoveRepoint, PathChange, RepointCounts,
    SourceDisposal, Store, TransferMode, adopt_later_collaterals, discard_carried_sources,
    discard_crossed_folder_source, discard_undone_folder_source, discard_undone_sources,
    folder_tree_totals, mark_phase, mark_undo_catalog_done, move_folder, move_folder_cross_volume,
    move_planned_pairs, read_journal, resume_folder_move, resume_move, room_for,
    undo_crossed_folder_move, undo_folder_move, undo_interrupted, undo_moved_files,
};
use tauri::Manager;
use uuid::Uuid;

use super::library::library_pool;
use super::library_fileops_plan::{
    FileOpsSelection, PhotoName, build_plan, build_rename_plan, library_fileops_plan_folder,
};
use super::library_mutations::{LibraryMutationPayload, emit_library_mutation_after};
use redlnx_app::governor::{ForegroundLease, governor};

/// One file operation's journal, beside the import's own job files.
pub(super) fn journal_dir() -> PathBuf {
    redlnx_app::catalog_dir::file_ops_dir()
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpsReport {
    pub op_id: Uuid,
    pub photos_moved: usize,
    pub photos_failed: usize,
    /// Of those, the photos whose files crossed a volume: copied and verified
    /// rather than renamed, so their undo is a second crossing.
    pub photos_crossed: usize,
    /// What became of the sources a crossing left behind.
    pub discarded: DiscardOutcome,
    /// Photos the apply would not touch, each naming its file.
    pub refused: Vec<redlnx_catalog::ApplyRefusal>,
    pub repointed: RepointCounts,
}

pub(super) fn foreground_lease() -> Result<ForegroundLease, String> {
    governor()
        .try_enter_foreground()
        .ok_or_else(|| "a foreground pass is already running; try again when it finishes".into())
}

fn verified_copy(source: &Path, target: &Path, expected: Option<&[u8]>) -> Result<(), String> {
    std::fs::File::open(source)
        .map_err(|error| super::folder_access::access_error(source, error))?;
    redlnx_core::content_identity::copy_verified(source, target, expected).map(|_| ())
}

/// What a file looked like, cheaply: enough to notice that it changed.
type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.len(), metadata.modified().ok()))
}

struct Carried {
    target: PathBuf,
    source: Stamp,
    target_stamp: Stamp,
    /// The copy was re-read from the medium, past the OS cache.
    read_back: bool,
}

/// The copies this run made and proved, keyed by source. In memory only: a
/// resumed operation has none and its cleanup proves by the journal's mode.
#[derive(Default)]
pub(crate) struct CarriedThisRun(Mutex<HashMap<PathBuf, Carried>>);

impl CarriedThisRun {
    fn copy(
        &self,
        mode: TransferMode,
        source: &Path,
        target: &Path,
        expected: Option<&[u8]>,
    ) -> Result<(), String> {
        use redlnx_core::content_identity::{CopyDurability, copy_read_back, copy_with_durability};
        std::fs::File::open(source)
            .map_err(|error| super::folder_access::access_error(source, error))?;
        let before = stamp(source);
        let read_back = match mode {
            TransferMode::Verified => {
                copy_with_durability(source, target, expected, CopyDurability::Immediate)
                    .map(|_| false)?
            }
            TransferMode::Fast => {
                copy_with_durability(source, target, expected, CopyDurability::Synced)
                    .map(|_| false)?
            }
            TransferMode::Secure => copy_read_back(source, target, expected)?.2,
        };
        // A source that changed while it streamed is not vouched for.
        if let (Some(before), Some(after), Some(target_stamp)) =
            (before, stamp(source), stamp(target))
            && before == after
            && let Ok(mut carried) = self.0.lock()
        {
            carried.insert(
                source.to_path_buf(),
                Carried {
                    target: target.to_path_buf(),
                    source: before,
                    target_stamp,
                    read_back,
                },
            );
        }
        Ok(())
    }

    /// Prove a destination before its source goes. The catalog has already
    /// refused a missing destination or one of another size.
    fn confirm(&self, mode: TransferMode, source: &Path, target: &Path) -> Result<(), String> {
        let recorded = self.0.lock().ok().and_then(|carried| {
            carried.get(source).map(|entry| {
                let unchanged = entry.target == target
                    && stamp(source) == Some(entry.source)
                    && stamp(target) == Some(entry.target_stamp);
                (unchanged, entry.read_back)
            })
        });
        let proven = matches!(
            (mode, recorded),
            (TransferMode::Fast, None | Some((true, _)))
                | (TransferMode::Secure, Some((true, true)))
        );
        if proven {
            Ok(())
        } else {
            verified_copy(source, target, None)
        }
    }
}

/// The verification standard of a new move across volumes.
pub(super) fn transfer_mode(app: &tauri::AppHandle) -> Result<TransferMode, String> {
    let state = app.state::<crate::state::AppState>();
    let settings = state
        .runtime_settings
        .lock()
        .map_err(|error| error.to_string())?;
    Ok(if settings.secure_transfers {
        TransferMode::Secure
    } else {
        TransferMode::Fast
    })
}

/// Remove the sources of a committed crossing, proving each destination to the
/// standard its journal records and counting the files as they go.
fn discard_with(
    journal: &mut FileOpJournal,
    carried: &CarriedThisRun,
    progress: Option<&TransferProgress>,
    discard: impl FnOnce(&mut FileOpJournal, &CarryOps<'_>) -> redlnx_catalog::Result<DiscardOutcome>,
) -> Result<DiscardOutcome, String> {
    let mode = journal.transfer_mode;
    let confirm =
        |source: &Path, target: &Path, _: Option<&[u8]>| carried.confirm(mode, source, target);
    let advance = |bytes: u64, files: usize| {
        if let Some(progress) = progress {
            progress.advance(bytes, files);
        }
    };
    let ops = CarryOps {
        source_disposal: journal.source_disposal,
        transfer_mode: mode,
        progress: &advance,
        copy: &confirm,
        trash: &super::library_trash::send_to_trash,
    };
    discard(journal, &ops).map_err(|error| error.to_string())
}

fn cleanup_phase(journal: &FileOpJournal) -> &'static str {
    match journal.source_disposal {
        SourceDisposal::Trash => "trash",
        SourceDisposal::Delete => "cleanup",
    }
}

/// Run `work` with the platform half of a carry: `redlnx-catalog` owns the
/// protocol but has no hasher and no desktop trash, so those come from here.
fn with_carry_ops<T>(work: impl FnOnce(&CarryOps<'_>) -> T) -> T {
    work(&CarryOps {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        progress: &|_, _| {},
        copy: &verified_copy,
        trash: &super::library_trash::send_to_trash,
    })
}

pub(super) fn source_disposal(app: &tauri::AppHandle) -> Result<SourceDisposal, String> {
    let state = app.state::<crate::state::AppState>();
    let settings = state
        .runtime_settings
        .lock()
        .map_err(|error| error.to_string())?;
    Ok(if settings.trash_moved_originals {
        SourceDisposal::Trash
    } else {
        SourceDisposal::Delete
    })
}

/// The catalog rows a carried photo repoints: its own `file` row by id, and
/// every XMP it took with it by path.
fn repoint_of(journal: &FileOpJournal, targets: &[CatalogFileTarget]) -> MoveRepoint {
    let mut repoint = MoveRepoint::default();
    for record in &journal.photos {
        if record.phase != FileOpPhase::FilesDone {
            continue;
        }
        if let Some(target) = targets
            .iter()
            .find(|candidate| candidate.asset_id == record.asset_id)
        {
            let (bytes, mtime) = redlnx_catalog::file_stat(&record.target);
            repoint.files.push(CatalogRelocation {
                file_id: target.file_id,
                path: record.target.to_string_lossy().into_owned(),
                bytes,
                mtime,
            });
        }
        repoint.sidecars.extend(
            record
                .files
                .iter()
                .filter(|file| file.kind == CollateralKind::Xmp)
                .map(|file| PathChange::of(&file.source, &file.target)),
        );
    }
    repoint
}

/// The catalog rows an undone photo points back: its own `file` row by id at its source,
/// and every XMP it brought back by path.
pub(crate) fn undo_repoint_of(
    undone: &FileOpJournal,
    targets: &[CatalogFileTarget],
) -> MoveRepoint {
    let mut repoint = MoveRepoint::default();
    for record in &undone.photos {
        if record.phase != FileOpPhase::UndoFilesDone || record.error.is_some() {
            continue;
        }
        if let Some(target) = targets
            .iter()
            .find(|candidate| candidate.asset_id == record.asset_id)
        {
            let (bytes, mtime) = redlnx_catalog::file_stat(&record.source);
            repoint.files.push(CatalogRelocation {
                file_id: target.file_id,
                path: record.source.to_string_lossy().into_owned(),
                bytes,
                mtime,
            });
        }
        repoint.sidecars.extend(
            record
                .files
                .iter()
                .filter(|file| file.kind == CollateralKind::Xmp)
                .map(|file| PathChange::of(&file.target, &file.source)),
        );
    }
    repoint
}

fn touched_folders(journal: &FileOpJournal) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let mut push = |dir: &Path| {
        if !folders.iter().any(|existing: &PathBuf| existing == dir) {
            folders.push(dir.to_path_buf());
        }
    };
    for record in &journal.photos {
        if let Some(parent) = record.source.parent() {
            push(parent);
        }
        if let Some(parent) = record.target.parent() {
            push(parent);
        }
    }
    if let Some(folder) = &journal.folder {
        push(&folder.from);
        push(&folder.to);
        if let Some(parent) = folder.from.parent() {
            push(parent);
        }
        if let Some(parent) = folder.to.parent() {
            push(parent);
        }
    }
    folders
}

fn spawn_watched_rescan(app: tauri::AppHandle, folders: Vec<PathBuf>) {
    if folders.is_empty() {
        return;
    }
    super::workspace_auto_import::invalidate_folders(&folders);
    tauri::async_runtime::spawn(async move {
        if let Err(error) = super::workspace_auto_import::auto_import_tick(&app).await {
            tracing::debug!(%error, "post-fileops auto import rescan skipped");
        }
        if let Err(error) = super::hot_folder::hot_folder_tick(&app).await {
            tracing::debug!(%error, "post-fileops hot folder rescan skipped");
        }
    });
}

fn crossed_count(journal: &FileOpJournal, phase: FileOpPhase) -> usize {
    journal
        .photos
        .iter()
        .filter(|record| record.crossed_volume && record.phase == phase)
        .count()
}

fn push_unique(values: &mut Vec<String>, value: &Path) {
    let value = value.to_string_lossy().into_owned();
    if !values.contains(&value) {
        values.push(value);
    }
}

fn fileops_mutation(kind: &str, journal: &FileOpJournal) -> Option<LibraryMutationPayload> {
    let mut payload = LibraryMutationPayload::new(kind);
    // What an undo could not put back is still where the move left it.
    let undone = kind.ends_with("-undone");
    let took_place = |phase| match phase {
        FileOpPhase::UndoCatalogDone | FileOpPhase::RolledBack => true,
        FileOpPhase::Committed | FileOpPhase::CatalogDone => !undone,
        _ => false,
    };
    for record in &journal.photos {
        if !took_place(record.phase) {
            continue;
        }
        payload.asset_ids.push(record.asset_id.to_string());
        push_unique(&mut payload.paths, &record.source);
        push_unique(&mut payload.paths, &record.target);
        if let Some(parent) = record.source.parent() {
            push_unique(&mut payload.folder_paths, parent);
        }
        if let Some(parent) = record.target.parent() {
            push_unique(&mut payload.folder_paths, parent);
        }
    }
    if let Some(record) = &journal.folder
        && took_place(record.phase)
    {
        push_unique(&mut payload.paths, &record.from);
        push_unique(&mut payload.paths, &record.to);
        push_unique(&mut payload.folder_paths, &record.from);
        push_unique(&mut payload.folder_paths, &record.to);
        if let Some(parent) = record.from.parent() {
            push_unique(&mut payload.folder_paths, parent);
        }
        if let Some(parent) = record.to.parent() {
            push_unique(&mut payload.folder_paths, parent);
        }
    }
    if payload.asset_ids.is_empty() && payload.paths.is_empty() {
        return None;
    }
    payload.timeline = true;
    payload.browse = true;
    payload.covers = true;
    Some(payload)
}

/// The photos already at `phase` before a command: it did not move them, and
/// another photo can be at the path they left.
fn settled_at(journal: &FileOpJournal, phase: FileOpPhase) -> HashSet<Uuid> {
    journal
        .photos
        .iter()
        .filter(|record| record.phase == phase)
        .map(|record| record.asset_id)
        .collect()
}

fn report_with_mutation(
    app: &tauri::AppHandle,
    report: FileOpsReport,
    payload: Option<LibraryMutationPayload>,
) -> Result<FileOpsReport, String> {
    match payload {
        Some(payload) => emit_library_mutation_after(app, Ok(report), move |_| payload),
        None => Ok(report),
    }
}

async fn advance_journal(
    mut journal: FileOpJournal,
    phase: FileOpPhase,
    dir: &Path,
) -> Result<FileOpJournal, String> {
    let dir = dir.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        mark_phase(&mut journal, phase, &dir).map_err(|error| error.to_string())?;
        Ok(journal)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The steps after the carry, in this order: the catalog, then the sources a
/// crossing left on disk. A source erased before the catalog points at the copy
/// leaves the catalog addressing bytes that exist nowhere.
pub(crate) async fn commit_carry(
    mut journal: FileOpJournal,
    targets: &[CatalogFileTarget],
    store: &Store,
    dir: &Path,
    carried: Arc<CarriedThisRun>,
    progress: Option<Arc<TransferProgress>>,
) -> Result<(FileOpJournal, RepointCounts, DiscardOutcome), String> {
    if let Some(progress) = &progress {
        progress.phase("catalog");
    }
    let repoint = repoint_of(&journal, targets);
    let repointed = store
        .repoint_move(&repoint)
        .await
        .map_err(|error| error.to_string())?;
    journal = advance_journal(journal, FileOpPhase::CatalogDone, dir).await?;

    if let Some(progress) = &progress {
        progress.restart(cleanup_phase(&journal));
    }
    let discard_dir = dir.to_path_buf();
    let (journal, discarded) = tauri::async_runtime::spawn_blocking(move || {
        let mut journal = journal;
        let outcome = discard_with(
            &mut journal,
            &carried,
            progress.as_deref(),
            |journal, ops| discard_carried_sources(journal, &discard_dir, ops),
        )?;
        Ok::<_, String>((journal, outcome))
    })
    .await
    .map_err(|error| format!("discard task failed: {error}"))??;

    let mut journal = journal;
    if discarded.stopped.is_none() {
        journal = advance_journal(journal, FileOpPhase::Committed, dir).await?;
    }
    Ok((journal, repointed, discarded))
}

async fn commit_folder_carry(
    mut journal: FileOpJournal,
    photos_moved: usize,
    store: &Store,
    dir: &Path,
    carried: Arc<CarriedThisRun>,
    progress: Option<Arc<TransferProgress>>,
) -> Result<(FileOpJournal, RepointCounts, DiscardOutcome), String> {
    let record = journal
        .folder
        .as_ref()
        .cloned()
        .ok_or_else(|| "folder journal has no folder record".to_string())?;
    let mut repointed = RepointCounts::default();
    if record.phase == FileOpPhase::FilesDone {
        if let Some(progress) = &progress {
            progress.phase("catalog");
        }
        repointed = store
            .repoint_folder_move(&[PathChange::of(&record.from, &record.to)])
            .await
            .map_err(|error| error.to_string())?;
        journal = advance_journal(journal, FileOpPhase::CatalogDone, dir).await?;
    }

    let mut discarded = DiscardOutcome::default();
    if journal
        .folder
        .as_ref()
        .is_some_and(|record| record.phase == FileOpPhase::CatalogDone)
    {
        if record.crossed_volume {
            if let Some(progress) = &progress {
                progress.restart(cleanup_phase(&journal));
            }
            let discard_dir = dir.to_path_buf();
            let (next, outcome) = tauri::async_runtime::spawn_blocking(move || {
                let mut journal = journal;
                let outcome = discard_with(
                    &mut journal,
                    &carried,
                    progress.as_deref(),
                    |journal, ops| discard_crossed_folder_source(journal, &discard_dir, ops),
                )?;
                Ok::<_, String>((journal, outcome))
            })
            .await
            .map_err(|error| format!("folder discard task failed: {error}"))??;
            journal = next;
            discarded = outcome;
            if discarded.stopped.is_none() {
                discarded.photos = photos_moved;
                journal = advance_journal(journal, FileOpPhase::Committed, dir).await?;
            }
        } else {
            journal = advance_journal(journal, FileOpPhase::Committed, dir).await?;
        }
    }
    Ok((journal, repointed, discarded))
}

/// Move the selected photos into `destination`, carrying every collateral.
#[tauri::command]
pub async fn library_fileops_move(
    app: tauri::AppHandle,
    selection: FileOpsSelection,
    destination: String,
    destination_chosen: bool,
) -> Result<FileOpsReport, String> {
    let lease = foreground_lease()?;
    let planned = build_plan(&app, &selection, destination, destination_chosen).await?;
    let (report, journal) =
        carry_planned_with_journal(app.clone(), planned, FileOp::Move, "fileops-move").await?;
    let folders = touched_folders(&journal);
    drop(lease);
    spawn_watched_rescan(app, folders);
    Ok(report)
}

/// Give one photo a new name in its own folder, with its sidecars and its RAW
/// or JPEG partner. A refusal is returned as the error.
#[tauri::command]
pub async fn library_rename_photo(
    app: tauri::AppHandle,
    asset_id: String,
    name: String,
) -> Result<FileOpsReport, String> {
    let lease = foreground_lease()?;
    let planned = build_rename_plan(&app, &[PhotoName { asset_id, name }]).await?;
    if let Some(refusal) = planned.plan.refusals.first() {
        return Err(rename_refusal(&refusal.reason));
    }
    let (report, journal) =
        carry_planned_with_journal(app.clone(), planned, FileOp::Rename, "fileops-rename").await?;
    let folders = touched_folders(&journal);
    drop(lease);
    spawn_watched_rescan(app, folders);
    if report.photos_moved == 0 {
        return Err(report.refused.first().map_or_else(
            || {
                journal
                    .photos
                    .iter()
                    .find_map(|record| record.error.clone())
                    .unwrap_or_else(|| "the photo could not be renamed".to_string())
            },
            |refusal| format!("the photo could not be renamed: {refusal:?}"),
        ));
    }
    Ok(report)
}

/// What a rename of several photos did: the photos with their new names, and
/// why each of the others kept its own.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameReport {
    /// The operation to undo; none when no file changed its name.
    op_id: Option<Uuid>,
    renamed: Vec<PhotoName>,
    refused: Vec<String>,
}

/// Give photos new names in their own folders, as one operation the recent
/// operations can undo. A photo that already has its name is left out of the
/// report. Reported destinations come solely from confirmed journal records.
#[tauri::command]
pub async fn library_rename_photos(
    app: tauri::AppHandle,
    names: Vec<PhotoName>,
) -> Result<RenameReport, String> {
    let lease = foreground_lease()?;
    let planned = build_rename_plan(&app, &names).await?;
    let mut refused: Vec<String> = planned
        .plan
        .refusals
        .iter()
        .filter(|refusal| {
            !matches!(
                refusal.reason,
                redlnx_catalog::RefusalReason::AlreadyAtDestination { .. }
            )
        })
        .map(|refusal| rename_refusal(&refusal.reason))
        .collect();
    let mut op_id = None;
    let mut renamed = Vec::new();
    let mut folders = Vec::new();
    if !planned.plan.photos.is_empty() {
        let (report, journal) =
            carry_planned_with_journal(app.clone(), planned, FileOp::Rename, "fileops-rename")
                .await?;
        folders = touched_folders(&journal);
        refused.extend(report.refused.iter().map(|refusal| match refusal {
            redlnx_catalog::ApplyRefusal::MissingFingerprint { path, .. } => format!(
                "the photo is still being indexed, try again when it ends: {}",
                path.display()
            ),
            redlnx_catalog::ApplyRefusal::PairPartnerRefused { path, .. } => {
                rename_refusal(&redlnx_catalog::RefusalReason::PairPartnerRefused {
                    path: path.clone(),
                })
            }
        }));
        for record in &journal.photos {
            if matches!(
                record.phase,
                FileOpPhase::Committed | FileOpPhase::CatalogDone
            ) {
                if let Some(name) = record.target.file_name() {
                    renamed.push(PhotoName {
                        asset_id: record.asset_id.to_string(),
                        name: name.to_string_lossy().into_owned(),
                    });
                }
            } else {
                refused.push(
                    record
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("could not rename {}", record.source.display())),
                );
            }
        }
        op_id = (!renamed.is_empty()).then_some(report.op_id);
    }
    drop(lease);
    spawn_watched_rescan(app, folders);
    Ok(RenameReport {
        op_id,
        renamed,
        refused,
    })
}

fn rename_refusal(reason: &redlnx_catalog::RefusalReason) -> String {
    use redlnx_catalog::RefusalReason as Reason;
    match reason {
        Reason::TargetOccupied { target, .. } => {
            format!("a file with that name already exists: {}", target.display())
        }
        Reason::AlreadyAtDestination { .. } => "the photo already has that name".to_string(),
        Reason::SourceMissing { path } => {
            format!("the photo is missing on disk: {}", path.display())
        }
        Reason::SourceIsSymlink { path } => {
            format!("a linked file cannot be renamed: {}", path.display())
        }
        Reason::SourceOutsideRoots { path } => {
            format!(
                "the photo is outside the catalog folders: {}",
                path.display()
            )
        }
        Reason::PairPartnerRefused { path } => {
            format!(
                "its RAW or JPEG partner cannot be renamed: {}",
                path.display()
            )
        }
        other => format!("the photo cannot be renamed: {other:?}"),
    }
}

/// Journal, bytes, catalog, cleanup: the one order every photo carry follows.
async fn carry_planned_with_journal(
    app: tauri::AppHandle,
    planned: super::library_fileops_plan::PlannedMove,
    op: FileOp,
    mutation: &str,
) -> Result<(FileOpsReport, FileOpJournal), String> {
    let dir = journal_dir();
    let plan = planned.plan;
    let pairs = planned.pairs;
    let policy = source_disposal(&app)?;
    let mode = transfer_mode(&app)?;
    let carried = Arc::new(CarriedThisRun::default());
    let carrying_files = carried.clone();
    let progress = Arc::new(TransferProgress::new(
        app.clone(),
        String::new(),
        plan.destination.to_string_lossy().into_owned(),
        redlnx_catalog::FolderTreeTotals {
            bytes: plan.totals.bytes_to_move,
            files: plan.totals.files,
        },
    ));
    let carrying = progress.clone();
    let carry_dir = dir.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        with_carry_ops(|ops| {
            move_planned_pairs(
                &plan,
                op,
                &carry_dir,
                &CarryOps {
                    source_disposal: policy,
                    transfer_mode: mode,
                    progress: &|bytes, files| carrying.advance(bytes, files),
                    copy: &|source, target, expected| {
                        carrying_files.copy(mode, source, target, expected)
                    },
                    trash: ops.trash,
                },
                &pairs,
            )
        })
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("move task failed: {error}"))??;

    let journal = outcome.journal;
    let store = Store::new(library_pool().await?);
    let (journal, repointed, discarded) = commit_carry(
        journal,
        &planned.targets,
        &store,
        &dir,
        carried,
        Some(progress),
    )
    .await?;

    let moved = journal
        .photos
        .iter()
        .filter(|record| {
            matches!(
                record.phase,
                FileOpPhase::Committed | FileOpPhase::CatalogDone
            )
        })
        .count();
    let failed = journal.photos.len().saturating_sub(moved);
    let crossed = journal
        .photos
        .iter()
        .filter(|record| {
            record.crossed_volume
                && matches!(
                    record.phase,
                    FileOpPhase::Committed | FileOpPhase::CatalogDone
                )
        })
        .count();

    let payload = fileops_mutation(mutation, &journal);
    let report = report_with_mutation(
        &app,
        FileOpsReport {
            op_id: journal.op_id,
            photos_moved: moved,
            photos_failed: failed,
            photos_crossed: crossed,
            discarded,
            refused: outcome.refused,
            repointed,
        },
        payload,
    )?;
    Ok((report, journal))
}

/// Finish an operation a kill interrupted, reading what is left to do from its
/// journal. The carry verifies identities before accepting already-delivered
/// files, so a resume makes no second copy and never adopts foreign bytes.
pub async fn library_fileops_resume(
    app: tauri::AppHandle,
    op_id: String,
) -> Result<FileOpsReport, String> {
    let op_id = parse_op_id(&op_id)?;
    let dir = journal_dir();
    let journal = read_journal(&dir, op_id).map_err(|error| error.to_string())?;
    // What an undo began is finished as one, whatever it left at the target.
    let undone = |phase| {
        matches!(
            phase,
            FileOpPhase::UndoFilesDone | FileOpPhase::UndoCatalogDone | FileOpPhase::RolledBack
        )
    };
    if journal
        .photos
        .iter()
        .map(|record| record.phase)
        .chain(journal.folder.iter().map(|record| record.phase))
        .any(undone)
        || undo_interrupted(&dir, op_id)
    {
        return library_fileops_undo(app, op_id.to_string()).await;
    }
    let settled = settled_at(&journal, FileOpPhase::Committed);
    let lease = foreground_lease()?;

    if journal.folder.is_some() {
        let folders = touched_folders(&journal);
        let report = resume_folder_operation(&app, journal, &dir).await?;
        drop(lease);
        spawn_watched_rescan(app, folders);
        return Ok(report);
    }
    let available = destination_of(&journal)
        .map(|destination| DestinationVolume::probe(&destination).available_bytes)
        .unwrap_or_default();

    let asset_ids: Vec<Uuid> = journal
        .photos
        .iter()
        .map(|record| record.asset_id)
        .collect();
    let store = Store::new(library_pool().await?);
    let targets = store
        .catalog_file_targets(&asset_ids)
        .await
        .map_err(|error| error.to_string())?;

    let resume_dir = dir.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        with_carry_ops(|ops| resume_move(&journal, &resume_dir, available, ops))
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("resume task failed: {error}"))??;

    let journal = outcome.journal;
    let (mut journal, repointed, discarded) =
        commit_carry(journal, &targets, &store, &dir, Default::default(), None).await?;

    let moved = journal
        .photos
        .iter()
        .filter(|record| {
            matches!(
                record.phase,
                FileOpPhase::Committed | FileOpPhase::CatalogDone
            )
        })
        .count();
    let failed = journal
        .photos
        .iter()
        .filter(|record| record.phase == FileOpPhase::Failed || record.error.is_some())
        .count();
    let crossed = journal
        .photos
        .iter()
        .filter(|record| {
            record.crossed_volume
                && matches!(
                    record.phase,
                    FileOpPhase::Committed | FileOpPhase::CatalogDone
                )
        })
        .count();
    let folders = touched_folders(&journal);
    journal
        .photos
        .retain(|record| !settled.contains(&record.asset_id));
    let payload = fileops_mutation("fileops-resumed", &journal);
    let report = report_with_mutation(
        &app,
        FileOpsReport {
            op_id: journal.op_id,
            photos_moved: moved,
            photos_failed: failed,
            photos_crossed: crossed,
            discarded,
            refused: Vec::new(),
            repointed,
        },
        payload,
    )?;
    drop(lease);
    spawn_watched_rescan(app, folders);
    Ok(report)
}

/// The folder the photos were carried into. Every record of one operation shares
/// it, so the first one answers for all of them.
fn destination_of(journal: &FileOpJournal) -> Option<PathBuf> {
    journal
        .photos
        .first()
        .and_then(|record| record.target.parent())
        .map(Path::to_path_buf)
}

fn parse_op_id(value: &str) -> Result<Uuid, String> {
    value
        .parse()
        .map_err(|error| format!("bad operation id: {error}"))
}

async fn resume_folder_operation(
    app: &tauri::AppHandle,
    mut journal: FileOpJournal,
    dir: &Path,
) -> Result<FileOpsReport, String> {
    let record = journal
        .folder
        .as_ref()
        .cloned()
        .ok_or_else(|| "folder journal has no folder record".to_string())?;
    if matches!(record.phase, FileOpPhase::Failed | FileOpPhase::RolledBack) {
        return Err(format!(
            "folder operation cannot resume from {:?}",
            record.phase
        ));
    }

    let catalog_root = if matches!(record.phase, FileOpPhase::Planned | FileOpPhase::FilesDone) {
        &record.from
    } else {
        &record.to
    };
    let store = Store::new(library_pool().await?);
    let photos_moved = store
        .folder_tree_file_targets(&catalog_root.to_string_lossy())
        .await
        .map_err(|error| error.to_string())?
        .len();

    if record.phase == FileOpPhase::Planned {
        let measured_root = if record.from.is_dir() {
            record.from.clone()
        } else {
            record.to.clone()
        };
        let totals =
            tauri::async_runtime::spawn_blocking(move || folder_tree_totals(&measured_root))
                .await
                .map_err(|error| format!("folder measure task failed: {error}"))?
                .map_err(|error| error.to_string())?;
        let available = DestinationVolume::probe(&record.to).available_bytes;
        let resume_dir = dir.to_path_buf();
        let progress = TransferProgress::new(
            app.clone(),
            record.from.to_string_lossy().into_owned(),
            record.to.to_string_lossy().into_owned(),
            totals,
        );
        journal = tauri::async_runtime::spawn_blocking(move || {
            with_carry_ops(|ops| {
                resume_folder_move(&journal, &resume_dir, available, ops, |bytes, files| {
                    progress.advance(bytes, files)
                })
                .map_err(|error| error.to_string())
            })
        })
        .await
        .map_err(|error| format!("folder resume task failed: {error}"))??;
    }

    let (journal, repointed, discarded) =
        commit_folder_carry(journal, photos_moved, &store, dir, Default::default(), None).await?;

    let payload = fileops_mutation("folder-move-resumed", &journal);
    report_with_mutation(
        app,
        FileOpsReport {
            op_id: journal.op_id,
            photos_moved,
            photos_failed: 0,
            photos_crossed: if record.crossed_volume {
                photos_moved
            } else {
                0
            },
            discarded,
            refused: Vec::new(),
            repointed,
        },
        payload,
    )
}

/// Rename or move a whole folder, carrying the collateral directory whose name
/// the folder itself decides.
#[tauri::command]
pub async fn library_fileops_move_folder(
    app: tauri::AppHandle,
    from: String,
    to: String,
) -> Result<FileOpsReport, String> {
    let placement = tauri::Manager::state::<crate::state::AppState>(&app).collateral_placement()?;
    let lease = foreground_lease()?;

    let dir = journal_dir();
    let (source, destination) = (PathBuf::from(&from), PathBuf::from(&to));
    let plan = library_fileops_plan_folder(app.clone(), from.clone(), to.clone()).await?;
    let crossed_volume = !plan.same_volume;
    let totals = redlnx_catalog::FolderTreeTotals {
        bytes: plan.bytes,
        files: plan.files,
    };
    let photos_moved = plan.photos;
    let store = Store::new(library_pool().await?);
    let carry_dir = dir.clone();
    let (carry_from, carry_to) = (source.clone(), destination.clone());
    let progress = Arc::new(TransferProgress::new(
        app.clone(),
        from.clone(),
        to.clone(),
        totals,
    ));
    let carrying = progress.clone();
    let policy = source_disposal(&app)?;
    let mode = transfer_mode(&app)?;
    let carried = Arc::new(CarriedThisRun::default());
    let carrying_files = carried.clone();
    let journal = tauri::async_runtime::spawn_blocking(move || {
        if !crossed_volume {
            return move_folder(&carry_from, &carry_to, &placement, &carry_dir)
                .map_err(|error| error.to_string());
        }
        with_carry_ops(|ops| {
            move_folder_cross_volume(
                &carry_from,
                &carry_to,
                &placement,
                &carry_dir,
                plan.destination_available_bytes,
                &CarryOps {
                    source_disposal: policy,
                    transfer_mode: mode,
                    copy: &|source, target, expected| {
                        carrying_files.copy(mode, source, target, expected)
                    },
                    ..*ops
                },
                |bytes, files| carrying.advance(bytes, files),
            )
            .map_err(|error| error.to_string())
        })
    })
    .await
    .map_err(|error| format!("folder move task failed: {error}"))??;

    let (journal, repointed, discarded) =
        commit_folder_carry(journal, photos_moved, &store, &dir, carried, Some(progress)).await?;

    let folders = touched_folders(&journal);
    let payload = fileops_mutation("folder-moved", &journal);
    let report = report_with_mutation(
        &app,
        FileOpsReport {
            op_id: journal.op_id,
            photos_moved,
            photos_failed: 0,
            photos_crossed: if crossed_volume { photos_moved } else { 0 },
            discarded,
            refused: Vec::new(),
            repointed,
        },
        payload,
    )?;
    drop(lease);
    spawn_watched_rescan(app, folders);
    Ok(report)
}

/// Put a recorded operation back. The inverse comes from the journal: the
/// naming rules, rerun after the move, would yield the current names.
#[tauri::command]
pub async fn library_fileops_undo(
    app: tauri::AppHandle,
    op_id: String,
) -> Result<FileOpsReport, String> {
    let op_id = parse_op_id(&op_id)?;
    let dir = journal_dir();
    let journal = read_journal(&dir, op_id).map_err(|error| error.to_string())?;
    let lease = foreground_lease()?;

    let store = Store::new(library_pool().await?);
    if journal.folder.is_some() {
        let folders = touched_folders(&journal);
        let report = undo_folder(&app, journal, &store, &dir).await?;
        drop(lease);
        spawn_watched_rescan(app, folders);
        return Ok(report);
    }

    let asset_ids: Vec<Uuid> = journal
        .photos
        .iter()
        .map(|record| record.asset_id)
        .collect();
    let targets = store
        .catalog_file_targets(&asset_ids)
        .await
        .map_err(|error| error.to_string())?;
    let settled = settled_at(&journal, FileOpPhase::RolledBack);
    let undo_dir = dir.clone();
    let placement = tauri::Manager::state::<crate::state::AppState>(&app).collateral_placement()?;
    let mut undone = tauri::async_runtime::spawn_blocking(move || {
        let mut journal = journal;
        adopt_later_collaterals(&mut journal, &undo_dir, &placement)
            .and_then(|()| with_carry_ops(|ops| undo_moved_files(&journal, &undo_dir, ops)))
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("undo task failed: {error}"))??;

    let repoint = undo_repoint_of(&undone, &targets);
    let repointed = store
        .repoint_move(&repoint)
        .await
        .map_err(|error| error.to_string())?;

    mark_undo_catalog_done(&mut undone, &dir).map_err(|error| error.to_string())?;
    let discard_dir = dir.clone();
    let (mut undone, discarded) = tauri::async_runtime::spawn_blocking(move || {
        let discarded =
            with_carry_ops(|ops| discard_undone_sources(&mut undone, &discard_dir, ops))
                .map_err(|error| error.to_string())?;
        Ok::<_, String>((undone, discarded))
    })
    .await
    .map_err(|error| error.to_string())??;
    let folders = touched_folders(&undone);
    undone
        .photos
        .retain(|record| !settled.contains(&record.asset_id));
    let payload = fileops_mutation("fileops-undone", &undone);
    let failed = undone
        .photos
        .iter()
        .filter(|record| record.phase == FileOpPhase::Failed || record.error.is_some())
        .count();
    let report = report_with_mutation(
        &app,
        FileOpsReport {
            op_id: undone.op_id,
            photos_moved: repoint.files.len().max(discarded.photos),
            photos_failed: failed,
            photos_crossed: crossed_count(&undone, FileOpPhase::RolledBack),
            discarded,
            refused: Vec::new(),
            repointed,
        },
        payload,
    )?;
    drop(lease);
    spawn_watched_rescan(app, folders);
    Ok(report)
}

async fn undo_folder(
    app: &tauri::AppHandle,
    journal: FileOpJournal,
    store: &Store,
    dir: &Path,
) -> Result<FileOpsReport, String> {
    let record = journal.folder.clone().expect("folder record");
    let crossed_volume = record.crossed_volume;
    if crossed_volume && !record.from.exists() {
        let totals = folder_tree_totals(&record.to).map_err(|error| error.to_string())?;
        room_for(
            totals.bytes,
            DestinationVolume::probe(&record.from).available_bytes,
        )
        .map_err(|error| error.to_string())?;
    }
    let undo_dir = dir.to_path_buf();
    let mut undone = tauri::async_runtime::spawn_blocking(move || {
        if crossed_volume {
            with_carry_ops(|ops| {
                undo_crossed_folder_move(&journal, &undo_dir, ops)
                    .map_err(|error| error.to_string())
            })
        } else {
            undo_folder_move(&journal, &undo_dir).map_err(|error| error.to_string())
        }
    })
    .await
    .map_err(|error| format!("undo task failed: {error}"))??;

    let undone_record = undone
        .folder
        .as_ref()
        .ok_or_else(|| "folder undo journal lost its folder record".to_string())?;
    if !matches!(
        undone_record.phase,
        FileOpPhase::RolledBack | FileOpPhase::UndoFilesDone | FileOpPhase::UndoCatalogDone
    ) {
        return Err(undone_record
            .error
            .clone()
            .unwrap_or_else(|| "folder undo did not roll the folder back".to_string()));
    }

    let repointed = store
        .repoint_folder_move(&[PathChange::of(&record.to, &record.from)])
        .await
        .map_err(|error| error.to_string())?;

    mark_undo_catalog_done(&mut undone, dir).map_err(|error| error.to_string())?;
    let discard_dir = dir.to_path_buf();
    let (undone, discarded) = tauri::async_runtime::spawn_blocking(move || {
        let discarded =
            with_carry_ops(|ops| discard_undone_folder_source(&mut undone, &discard_dir, ops))
                .map_err(|error| error.to_string())?;
        Ok::<_, String>((undone, discarded))
    })
    .await
    .map_err(|error| error.to_string())??;
    let payload = fileops_mutation("folder-move-undone", &undone);
    report_with_mutation(
        app,
        FileOpsReport {
            op_id: undone.op_id,
            photos_moved: repointed.files as usize,
            photos_failed: 0,
            photos_crossed: 0,
            discarded,
            refused: Vec::new(),
            repointed,
        },
        payload,
    )
}
