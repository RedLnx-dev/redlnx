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

//! Erasing a photo's bytes, and the system trash as the register of it.
//!
//! A delete carries every collateral the photo owns ([`crate::collaterals`]).
//! Bytes go to the system trash; when the platform refuses a path the operation
//! stops and names it. Permanent delete is only an explicit user choice, never
//! a fallback for a missing trash.
//!
//! Mask rasters are shared by content, so one leaves only when no remaining
//! sidecar references it.
//!
//! The system trash is the only register of what can come back (original
//! location, deletion time). Item ids are opaque and per-platform, so they are
//! never persisted: selectors answer with indices into the caller's list.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, photo_sidecar_path};
use crate::collaterals::{CollateralKind, collaterals_of};
use crate::error::Result;
use crate::fileops_journal::{
    FileOp, FileOpJournal, FileOpPhase, MovedFile, PhotoRecord, append_photo_changes,
    read_journals, write_journal,
};
use crate::fileops_plan::{PlanInput, file_bytes, normalized, under_any_root};
use crate::mask_selection_file::referenced_rasters;

/// How long a trashed photo of ours stays recoverable before the idle purge
/// takes it.
pub const TRASH_TTL_DAYS: i64 = 30;
/// Items within this many days of [`TRASH_TTL_DAYS`] are reported as expiring.
pub const TRASH_EXPIRY_WARNING_DAYS: i64 = 7;

/// How the bytes leave. The trash is the default because it is recoverable;
/// permanent is a second, separate confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteMode {
    Trash,
    Permanent,
}

impl DeleteMode {
    fn op(self) -> FileOp {
        match self {
            DeleteMode::Trash => FileOp::Trash,
            DeleteMode::Permanent => FileOp::DeletePermanently,
        }
    }
}

/// One photo's share of a delete: every file that leaves with it, and the bytes
/// they hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePhoto {
    pub asset_id: Uuid,
    pub content_fingerprint: Option<String>,
    pub path: PathBuf,
    /// Source and target are the same path: where a restore brings the file
    /// back (the trash item id is opaque and not journalled).
    pub files: Vec<MovedFile>,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteTotals {
    pub photos: usize,
    pub files: usize,
    pub bytes: u64,
    /// Rasters also referenced by a photo that stays. Left on disk and excluded
    /// from the freed bytes; reported so the total adds up.
    pub shared_rasters_kept: usize,
}

/// What a delete would take, and how much it frees. The confirm dialog and the
/// delete both read this, so the approved number matches what leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePlan {
    pub photos: Vec<DeletePhoto>,
    pub totals: DeleteTotals,
}

pub fn plan_delete(photos: &[PlanInput], placement: &CollateralPlacement) -> Result<DeletePlan> {
    let mut resolved = Vec::with_capacity(photos.len());
    let mut leaving_sidecars = HashSet::new();
    for input in photos {
        let collaterals = collaterals_of(&input.photo_path, placement)?;
        leaving_sidecars.extend(
            collaterals
                .iter()
                .filter(|collateral| collateral.kind == CollateralKind::Sidecar)
                .map(|collateral| collateral.path.clone()),
        );
        resolved.push((input, collaterals));
    }

    // One directory answer per shoot, not one per photo.
    let mut keepers: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut shared_rasters_kept = 0usize;
    let mut planned = Vec::with_capacity(resolved.len());
    for (input, collaterals) in resolved {
        let sidecar_dir = sidecar_dir_of(&input.photo_path, placement)?;
        if !keepers.contains_key(&sidecar_dir) {
            let referenced = referenced_rasters(&sidecar_dir, &leaving_sidecars)?;
            keepers.insert(sidecar_dir.clone(), referenced);
        }
        let referenced = &keepers[&sidecar_dir];

        let mut files = Vec::new();
        let mut bytes = 0u64;
        for collateral in collaterals.iter().filter(|collateral| collateral.exists) {
            if collateral.kind == CollateralKind::MaskRaster
                && collateral
                    .path
                    .file_name()
                    .is_some_and(|name| referenced.contains(name.to_string_lossy().as_ref()))
            {
                shared_rasters_kept += 1;
                continue;
            }
            bytes += file_bytes(&collateral.path);
            files.push(MovedFile {
                kind: collateral.kind,
                source: collateral.path.clone(),
                target: collateral.path.clone(),
            });
        }
        planned.push(DeletePhoto {
            asset_id: input.asset_id,
            content_fingerprint: input.content_fingerprint.clone(),
            path: input.photo_path.clone(),
            files,
            bytes,
        });
    }

    let totals = DeleteTotals {
        photos: planned.len(),
        files: planned.iter().map(|photo| photo.files.len()).sum(),
        bytes: planned.iter().map(|photo| photo.bytes).sum(),
        shared_rasters_kept,
    };
    Ok(DeletePlan {
        photos: planned,
        totals,
    })
}

/// Where the delete gave up, and why. Everything after it is untouched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteStop {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct DeleteOutcome {
    pub journal: FileOpJournal,
    pub deleted_files: usize,
    pub freed_bytes: u64,
    pub stopped: Option<DeleteStop>,
}

/// Send the planned files away, journalling every photo before the first byte
/// moves, so a resume never meets a state the journal does not describe.
///
/// `remove` is the platform operation: the system trash, or the permanent unlink
/// the user asked for. The first path it refuses stops the whole delete (a
/// volume without a recycle bin refuses every path on it).
///
/// Only a photo whose record reads [`FileOpPhase::FilesDone`] may lose its
/// catalog row. A photo that stopped part-way keeps it, so the row still points
/// at a file the trash can give back.
pub fn delete_planned(
    plan: &DeletePlan,
    mode: DeleteMode,
    journal_dir: &Path,
    remove: impl Fn(&Path) -> std::result::Result<(), String>,
) -> Result<DeleteOutcome> {
    let mut journal = FileOpJournal {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        op_id: Uuid::now_v7(),
        op: mode.op(),
        photos: plan.photos.iter().map(planned_record).collect(),
        folder: None,
    };
    write_journal(journal_dir, &journal)?;

    let mut deleted_files = 0usize;
    let mut freed_bytes = 0u64;
    let mut stopped = None;
    for index in 0..journal.photos.len() {
        if stopped.is_some() {
            break;
        }
        let mut refused = None;
        for file in &journal.photos[index].files {
            // Already gone from disk: nothing to send, nothing freed.
            if !file.source.try_exists().unwrap_or(false) {
                continue;
            }
            let bytes = file_bytes(&file.source);
            match remove(&file.source) {
                Ok(()) => {
                    deleted_files += 1;
                    freed_bytes += bytes;
                }
                Err(reason) => {
                    refused = Some(DeleteStop {
                        path: file.source.clone(),
                        reason,
                    });
                    break;
                }
            }
        }
        let record = &mut journal.photos[index];
        match &refused {
            None => record.phase = FileOpPhase::FilesDone,
            Some(stop) => {
                record.phase = FileOpPhase::Failed;
                record.error = Some(stop.reason.clone());
            }
        }
        record.ts = Utc::now();
        append_photo_changes(journal_dir, &journal, &[index])?;
        stopped = refused;
    }

    Ok(DeleteOutcome {
        journal,
        deleted_files,
        freed_bytes,
        stopped,
    })
}

/// The photos whose files all left — the only ones whose catalog rows may go.
pub fn erased_assets(journal: &FileOpJournal) -> Vec<Uuid> {
    journal
        .photos
        .iter()
        .filter(|record| record.phase == FileOpPhase::FilesDone)
        .map(|record| record.asset_id)
        .collect()
}

/// One item the system trash holds, in the terms the purge reasons about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItem {
    pub original_path: PathBuf,
    pub deleted_at: DateTime<Utc>,
}

/// What makes a trashed item ours, read once per listing.
///
/// Emptying a folder into the trash removes it from the folder summary, so the
/// roots alone stop answering for the items it left there. The journals name
/// every path a delete of ours sent away; a path neither under a root nor in a
/// journal stays untouched.
pub struct TrashOwnership {
    roots: Vec<PathBuf>,
    trashed: HashSet<PathBuf>,
}

impl TrashOwnership {
    /// Reads `journal_dir` once. `FileOp::Trash` is the only operation that puts
    /// bytes in the trash; a stopped record does not say which of its files had
    /// already gone, so every path a trash operation planned counts as sent.
    ///
    /// A caller narrowed to one folder passes `None`: that folder is its whole
    /// scope, and a journalled path outside it belongs to another folder.
    pub fn new(roots: Vec<PathBuf>, journal_dir: Option<&Path>) -> Self {
        let trashed = journal_dir
            .map(read_journals)
            .unwrap_or_default()
            .into_iter()
            .filter(|journal| journal.op == FileOp::Trash)
            .flat_map(|journal| journal.photos)
            .flat_map(|record| record.files)
            .map(|file| normalized(&file.source))
            .collect();
        Self { roots, trashed }
    }

    fn owns(&self, path: &Path) -> bool {
        under_any_root(path, &self.roots) || self.trashed.contains(&normalized(path))
    }
}

/// Indices of the items a delete of ours put there.
///
/// The trash holds everything the user ever deleted; a purge must only touch
/// these.
pub fn ours(items: &[TrashedItem], ownership: &TrashOwnership) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| ownership.owns(&item.original_path))
        .map(|(index, _)| index)
        .collect()
}

/// Of ours, the ones deleted more than `days` ago.
pub fn ours_older_than(
    items: &[TrashedItem],
    ownership: &TrashOwnership,
    now: DateTime<Utc>,
    days: i64,
) -> Vec<usize> {
    let cutoff = now - TimeDelta::days(days);
    ours(items, ownership)
        .into_iter()
        .filter(|index| items[*index].deleted_at <= cutoff)
        .collect()
}

/// Every directory a delete of ours can have come out of: the folders the
/// catalog holds photos in, plus the app-storage collateral root, which lives
/// outside them entirely when the sidecars do not sit beside the photos.
pub fn trash_roots(photo_dirs: &[PathBuf], placement: &CollateralPlacement) -> Vec<PathBuf> {
    let mut roots = photo_dirs.to_vec();
    if let CollateralPlacement::AppStorage(root) = placement {
        roots.push(root.clone());
    }
    roots
}

/// Record what came back. Written after the restore, unlike the delete: the
/// restored state is re-derivable (re-registration is idempotent), so this
/// journal is an audit trail, not a resume source.
pub fn restore_journal(photos: Vec<PhotoRecord>) -> FileOpJournal {
    FileOpJournal {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        op_id: Uuid::now_v7(),
        op: FileOp::Restore,
        photos,
        folder: None,
    }
}

fn planned_record(photo: &DeletePhoto) -> PhotoRecord {
    PhotoRecord {
        asset_id: photo.asset_id,
        content_fingerprint: photo.content_fingerprint.clone(),
        source: photo.path.clone(),
        target: photo.path.clone(),
        files: photo.files.clone(),
        crossed_volume: false,
        phase: FileOpPhase::Planned,
        ts: Utc::now(),
        error: None,
    }
}

fn sidecar_dir_of(photo_path: &Path, placement: &CollateralPlacement) -> Result<PathBuf> {
    let sidecar = photo_sidecar_path(photo_path, placement)?;
    Ok(sidecar
        .parent()
        .map_or_else(|| sidecar.clone(), Path::to_path_buf))
}
