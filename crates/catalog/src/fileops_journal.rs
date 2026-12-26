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

use std::collections::HashSet;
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

/// What tells a carried file from another that took its name, recorded before
/// the first byte moves for resume and rollback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileIdentity {
    /// The file's place on its volume, which a rename keeps: nothing is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<(u64, u64)>,
    /// The content of a file that crosses volumes; empty for one that does not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub blake3: String,
    #[serde(default)]
    pub bytes: u64,
}

/// Per-file transfer progress within a photo record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FileStage {
    #[default]
    AtSource,
    /// Parked at `temp_path` during a two-phase case-only rename hop.
    InTemp,
    AtTarget,
    Restored,
    RollbackFailed,
}

/// Persisted per-file state for resume, rollback, undo, and temp-hop recovery.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileStepState {
    #[serde(default)]
    pub stage: FileStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_path: Option<PathBuf>,
}

/// Auxiliary operation metadata stored as appended JSON object lines inside the
/// same `{op_id}.json` journal file, keeping [`FileOpJournal`] unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JournalMeta {
    /// RAW + JPEG/HEIC pair groups `(raw_asset_id, image_asset_id)` carried
    /// together, persisted so resume and undo compensate pairs as a unit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<(Uuid, Uuid)>,
    /// Per-photo, per-file content identities recorded before the first move.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_identities: Vec<Vec<Option<FileIdentity>>>,
    /// Per-photo, per-file step state updated as files move or roll back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_states: Vec<Vec<FileStepState>>,
    /// True while an undo pass is actively moving bytes back before stamping
    /// `UndoFilesDone`, so watched folders treat its paths as in flight.
    #[serde(default, skip_serializing_if = "is_false")]
    pub undoing: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl JournalMeta {
    pub(crate) fn is_empty(&self) -> bool {
        self.pairs.is_empty()
            && self.file_identities.is_empty()
            && self.file_states.is_empty()
            && !self.undoing
    }

    pub(crate) fn file_identity(
        &self,
        photo_index: usize,
        file_index: usize,
    ) -> Option<&FileIdentity> {
        self.file_identities
            .get(photo_index)
            .and_then(|files| files.get(file_index))
            .and_then(Option::as_ref)
    }

    pub(crate) fn file_state(&self, photo_index: usize, file_index: usize) -> FileStepState {
        self.file_states
            .get(photo_index)
            .and_then(|files| files.get(file_index))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn set_file_state(
        &mut self,
        photo_index: usize,
        file_index: usize,
        state: FileStepState,
    ) {
        if self.file_states.len() <= photo_index {
            self.file_states.resize_with(photo_index + 1, Vec::new);
        }
        let photo_states = &mut self.file_states[photo_index];
        if photo_states.len() <= file_index {
            photo_states.resize_with(file_index + 1, FileStepState::default);
        }
        photo_states[file_index] = state;
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "metaKind", rename_all = "kebab-case")]
enum JournalExtraLine {
    Meta {
        meta: JournalMeta,
    },
    FileStep {
        photo_index: usize,
        file_index: usize,
        state: FileStepState,
    },
    Undoing {
        active: bool,
    },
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
    let existing_meta = read_journal_file_with_meta(&journal_path(dir, journal.op_id))
        .map(|(_, meta)| meta)
        .unwrap_or_default();
    write_journal_with_meta(dir, journal, &existing_meta)
}

pub(crate) fn write_journal_with_meta(
    dir: &Path,
    journal: &FileOpJournal,
    meta: &JournalMeta,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut bytes = serde_json::to_vec(journal)?;
    if !meta.is_empty() {
        bytes.push(b'\n');
        serde_json::to_writer(&mut bytes, &JournalExtraLine::Meta { meta: meta.clone() })?;
    }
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

fn append_extra_line(
    dir: &Path,
    journal: &FileOpJournal,
    meta: &JournalMeta,
    extra: &JournalExtraLine,
) -> Result<()> {
    let mut line = vec![b'\n'];
    serde_json::to_writer(&mut line, extra)?;
    let mut file = match std::fs::OpenOptions::new()
        .append(true)
        .open(journal_path(dir, journal.op_id))
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return write_journal_with_meta(dir, journal, meta);
        }
        Err(error) => return Err(error.into()),
    };
    file.write_all(&line)?;
    file.sync_data()?;
    Ok(())
}

pub(crate) fn append_file_step(
    dir: &Path,
    journal: &FileOpJournal,
    meta: &JournalMeta,
    photo_index: usize,
    file_index: usize,
    state: &FileStepState,
) -> Result<()> {
    append_extra_line(
        dir,
        journal,
        meta,
        &JournalExtraLine::FileStep {
            photo_index,
            file_index,
            state: state.clone(),
        },
    )
}

pub(crate) fn append_undoing_flag(
    dir: &Path,
    journal: &FileOpJournal,
    meta: &JournalMeta,
    active: bool,
) -> Result<()> {
    append_extra_line(dir, journal, meta, &JournalExtraLine::Undoing { active })
}

pub fn read_journal(dir: &Path, op_id: Uuid) -> Result<FileOpJournal> {
    read_journal_file(&journal_path(dir, op_id))
}

pub(crate) fn read_journal_with_meta(
    dir: &Path,
    op_id: Uuid,
) -> Result<(FileOpJournal, JournalMeta)> {
    read_journal_file_with_meta(&journal_path(dir, op_id))
}

/// Whether an undo of `op_id` was cut short while it was moving files back.
pub fn undo_interrupted(dir: &Path, op_id: Uuid) -> bool {
    read_journal_with_meta(dir, op_id).is_ok_and(|(_, meta)| meta.undoing)
}

fn read_journal_file(path: &Path) -> Result<FileOpJournal> {
    read_journal_file_with_meta(path).map(|(journal, _)| journal)
}

fn read_journal_file_with_meta(path: &Path) -> Result<(FileOpJournal, JournalMeta)> {
    let bytes = std::fs::read(path)?;
    let mut values = serde_json::Deserializer::from_slice(&bytes).into_iter::<FileOpJournal>();
    let mut journal = values
        .next()
        .ok_or_else(|| CatalogError::Invalid(format!("empty journal {}", path.display())))??;
    let mut meta = JournalMeta::default();
    let lines = bytes[values.byte_offset()..]
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    for line in lines {
        if let Ok(changes) = serde_json::from_slice::<Vec<PhotoChange>>(line) {
            for change in changes {
                if let Some(record) = journal.photos.get_mut(change.index) {
                    record.phase = change.phase;
                    record.ts = change.ts;
                    record.error = change.error;
                }
            }
            continue;
        }
        // Only a kill mid-append leaves an unparsable line (later lines are
        // whole). Its writer never returned, so the change reads as
        // unrecorded, a state every resume already handles.
        if let Ok(extra) = serde_json::from_slice::<JournalExtraLine>(line) {
            match extra {
                JournalExtraLine::Meta { meta: loaded } => meta = loaded,
                JournalExtraLine::FileStep {
                    photo_index,
                    file_index,
                    state,
                } => meta.set_file_state(photo_index, file_index, state),
                JournalExtraLine::Undoing { active } => meta.undoing = active,
            }
        }
    }
    Ok((journal, meta))
}

/// Source and destination paths referenced by unfinished file operations.
/// Watched folders skip these paths until the operation reaches a terminal
/// state so renamed or moved files are never registered as new photos.
#[derive(Debug, Default)]
pub struct InFlightPaths {
    files: HashSet<PathBuf>,
    folders: Vec<PathBuf>,
}

impl InFlightPaths {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }

    pub fn contains(&self, path: &Path) -> bool {
        if self.is_empty() {
            return false;
        }
        let key = inflight_key(path);
        self.files.contains(&key) || self.folders.iter().any(|folder| key.starts_with(folder))
    }

    pub fn contains_dir(&self, dir: &Path) -> bool {
        if self.folders.is_empty() {
            return false;
        }
        let key = inflight_key(dir);
        self.folders
            .iter()
            .any(|folder| key.starts_with(folder) || folder.starts_with(&key))
    }
}

fn inflight_key(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = crate::path_text::canonical_path_of(&absolute);
    #[cfg(any(windows, target_os = "macos"))]
    let text = text.to_lowercase();
    PathBuf::from(text)
}

fn is_terminal_phase(phase: FileOpPhase) -> bool {
    matches!(
        phase,
        FileOpPhase::Committed | FileOpPhase::Failed | FileOpPhase::RolledBack
    )
}

/// Collect every source and destination path currently in flight in any
/// non-terminal journal inside `dir`. Fail-soft on unreadable directories or
/// malformed files.
pub fn inflight_paths(dir: &Path) -> InFlightPaths {
    let mut inflight = InFlightPaths::default();
    let Ok(read) = std::fs::read_dir(dir) else {
        return inflight;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let Ok((journal, meta)) = read_journal_file_with_meta(&path) else {
            continue;
        };
        for (photo_index, record) in journal.photos.iter().enumerate() {
            let active = !is_terminal_phase(record.phase)
                || (meta.undoing
                    && matches!(
                        record.phase,
                        FileOpPhase::FilesDone | FileOpPhase::CatalogDone | FileOpPhase::Committed
                    ));
            if !active {
                continue;
            }
            inflight.files.insert(inflight_key(&record.source));
            inflight.files.insert(inflight_key(&record.target));
            for file in &record.files {
                inflight.files.insert(inflight_key(&file.source));
                inflight.files.insert(inflight_key(&file.target));
            }
            if let Some(states) = meta.file_states.get(photo_index) {
                for state in states {
                    if let Some(temp) = &state.temp_path {
                        inflight.files.insert(inflight_key(temp));
                    }
                }
            }
        }
        if let Some(folder) = &journal.folder
            && !is_terminal_phase(folder.phase)
        {
            inflight.folders.push(inflight_key(&folder.from));
            inflight.folders.push(inflight_key(&folder.to));
            if let Some(collateral) = &folder.collateral {
                inflight.folders.push(inflight_key(&collateral.source));
                inflight.folders.push(inflight_key(&collateral.target));
            }
        }
    }
    inflight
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
