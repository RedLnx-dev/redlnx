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

//! Moving a folder as one filesystem tree without losing derived collateral.
//!
//! A same-volume move is one `fs::rename`; a crossing is a verified recursive
//! copy that leaves the source intact until the catalog points at the copy.
//! Empty directories and unknown files travel because the filesystem tree, not
//! the catalog's photo rows, defines the operation. Symlinks do not: their
//! targets escape that tree and cannot be represented by the folder journal.
//!
//! Two collateral names are derived from the folder, so moving the tree alone
//! would lose history, variants and masks:
//!
//! - `BesidePhotos` puts the collateral in `redlnx-edits-<Folder>` inside the
//!   folder: it travels but keeps the old folder's name.
//! - `AppStorage` keys the collateral subtree by the blake3 of the folder's
//!   absolute path: it does not travel, and the new path hashes elsewhere.
//!
//! The third derived name, `train_folder.dir`, is a catalog row and is
//! repointed in the same transaction as the paths ([`crate::fileops_repoint`]).

use std::path::Path;

use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::collateral_path::{CollateralPlacement, collateral_dir_of};
use crate::error::{CatalogError, Result};
use crate::fileops_cross_volume::{
    CarryOps, DiscardOutcome, destination_matches, discard_verified_file, room_for,
};
use crate::fileops_journal::{
    FileOp, FileOpJournal, FileOpPhase, FolderRecord, MovedDir, MovedFile, SourceDisposal,
    write_journal,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderTreeTotals {
    pub files: usize,
    pub bytes: u64,
}

/// Price the exact tree a folder-level move carries. Symlinks are refused
/// rather than followed because their target is outside the visible subtree and
/// cannot be represented by the folder journal.
pub fn folder_tree_totals(root: &Path) -> Result<FolderTreeTotals> {
    if !root.is_dir() {
        return Err(CatalogError::Invalid(format!(
            "source folder is missing: {}",
            root.display()
        )));
    }
    let mut totals = FolderTreeTotals::default();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|error| CatalogError::FileOp(error.to_string()))?;
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_symlink() {
            return Err(CatalogError::Invalid(format!(
                "folder contains a symlink: {}",
                entry.path().display()
            )));
        }
        if entry.file_type().is_file() {
            totals.files += 1;
            totals.bytes += entry
                .metadata()
                .map_err(|error| CatalogError::FileOp(error.to_string()))?
                .len();
        } else if !entry.file_type().is_dir() {
            return Err(CatalogError::Invalid(format!(
                "folder contains an unsupported filesystem entry: {}",
                entry.path().display()
            )));
        }
    }
    Ok(totals)
}

pub fn folder_move_totals(
    from: &Path,
    to: &Path,
    placement: &CollateralPlacement,
) -> Result<FolderTreeTotals> {
    let mut totals = folder_tree_totals(from)?;
    if let Some(collateral) = folder_collateral_move(from, to, placement)
        && !collateral.source.starts_with(to)
        && collateral.source.try_exists()?
    {
        let external = folder_tree_totals(&collateral.source)?;
        totals.files += external.files;
        totals.bytes += external.bytes;
    }
    Ok(totals)
}

/// Where the folder's collateral directory sits once the folder has moved, and
/// where it has to end up. `None` when the two coincide (a move that keeps the
/// folder's name under `BesidePhotos`).
///
/// Pure. `from` is the post-rename location: the only place the directory can
/// be found afterwards.
pub fn folder_collateral_move(
    from: &Path,
    to: &Path,
    placement: &CollateralPlacement,
) -> Option<MovedDir> {
    let source = collateral_dir_of(from, placement);
    let target = collateral_dir_of(to, placement);
    let landed = match placement {
        CollateralPlacement::BesidePhotos => to.join(source.file_name()?),
        CollateralPlacement::AppStorage(_) => source,
    };
    (landed != target).then_some(MovedDir {
        source: landed,
        target,
    })
}

/// Move or rename a folder, then put its collateral directory back under the
/// name the new folder implies. The catalog still points at the old paths when
/// this returns; the caller repoints it and stamps the journal.
pub fn move_folder(
    from: &Path,
    to: &Path,
    placement: &CollateralPlacement,
    journal_dir: &Path,
) -> Result<FileOpJournal> {
    ensure_new_destination(to)?;
    let mut journal = planned_folder(from, to, placement, false);
    write_journal(journal_dir, &journal)?;

    let record = journal.folder.as_mut().expect("folder record just written");
    match rename_folder(record) {
        Ok(()) => record.phase = FileOpPhase::FilesDone,
        Err(error) => {
            record.phase = FileOpPhase::Failed;
            record.error = Some(error.to_string());
        }
    }
    record.ts = Utc::now();
    write_journal(journal_dir, &journal)?;

    match &journal.folder {
        Some(record) if record.phase == FileOpPhase::Failed => Err(CatalogError::Invalid(
            record.error.clone().unwrap_or_default(),
        )),
        _ => Ok(journal),
    }
}

/// Copy and verify a complete directory tree while the source remains intact.
/// The callback receives completed bytes and files, never attempted work.
pub fn move_folder_cross_volume(
    from: &Path,
    to: &Path,
    placement: &CollateralPlacement,
    journal_dir: &Path,
    available_bytes: Option<u64>,
    ops: &CarryOps<'_>,
    mut progress: impl FnMut(u64, usize),
) -> Result<FileOpJournal> {
    ensure_new_destination(to)?;
    let totals = folder_move_totals(from, to, placement)?;
    room_for(totals.bytes, available_bytes)?;
    let mut journal = planned_folder(from, to, placement, true);
    journal.source_disposal = ops.source_disposal;
    journal.transfer_mode = ops.transfer_mode;
    write_journal(journal_dir, &journal)?;

    let carried = {
        let record = journal.folder.as_ref().expect("folder record just written");
        carry_folder_tree(record, ops, &mut progress)
    };
    let record = journal.folder.as_mut().expect("folder record just written");
    match carried {
        Ok(()) => record.phase = FileOpPhase::FilesDone,
        Err(error) => {
            record.phase = FileOpPhase::Planned;
            record.error = Some(error.to_string());
        }
    }
    record.ts = Utc::now();
    write_journal(journal_dir, &journal)?;

    match &journal.folder {
        Some(record) if record.error.is_some() => Err(CatalogError::Invalid(
            record.error.clone().unwrap_or_default(),
        )),
        _ => Ok(journal),
    }
}

/// Continue the filesystem phase from the journal. A crossed move accepts
/// verified files already at the destination; a same-volume move accepts the
/// folder already renamed and finishes only its derived collateral name.
pub fn resume_folder_move(
    journal: &FileOpJournal,
    journal_dir: &Path,
    available_bytes: Option<u64>,
    ops: &CarryOps<'_>,
    mut progress: impl FnMut(u64, usize),
) -> Result<FileOpJournal> {
    let mut resumed = journal.clone();
    let Some(record) = resumed.folder.as_mut() else {
        return Ok(resumed);
    };
    if record.phase != FileOpPhase::Planned {
        return Ok(resumed);
    }

    let carried = if record.crossed_volume {
        folder_tree_totals(&record.from).and_then(|totals| {
            room_for(totals.bytes, available_bytes)?;
            carry_folder_tree(record, ops, &mut progress)
        })
    } else if record.from.exists() && !record.to.exists() {
        rename_folder(record)
    } else if !record.from.exists() && record.to.is_dir() {
        relocate_collateral(record)
    } else {
        Err(CatalogError::Invalid(format!(
            "cannot resume folder move from {} to {}",
            record.from.display(),
            record.to.display()
        )))
    };

    match carried {
        Ok(()) => {
            record.phase = FileOpPhase::FilesDone;
            record.error = None;
        }
        Err(error) => {
            record.phase = if record.crossed_volume {
                FileOpPhase::Planned
            } else {
                FileOpPhase::Failed
            };
            record.error = Some(error.to_string());
        }
    }
    record.ts = Utc::now();
    write_journal(journal_dir, &resumed)?;

    match &resumed.folder {
        Some(record) if record.error.is_some() => Err(CatalogError::Invalid(
            record.error.clone().unwrap_or_default(),
        )),
        _ => Ok(resumed),
    }
}

fn planned_folder(
    from: &Path,
    to: &Path,
    placement: &CollateralPlacement,
    crossed_volume: bool,
) -> FileOpJournal {
    FileOpJournal {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        op_id: Uuid::now_v7(),
        op: FileOp::Rename,
        photos: Vec::new(),
        folder: Some(FolderRecord {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            crossed_volume,
            collateral: folder_collateral_move(from, to, placement),
            phase: FileOpPhase::Planned,
            ts: Utc::now(),
            error: None,
        }),
    }
}

fn ensure_new_destination(to: &Path) -> Result<()> {
    if to.exists() {
        return Err(CatalogError::Invalid(format!(
            "destination already exists: {}",
            to.display()
        )));
    }
    Ok(())
}

fn rename_folder(record: &FolderRecord) -> Result<()> {
    create_parent(&record.to)?;
    std::fs::rename(&record.from, &record.to)?;
    let Some(collateral) = &record.collateral else {
        return Ok(());
    };
    if !collateral.source.exists() {
        return Ok(());
    }
    if let Err(error) = rename_dir(collateral) {
        // The folder's collateral cannot be resolved at the destination: put
        // the folder back.
        let _ = std::fs::rename(&record.to, &record.from);
        return Err(error);
    }
    Ok(())
}

fn copy_folder_tree(
    source: &Path,
    target: &Path,
    ops: &CarryOps<'_>,
    relocation: Option<&MovedDir>,
    progress: &mut impl FnMut(u64, usize),
) -> Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in WalkDir::new(source).follow_links(false) {
        let entry = entry.map_err(|error| CatalogError::FileOp(error.to_string()))?;
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_symlink() {
            return Err(CatalogError::Invalid(format!(
                "folder contains a symlink: {}",
                entry.path().display()
            )));
        }
        let relative = entry
            .path()
            .strip_prefix(source)
            .map_err(|error| CatalogError::FileOp(error.to_string()))?;
        let mut destination = target.join(relative);
        if let Some(relocation) = relocation
            && let Ok(relative) = destination.strip_prefix(&relocation.source)
        {
            destination = relocation.target.join(relative);
        }
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&destination).map_err(|error| {
                CatalogError::FileOp(format!("{}: {error}", destination.display()))
            })?;
            continue;
        }
        if !entry.file_type().is_file() {
            return Err(CatalogError::Invalid(format!(
                "folder contains an unsupported filesystem entry: {}",
                entry.path().display()
            )));
        }
        (ops.copy)(entry.path(), &destination, None).map_err(|error| {
            CatalogError::FileOp(format!("{}: {error}", entry.path().display()))
        })?;
        let bytes = entry
            .metadata()
            .map_err(|error| CatalogError::FileOp(error.to_string()))?
            .len();
        progress(bytes, 1);
    }
    Ok(())
}

fn carry_folder_tree(
    record: &FolderRecord,
    ops: &CarryOps<'_>,
    progress: &mut impl FnMut(u64, usize),
) -> Result<()> {
    copy_folder_tree(
        &record.from,
        &record.to,
        ops,
        record.collateral.as_ref(),
        progress,
    )?;
    if let Some(collateral) = &record.collateral
        && !collateral.source.starts_with(&record.to)
        && collateral.source.try_exists()?
    {
        copy_folder_tree(&collateral.source, &collateral.target, ops, None, progress)?;
    }
    Ok(())
}

fn relocate_collateral(record: &FolderRecord) -> Result<()> {
    let Some(collateral) = &record.collateral else {
        return Ok(());
    };
    if !collateral.source.exists() && collateral.target.exists() {
        return Ok(());
    }
    if collateral.source.exists() {
        rename_dir(collateral)?;
    }
    Ok(())
}

/// After the catalog points at the verified copy, remove originals according
/// to the recorded policy. A refusal keeps remaining sources and its reason;
/// the destination remains the catalog's safe, complete copy.
pub fn discard_crossed_folder_source(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<DiscardOutcome> {
    let Some(record) = journal.folder.as_mut() else {
        return Ok(DiscardOutcome::default());
    };
    if !record.crossed_volume || record.phase != FileOpPhase::CatalogDone {
        return Ok(DiscardOutcome::default());
    }
    let totals = folder_tree_totals(&record.from).unwrap_or_default();
    let mut outcome = DiscardOutcome::default();
    match discard_folder_sources(record, journal.source_disposal, ops) {
        Ok(()) => {
            outcome.files = totals.files;
            record.error = None;
        }
        Err(reason) => {
            let reason = format!("{}: {reason}", record.from.display());
            record.error = Some(reason.clone());
            outcome.stopped = Some(reason);
        }
    }
    record.ts = Utc::now();
    write_journal(journal_dir, journal)?;
    Ok(outcome)
}

fn discard_folder_sources(
    record: &FolderRecord,
    policy: SourceDisposal,
    ops: &CarryOps<'_>,
) -> std::result::Result<(), String> {
    if record
        .from
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        discard_folder_tree(record, policy, ops)?;
    }
    if let Some(collateral) = &record.collateral
        && !collateral.source.starts_with(&record.to)
        && collateral
            .source
            .try_exists()
            .map_err(|error| error.to_string())?
    {
        let mut external = record.clone();
        external.from = collateral.source.clone();
        external.to = collateral.target.clone();
        external.collateral = None;
        discard_folder_tree(&external, policy, ops)?;
    }
    Ok(())
}

/// Walk only the remaining source tree. Never recursively erase a directory:
/// new files or changed copies must survive a cleanup retry.
fn discard_folder_tree(
    record: &FolderRecord,
    policy: SourceDisposal,
    ops: &CarryOps<'_>,
) -> std::result::Result<(), String> {
    let mut directories = Vec::new();
    for entry in WalkDir::new(&record.from).follow_links(false) {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().is_dir() {
            directories.push(entry.path().to_path_buf());
            continue;
        }
        if !entry.file_type().is_file() {
            return Err(format!(
                "source contains an unsupported entry: {}",
                entry.path().display()
            ));
        }
        let relative = entry
            .path()
            .strip_prefix(&record.from)
            .map_err(|error| error.to_string())?;
        let mut target = record.to.join(relative);
        if let Some(collateral) = &record.collateral
            && let Ok(relative) = target.strip_prefix(&collateral.source)
        {
            target = collateral.target.join(relative);
        }
        let bytes = entry.metadata().map_or(0, |metadata| metadata.len());
        let checked = if policy == SourceDisposal::Trash {
            destination_matches(entry.path(), &target)
                .and_then(|()| (ops.copy)(entry.path(), &target, None))
        } else {
            discard_verified_file(
                &MovedFile {
                    kind: crate::collaterals::CollateralKind::Photo,
                    source: entry.path().to_path_buf(),
                    target,
                },
                policy,
                ops,
            )
            .map(|_| ())
        };
        checked.map_err(|reason| format!("{}: {reason}", entry.path().display()))?;
        (ops.progress)(bytes, 1);
    }
    if policy == SourceDisposal::Trash {
        return (ops.trash)(&record.from);
    }
    for directory in directories.into_iter().rev() {
        std::fs::remove_dir(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    Ok(())
}

fn rename_dir(dir: &MovedDir) -> Result<()> {
    create_parent(&dir.target)?;
    std::fs::rename(&dir.source, &dir.target)?;
    Ok(())
}

fn create_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Put the folder and its collateral directory back. The inverse is read from
/// the journal: after the move the naming rules can derive only the new names.
pub fn undo_folder_move(journal: &FileOpJournal, journal_dir: &Path) -> Result<FileOpJournal> {
    if journal
        .folder
        .as_ref()
        .is_some_and(|record| record.crossed_volume)
    {
        return Err(CatalogError::Invalid(
            "cross-volume folder undo requires copy and trash operations".to_string(),
        ));
    }
    let mut undone = journal.clone();
    let Some(record) = undone.folder.as_mut() else {
        return Ok(undone);
    };
    if record.phase != FileOpPhase::FilesDone
        && record.phase != FileOpPhase::CatalogDone
        && record.phase != FileOpPhase::Committed
    {
        return Ok(undone);
    }

    let inverse = record.collateral.as_ref().map(|dir| MovedDir {
        source: dir.target.clone(),
        target: dir.source.clone(),
    });
    let outcome = inverse
        .filter(|dir| dir.source.exists())
        .map_or(Ok(()), |dir| rename_dir(&dir))
        .and_then(|()| Ok(std::fs::rename(&record.to, &record.from)?));

    match outcome {
        Ok(()) => record.phase = FileOpPhase::RolledBack,
        Err(error) => {
            record.phase = FileOpPhase::Failed;
            record.error = Some(error.to_string());
        }
    }
    record.ts = Utc::now();
    write_journal(journal_dir, &undone)?;
    Ok(undone)
}

/// Undo a crossing by making and verifying a second complete copy before the
/// catalog is repointed. Cleanup is a separate, journaled step.
/// Files added after the move travel back as well.
pub fn undo_crossed_folder_move(
    journal: &FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<FileOpJournal> {
    let mut undone = journal.clone();
    let Some(record) = undone.folder.as_mut() else {
        return Ok(undone);
    };
    if !record.crossed_volume
        || !matches!(
            record.phase,
            FileOpPhase::FilesDone | FileOpPhase::CatalogDone | FileOpPhase::Committed
        )
    {
        return Ok(undone);
    }
    let inverse = inverse_folder_record(record);
    let restored = carry_folder_tree(&inverse, ops, &mut |_, _| {});
    if restored.is_ok() {
        record.phase = FileOpPhase::UndoFilesDone;
    }
    record.error = restored.err().map(|error| error.to_string());
    record.ts = Utc::now();
    write_journal(journal_dir, &undone)?;
    Ok(undone)
}

pub fn discard_undone_folder_source(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<DiscardOutcome> {
    let Some(record) = journal.folder.as_mut() else {
        return Ok(DiscardOutcome::default());
    };
    if record.phase != FileOpPhase::UndoCatalogDone {
        return Ok(DiscardOutcome::default());
    }
    let inverse = inverse_folder_record(record);
    let outcome = DiscardOutcome {
        stopped: discard_folder_sources(&inverse, journal.source_disposal, ops).err(),
        ..Default::default()
    };
    record.error = outcome.stopped.clone();
    if outcome.stopped.is_none() {
        record.phase = FileOpPhase::RolledBack;
    }
    record.ts = Utc::now();
    write_journal(journal_dir, journal)?;
    Ok(outcome)
}

fn inverse_folder_record(record: &FolderRecord) -> FolderRecord {
    let mut inverse = record.clone();
    inverse.from = record.to.clone();
    inverse.to = record.from.clone();
    inverse.collateral = record.collateral.as_ref().map(|collateral| {
        if let (Ok(old), Ok(new)) = (
            collateral.source.strip_prefix(&record.to),
            collateral.target.strip_prefix(&record.to),
        ) {
            MovedDir {
                source: record.from.join(new),
                target: record.from.join(old),
            }
        } else {
            MovedDir {
                source: collateral.target.clone(),
                target: collateral.source.clone(),
            }
        }
    });
    inverse
}
