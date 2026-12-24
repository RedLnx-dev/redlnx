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

//! Carrying the planned bytes, and the record that makes the carry undoable.
//!
//! Every photo is journalled before its first byte moves: no filesystem
//! transaction spans two renames, so the journal is what lets a resume finish
//! or undo a multi-photo move.

use std::path::{Path, PathBuf};

use chrono::Utc;
use redlnx_common::fingerprint::parse_fingerprint;
use serde::Serialize;
use uuid::Uuid;

use crate::collateral_path::remove_emptied_beside_dir;
use crate::collaterals::CollateralKind;
use crate::error::{CatalogError, Result};
use crate::fileops_cross_volume::{
    CarryOps, DiscardOutcome, crossing_bytes, discard_verified_file, room_for,
};
use crate::fileops_journal::{
    FileOp, FileOpJournal, FileOpPhase, MovedFile, PhotoRecord, append_photo_changes, write_journal,
};
use crate::fileops_plan::{FileOpsPlan, PhotoPlan};

/// A photo the apply will not touch, named so the refusal is traceable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum ApplyRefusal {
    /// Until the fingerprint backfill reaches it, the path is the photo's
    /// identity (collection files and sidecar records key on it), so the move
    /// waits for the fingerprint.
    MissingFingerprint { asset_id: Uuid, path: PathBuf },
    /// The RAW or the JPEG/HEIC of a pair stays because the other one cannot go.
    PairPartnerRefused { asset_id: Uuid, path: PathBuf },
}

#[derive(Debug, Clone)]
pub struct MoveOutcome {
    pub journal: FileOpJournal,
    pub refused: Vec<ApplyRefusal>,
}

/// Move the bytes of an accepted plan. The catalog still points at the old
/// paths when this returns: the caller repoints it and then marks the journal
/// through [`FileOpPhase::CatalogDone`], because only the caller owns a
/// transaction that can span the whole operation. A photo that crossed a volume
/// still has its source on disk at that point — see
/// [`crate::fileops_cross_volume::discard_carried_sources`].
pub fn move_planned_files(
    plan: &FileOpsPlan,
    op: FileOp,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<MoveOutcome> {
    move_planned_pairs(plan, op, journal_dir, ops, &[])
}

/// [`move_planned_files`] for a plan holding RAW + JPEG/HEIC pairs, given as
/// `(raw, image)` asset ids: each pair arrives whole or stays where it was.
pub fn move_planned_pairs(
    plan: &FileOpsPlan,
    op: FileOp,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
    pairs: &[(Uuid, Uuid)],
) -> Result<MoveOutcome> {
    let mut refused = Vec::new();
    let mut accepted: Vec<&PhotoPlan> = plan
        .photos
        .iter()
        .filter(|photo| match refusal_for(photo) {
            Some(refusal) => {
                refused.push(refusal);
                false
            }
            None => true,
        })
        .collect();
    let kept: Vec<Uuid> = accepted.iter().map(|photo| photo.asset_id).collect();
    accepted.retain(|photo| match partner_of(pairs, photo.asset_id) {
        Some(partner) if !kept.contains(&partner) => {
            refused.push(ApplyRefusal::PairPartnerRefused {
                asset_id: photo.asset_id,
                path: photo.source.clone(),
            });
            false
        }
        _ => true,
    });

    let mut journal = FileOpJournal {
        source_disposal: ops.source_disposal,
        transfer_mode: ops.transfer_mode,
        op_id: Uuid::now_v7(),
        op,
        photos: accepted.iter().map(|photo| planned(photo)).collect(),
        folder: None,
    };
    room_for(
        crossing_bytes(&journal),
        plan.totals.destination_available_bytes,
    )?;
    // Before the first byte: what follows is only recoverable from this file.
    write_journal(journal_dir, &journal)?;
    carry_pending(&mut journal, journal_dir, ops, pairs)?;

    Ok(MoveOutcome { journal, refused })
}

fn partner_of(pairs: &[(Uuid, Uuid)], asset_id: Uuid) -> Option<Uuid> {
    pairs.iter().find_map(|&(raw, image)| {
        (raw == asset_id)
            .then_some(image)
            .or((image == asset_id).then_some(raw))
    })
}

/// Re-drive an operation from the journal a kill left behind.
///
/// A record still at [`FileOpPhase::Planned`] may already hold files at their
/// targets and a partial copy; the carry finishes what is missing, so a resume
/// makes no second copy. Later phases need only the repoint and the discard,
/// which belong to the caller.
pub fn resume_move(
    journal: &FileOpJournal,
    journal_dir: &Path,
    available_bytes: Option<u64>,
    ops: &CarryOps<'_>,
) -> Result<MoveOutcome> {
    let mut journal = journal.clone();
    room_for(crossing_bytes(&journal), available_bytes)?;
    carry_pending(&mut journal, journal_dir, ops, &[])?;
    Ok(MoveOutcome {
        journal,
        refused: Vec::new(),
    })
}

/// Carry every record that has not left [`FileOpPhase::Planned`]. A pair fails
/// together: the second file's failure puts the first back, and a file whose
/// partner failed is not carried.
fn carry_pending(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
    pairs: &[(Uuid, Uuid)],
) -> Result<()> {
    const PARTNER_FAILED: &str = "the other file of its RAW + JPEG pair could not move";
    for index in 0..journal.photos.len() {
        if journal.photos[index].phase != FileOpPhase::Planned {
            continue;
        }
        let partner = partner_of(pairs, journal.photos[index].asset_id).and_then(|partner| {
            journal
                .photos
                .iter()
                .position(|record| record.asset_id == partner)
        });
        let carried = match partner {
            Some(partner) if journal.photos[partner].phase == FileOpPhase::Failed => {
                Err(CatalogError::FileOp(PARTNER_FAILED.into()))
            }
            _ => carry_photo(&journal.photos[index], ops),
        };
        let mut changed = vec![index];
        if carried.is_err()
            && let Some(partner) = partner
            && journal.photos[partner].phase == FileOpPhase::FilesDone
        {
            let arrived = &journal.photos[partner];
            let put_back = arrived
                .files
                .iter()
                .rev()
                .try_for_each(|file| undo_file(file, arrived.crossed_volume, ops));
            if put_back.is_ok() {
                let record = &mut journal.photos[partner];
                record.phase = FileOpPhase::Failed;
                record.error = Some(PARTNER_FAILED.into());
                changed.push(partner);
            }
        }
        let record = &mut journal.photos[index];
        match carried {
            Ok(()) => record.phase = FileOpPhase::FilesDone,
            Err(error) => {
                record.phase = FileOpPhase::Failed;
                record.error = Some(error.to_string());
            }
        }
        record.ts = Utc::now();
        append_photo_changes(journal_dir, journal, &changed)?;
    }
    Ok(())
}

fn refusal_for(photo: &PhotoPlan) -> Option<ApplyRefusal> {
    photo
        .content_fingerprint
        .is_none()
        .then(|| ApplyRefusal::MissingFingerprint {
            asset_id: photo.asset_id,
            path: photo.source.clone(),
        })
}

fn planned(photo: &PhotoPlan) -> PhotoRecord {
    PhotoRecord {
        asset_id: photo.asset_id,
        content_fingerprint: photo.content_fingerprint.clone(),
        source: photo.source.clone(),
        target: photo.target.clone(),
        files: photo.files.clone(),
        crossed_volume: !photo.same_volume,
        phase: FileOpPhase::Planned,
        ts: Utc::now(),
        error: None,
    }
}

/// One photo's files. A failure part-way returns the photo to where it started
/// before reporting: a half-carried photo loses work.
fn carry_photo(record: &PhotoRecord, ops: &CarryOps<'_>) -> Result<()> {
    let recorded = record
        .content_fingerprint
        .as_deref()
        .and_then(parse_fingerprint);
    for (index, file) in record.files.iter().enumerate() {
        // Checked against the photo's recorded identity, so a file replaced
        // between plan and carry is not carried with the catalog row following.
        let expected = recorded
            .as_deref()
            .filter(|_| file.kind == CollateralKind::Photo);
        let bytes = crate::fileops_plan::file_bytes(&file.source);
        if let Err(error) = carry_file(file, record.crossed_volume, expected, ops) {
            for done in record.files[..index].iter().rev() {
                let _ = undo_file(done, record.crossed_volume, ops);
            }
            return Err(error);
        }
        (ops.progress)(bytes, 1);
    }
    Ok(())
}

/// One file at its target.
///
/// A source gone with the target in place was delivered by a killed carry and
/// is left alone, so a resume copies nothing twice. A mask raster is copied and
/// its source kept: rasters are shared by content with photos left behind.
fn carry_file(
    file: &MovedFile,
    crossed_volume: bool,
    expected: Option<&[u8]>,
    ops: &CarryOps<'_>,
) -> Result<()> {
    create_parent(&file.target)?;
    if !file.source.exists() && file.target.exists() {
        return Ok(());
    }
    if crossed_volume {
        return (ops.copy)(&file.source, &file.target, expected).map_err(|reason| {
            CatalogError::FileOp(format!("{}: {reason}", file.source.display()))
        });
    }
    if file.kind == CollateralKind::MaskRaster {
        if !file.target.exists() {
            std::fs::copy(&file.source, &file.target)?;
        }
        return Ok(());
    }
    std::fs::rename(&file.source, &file.target)?;
    Ok(())
}

/// Put one carried file back.
///
/// A crossing's copy is removed only once the source holds the same bytes again
/// (copied back and verified, or never gone). Rasters stay on both sides, as in
/// [`carry_file`].
fn undo_file(file: &MovedFile, crossed_volume: bool, ops: &CarryOps<'_>) -> Result<()> {
    if file.kind == CollateralKind::MaskRaster {
        return Ok(());
    }
    if !crossed_volume {
        create_parent(&file.source)?;
        std::fs::rename(&file.target, &file.source)?;
        drop_emptied_collateral_dir(file);
        return Ok(());
    }
    if !file.target.exists() {
        return Ok(());
    }
    create_parent(&file.source)?;
    (ops.copy)(&file.target, &file.source, None).map_err(CatalogError::FileOp)?;
    std::fs::remove_file(&file.target)?;
    drop_emptied_collateral_dir(file);
    Ok(())
}

/// The carry created the directory at the target for this collateral: with its
/// last file gone back, the directory goes too.
fn drop_emptied_collateral_dir(file: &MovedFile) {
    if matches!(
        file.kind,
        CollateralKind::Sidecar | CollateralKind::DenoisePlane | CollateralKind::RetouchFill
    ) {
        remove_emptied_beside_dir(&file.target);
    }
}

fn create_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Put every carried file back. The plan is read from the journal: the targets'
/// naming rules depend on the source folder the photo has left.
pub fn undo_moved_files(
    journal: &FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<FileOpJournal> {
    let mut undone = journal.clone();
    for index in 0..undone.photos.len() {
        if !carried(undone.photos[index].phase) {
            continue;
        }
        let crossed = undone.photos[index].crossed_volume;
        let mut failure = None;
        for file in undone.photos[index].files.iter().rev() {
            let restore = if crossed {
                (ops.copy)(&file.target, &file.source, None).map_err(CatalogError::FileOp)
            } else {
                undo_file(file, false, ops)
            };
            if let Err(error) = restore {
                failure = Some(error.to_string());
                break;
            }
        }
        let record = &mut undone.photos[index];
        record.phase = match &failure {
            Some(_) => record.phase,
            None if crossed => FileOpPhase::UndoFilesDone,
            None => FileOpPhase::RolledBack,
        };
        record.error = failure;
        record.ts = Utc::now();
        append_photo_changes(journal_dir, &undone, &[index])?;
    }
    Ok(undone)
}

/// Whether the photo's files reached their targets — the phases an undo has
/// something to put back.
fn carried(phase: FileOpPhase) -> bool {
    matches!(
        phase,
        FileOpPhase::FilesDone | FileOpPhase::CatalogDone | FileOpPhase::Committed
    )
}

/// Position along the progression a successful photo walks. `Failed` and
/// `RolledBack` sit outside it: nothing stamps them and nothing lifts them out.
fn rank(phase: FileOpPhase) -> Option<u8> {
    match phase {
        FileOpPhase::Planned => Some(0),
        FileOpPhase::FilesDone => Some(1),
        FileOpPhase::CatalogDone => Some(2),
        FileOpPhase::Committed => Some(3),
        FileOpPhase::UndoFilesDone
        | FileOpPhase::UndoCatalogDone
        | FileOpPhase::Failed
        | FileOpPhase::RolledBack => None,
    }
}

/// Stamp everything the operation carried, once the catalog has been
/// repointed. An operation is either photos or a folder record, never a mix.
///
/// A stamp only advances: a resume re-walks finished photos, and moving one back
/// would offer its source for discarding twice.
pub fn mark_phase(
    journal: &mut FileOpJournal,
    phase: FileOpPhase,
    journal_dir: &Path,
) -> Result<()> {
    for record in &mut journal.photos {
        if advances(record.phase, phase) {
            record.phase = phase;
            record.ts = Utc::now();
        }
    }
    if let Some(record) = journal.folder.as_mut()
        && advances(record.phase, phase)
    {
        record.phase = phase;
        record.ts = Utc::now();
    }
    write_journal(journal_dir, journal)
}

fn advances(from: FileOpPhase, to: FileOpPhase) -> bool {
    carried(from) && matches!((rank(from), rank(to)), (Some(from), Some(to)) if from < to)
}

/// Finish a reverse crossing only after its catalog repoint is durable.
pub fn discard_undone_sources(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<DiscardOutcome> {
    let mut outcome = DiscardOutcome::default();
    for index in 0..journal.photos.len() {
        let record = &mut journal.photos[index];
        if record.phase != FileOpPhase::UndoCatalogDone {
            continue;
        }
        record.error = None;
        for file in record
            .files
            .iter()
            .filter(|file| file.kind != CollateralKind::MaskRaster)
        {
            let reverse = MovedFile {
                kind: file.kind,
                source: file.target.clone(),
                target: file.source.clone(),
            };
            match discard_verified_file(&reverse, journal.source_disposal, ops) {
                Ok(removed) => {
                    outcome.files += usize::from(removed);
                    drop_emptied_collateral_dir(file);
                }
                Err(error) => {
                    record.error = Some(error.clone());
                    outcome.stopped = Some(error);
                    break;
                }
            }
        }
        if record.error.is_none() {
            record.phase = FileOpPhase::RolledBack;
            outcome.photos += 1;
        }
        record.ts = Utc::now();
        append_photo_changes(journal_dir, journal, &[index])?;
        if outcome.stopped.is_some() {
            break;
        }
    }
    Ok(outcome)
}

pub fn mark_undo_catalog_done(journal: &mut FileOpJournal, journal_dir: &Path) -> Result<()> {
    for record in &mut journal.photos {
        if record.phase == FileOpPhase::UndoFilesDone {
            record.phase = FileOpPhase::UndoCatalogDone;
            record.ts = Utc::now();
        }
    }
    if let Some(record) = &mut journal.folder
        && record.phase == FileOpPhase::UndoFilesDone
    {
        record.phase = FileOpPhase::UndoCatalogDone;
        record.ts = Utc::now();
    }
    write_journal(journal_dir, journal)
}
