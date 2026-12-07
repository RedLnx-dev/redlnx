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

//! The register of what a file operation has already done, per photo.
//!
//! No filesystem transaction spans two renames, so an interrupted run is
//! recoverable only from per-photo progress plus the list of collaterals
//! actually carried — without that list an undo guesses. Identity is the
//! fingerprint and the asset id; the paths are hints, because a move is the
//! event that invalidates them.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::collaterals::CollateralKind;
use crate::error::{CatalogError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileOp {
    Move,
    Rename,
    Trash,
    /// The alternative to the trash, and the only mode with no way back.
    DeletePermanently,
    Restore,
    /// Dropping the catalog rows and leaving every byte where it is.
    RemoveFromCatalog,
    /// Re-pointing the catalog at files moved outside the app. Carries no
    /// bytes: it records which row started pointing where.
    Relocate,
}

/// How far one photo got. The order is the progression a successful photo
/// walks; `Failed` and `RolledBack` are the two ways out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileOpPhase {
    Planned,
    /// Every file is at its target; the catalog still points at the old paths.
    /// An interrupted run found here is repaired by finishing the repoint, not
    /// by moving anything back.
    FilesDone,
    CatalogDone,
    UndoFilesDone,
    UndoCatalogDone,
    Committed,
    Failed,
    RolledBack,
}

/// Missing in older journals means trash; it never grants permanent deletion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceDisposal {
    #[default]
    Trash,
    Delete,
}

/// How a crossing proves its copies before their sources go. Missing in older
/// journals means `Verified`: their cleanup re-reads both sides, as it did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransferMode {
    /// Copy re-read through the cache; cleanup re-hashes source and target.
    #[default]
    Verified,
    /// Copy hashed while streaming and synced, never re-read; cleanup checks
    /// the destination size, and this run's stamps when it has them.
    Fast,
    /// Copy re-read from the medium past the OS cache; cleanup trusts that
    /// read only within the run that made it, and re-hashes otherwise.
    Secure,
}

/// One file carried by the operation, source and target spelled out. Both are
/// absolute: an undo reads them back after the working directory is long gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedFile {
    pub kind: CollateralKind,
    pub source: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoRecord {
    pub asset_id: Uuid,
    /// `blake3:<hex>`; absent while the backfill has not reached the photo.
    pub content_fingerprint: Option<String>,
    pub source: PathBuf,
    pub target: PathBuf,
    pub files: Vec<MovedFile>,
    /// The files were copied and the sources removed separately, because
    /// source and target sit on different volumes. Absent means a rename. A
    /// crossing's undo is a second crossing, which the user is told about.
    #[serde(default)]
    pub crossed_volume: bool,
    pub phase: FileOpPhase,
    pub ts: DateTime<Utc>,
    pub error: Option<String>,
}

/// A directory that moved, and the collateral directory that had to follow it
/// under a name the move changed ([`crate::fileops_folder`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRecord {
    pub from: PathBuf,
    pub to: PathBuf,
    #[serde(default)]
    pub crossed_volume: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collateral: Option<MovedDir>,
    pub phase: FileOpPhase,
    pub ts: DateTime<Utc>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedDir {
    pub source: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpJournal {
    pub op_id: Uuid,
    pub op: FileOp,
    #[serde(default)]
    pub source_disposal: SourceDisposal,
    #[serde(default)]
    pub transfer_mode: TransferMode,
    pub photos: Vec<PhotoRecord>,
    /// Set when the operation moved a folder: the tree carries every photo, so
    /// nothing per-photo is recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderRecord>,
}

/// The journal as one JSON value, followed by a line for each per-photo change
/// appended since that value was written. A file with no lines after the value,
/// pretty-printed or not, reads as that value.
pub fn journal_path(dir: &Path, op_id: Uuid) -> PathBuf {
    dir.join(format!("{op_id}.json"))
}

/// Replaced whole and atomically, so a kill leaves either the previous state or
/// the next one (appended lines go with the replaced file). Per-photo loops
/// append instead, since rewriting per photo is quadratic. `dir` is the
/// caller's: `redlnx-catalog` never resolves app storage.
pub fn write_journal(dir: &Path, journal: &FileOpJournal) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let bytes = serde_json::to_vec(journal)?;
    redlnx_common::canonical_io::atomic_write_canonical(&journal_path(dir, journal.op_id), &bytes)?;
    Ok(())
}

/// The fields a per-photo loop changes. A line states them in full for every
/// record it names, so a replay in order leaves each record on the last line
/// written for it.
#[derive(Serialize, Deserialize)]
struct PhotoChange {
    index: usize,
    phase: FileOpPhase,
    ts: DateTime<Utc>,
    error: Option<String>,
}

/// Persist the records at `indices` as they stand in `journal`: one line,
/// synced before this returns, so they are on disk before the caller's next
/// filesystem step. Every other field of the journal is the one the last
/// [`write_journal`] wrote.
pub(crate) fn append_photo_changes(
    dir: &Path,
    journal: &FileOpJournal,
    indices: &[usize],
) -> Result<()> {
    let changes: Vec<PhotoChange> = indices
        .iter()
        .map(|&index| {
            let record = &journal.photos[index];
            PhotoChange {
                index,
                phase: record.phase,
                ts: record.ts,
                error: record.error.clone(),
            }
        })
        .collect();
    // The line opens with its own newline, so it starts whole even after a
    // line a kill cut short.
    let mut line = vec![b'\n'];
    serde_json::to_writer(&mut line, &changes)?;
    let mut file = match std::fs::OpenOptions::new()
        .append(true)
        .open(journal_path(dir, journal.op_id))
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return write_journal(dir, journal);
        }
        Err(error) => return Err(error.into()),
    };
    file.write_all(&line)?;
    file.sync_data()?;
    Ok(())
}

pub fn read_journal(dir: &Path, op_id: Uuid) -> Result<FileOpJournal> {
    read_journal_file(&journal_path(dir, op_id))
}

fn read_journal_file(path: &Path) -> Result<FileOpJournal> {
    let bytes = std::fs::read(path)?;
    let mut values = serde_json::Deserializer::from_slice(&bytes).into_iter::<FileOpJournal>();
    let mut journal = values
        .next()
        .ok_or_else(|| CatalogError::Invalid(format!("empty journal {}", path.display())))??;
    let lines = bytes[values.byte_offset()..]
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    for line in lines {
        // Only a kill mid-append leaves an unparsable line (later lines are
        // whole). Its writer never returned, so the change reads as
        // unrecorded, a state every resume already handles.
        let Ok(changes) = serde_json::from_slice::<Vec<PhotoChange>>(line) else {
            continue;
        };
        for change in changes {
            if let Some(record) = journal.photos.get_mut(change.index) {
                record.phase = change.phase;
                record.ts = change.ts;
                record.error = change.error;
            }
        }
    }
    Ok(journal)
}

/// Every journal `dir` holds, parsed fail-soft: an unreadable directory or a
/// malformed file yields nothing. Callers only widen an answer they already
/// have, so a failure here must not fail theirs.
pub(crate) fn read_journals(dir: &Path) -> Vec<FileOpJournal> {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) => {
            tracing::debug!("file-ops: skip journal dir {} ({error})", dir.display());
            return Vec::new();
        }
    };
    let mut journals = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        match read_journal_file(&path) {
            Ok(journal) => journals.push(journal),
            Err(error) => {
                tracing::warn!("file-ops: skip malformed {} ({error})", path.display());
            }
        }
    }
    journals
}

/// What a recorded operation can still do, decided from the journal alone so
/// the UI never offers undo for a permanent delete, a relocate, or an
/// operation already rolled back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpCapability {
    /// The bytes can go back to the sources the journal recorded.
    Undo,
    /// The run was interrupted with work still planned: finish it. Offered
    /// instead of undo, because half a move is not a state to invert.
    Resume,
    /// Only the trash holds these bytes and the OS trash has no per-operation
    /// identity, so the offer is to restore the folder named in the summary.
    RestoreFolder,
    /// Nothing to offer. A permanent delete has no inverse, a relocate moved no
    /// bytes, and an operation already rolled back has already been answered.
    None,
}

/// One line of the recent-operations list: what happened, to what, and what can
/// still be done about it.
///
/// Everything here is read from the journal, never re-derived from the naming
/// rules: after a move those reproduce the current names, not the originals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationSummary {
    pub op_id: Uuid,
    pub op: FileOp,
    /// Where the operation landed, for a human: the destination folder, or the
    /// folder itself when a whole directory moved.
    pub target: String,
    pub photos: usize,
    pub failed: usize,
    pub rolled_back: usize,
    /// A crossing's undo copies bytes back rather than renaming them; the user
    /// is told before confirming.
    pub crossed_volume: bool,
    pub ts: DateTime<Utc>,
    pub phase: FileOpPhase,
    pub capability: OpCapability,
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The phase of the whole operation, worst first: an interrupted or partly
/// failed run must not read as done because most records are.
fn rollup_phase(records: &[FileOpPhase]) -> FileOpPhase {
    if records.is_empty() {
        return FileOpPhase::Planned;
    }
    if records
        .iter()
        .all(|phase| *phase == FileOpPhase::RolledBack)
    {
        return FileOpPhase::RolledBack;
    }
    if records.contains(&FileOpPhase::Planned) {
        return FileOpPhase::Planned;
    }
    for pending in [
        FileOpPhase::UndoCatalogDone,
        FileOpPhase::UndoFilesDone,
        FileOpPhase::CatalogDone,
        FileOpPhase::FilesDone,
    ] {
        if records.contains(&pending) {
            return pending;
        }
    }
    if records.contains(&FileOpPhase::Failed) {
        return FileOpPhase::Failed;
    }
    if records.iter().all(|phase| *phase == FileOpPhase::Committed) {
        return FileOpPhase::Committed;
    }
    FileOpPhase::FilesDone
}

fn capability_of(op: FileOp, phase: FileOpPhase) -> OpCapability {
    match op {
        // The only operations whose inverse is fully journaled: source, target
        // and every collateral carried beside them.
        FileOp::Move | FileOp::Rename => match phase {
            FileOpPhase::Planned
            | FileOpPhase::FilesDone
            | FileOpPhase::CatalogDone
            | FileOpPhase::UndoFilesDone
            | FileOpPhase::UndoCatalogDone => OpCapability::Resume,
            FileOpPhase::RolledBack => OpCapability::None,
            _ => OpCapability::Undo,
        },
        FileOp::Trash => OpCapability::RestoreFolder,
        // DeletePermanently has no way back; Restore and RemoveFromCatalog are
        // already inverses; Relocate moved no bytes, so undoing it would
        // invent a move.
        FileOp::DeletePermanently
        | FileOp::Restore
        | FileOp::RemoveFromCatalog
        | FileOp::Relocate => OpCapability::None,
    }
}

/// Where the operation put things, in one line.
///
/// The destination folder, not a file name (a move of many photos has one
/// destination). A trash operation is described by where the files came from,
/// the only place a restore can put them back.
fn summary_target(journal: &FileOpJournal) -> String {
    if let Some(folder) = &journal.folder {
        return display_path(&folder.to);
    }
    let Some(first) = journal.photos.first() else {
        return String::new();
    };
    let path = if journal.op == FileOp::Trash {
        &first.source
    } else {
        &first.target
    };
    path.parent().map(display_path).unwrap_or_default()
}

pub fn summarize_journal(journal: &FileOpJournal) -> OperationSummary {
    let phases: Vec<FileOpPhase> = journal
        .folder
        .iter()
        .map(|folder| folder.phase)
        .chain(journal.photos.iter().map(|record| record.phase))
        .collect();
    let phase = rollup_phase(&phases);
    let ts = journal
        .folder
        .iter()
        .map(|folder| folder.ts)
        .chain(journal.photos.iter().map(|record| record.ts))
        .max()
        .unwrap_or_else(Utc::now);
    OperationSummary {
        op_id: journal.op_id,
        op: journal.op,
        target: summary_target(journal),
        photos: journal.photos.len(),
        failed: journal
            .photos
            .iter()
            .filter(|record| record.phase == FileOpPhase::Failed || record.error.is_some())
            .count()
            + journal
                .folder
                .iter()
                .filter(|record| record.phase == FileOpPhase::Failed || record.error.is_some())
                .count(),
        rolled_back: phases
            .iter()
            .filter(|phase| **phase == FileOpPhase::RolledBack)
            .count(),
        crossed_volume: journal
            .folder
            .as_ref()
            .map(|folder| folder.crossed_volume)
            .unwrap_or(false)
            || journal.photos.iter().any(|record| record.crossed_volume),
        ts,
        phase,
        capability: capability_of(journal.op, phase),
    }
}

/// The recent operations `dir` holds, newest first, one page at a time.
///
/// Every journal is read and summarized; only the page is returned. Malformed
/// files are skipped by [`read_journals`].
pub fn recent_operations(dir: &Path, offset: usize, limit: usize) -> Vec<OperationSummary> {
    let mut summaries: Vec<OperationSummary> =
        read_journals(dir).iter().map(summarize_journal).collect();
    // Ties broken by op_id (v7, monotonic) so a page boundary is stable across
    // two calls instead of shuffling records written in the same instant.
    summaries.sort_by(|left, right| {
        right
            .ts
            .cmp(&left.ts)
            .then_with(|| right.op_id.cmp(&left.op_id))
    });
    summaries.into_iter().skip(offset).take(limit).collect()
}

/// How many operations the directory holds, for the pager. Same fail-soft read
/// as the page itself.
pub fn operations_count(dir: &Path) -> usize {
    read_journals(dir).len()
}
