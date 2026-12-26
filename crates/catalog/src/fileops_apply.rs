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

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use redlnx_common::fingerprint::parse_fingerprint;
use serde::Serialize;
use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, mask_asset_dir, remove_emptied_beside_dir};
use crate::collaterals::CollateralKind;
use crate::collaterals::collaterals_of;
use crate::error::{CatalogError, Result};
use crate::fileops_cross_volume::{
    CarryOps, DiscardOutcome, crossing_bytes, discard_verified_file, room_for,
};
use crate::fileops_journal::{
    FileIdentity, FileOp, FileOpJournal, FileOpPhase, FileStage, FileStepState, JournalMeta,
    MovedFile, PhotoRecord, append_file_step, append_photo_changes, append_undoing_flag,
    read_journal_with_meta, write_journal, write_journal_with_meta,
};
use crate::fileops_plan::{
    FileOpsPlan, PhotoPlan, entry_of, landing_xmp, path_occupied, renamed_collateral,
    same_directory_entry,
};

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
    let mut meta = build_initial_meta(&journal, pairs);
    // Before the first byte: what follows is only recoverable from this file.
    write_journal_with_meta(journal_dir, &journal, &meta)?;
    carry_pending(&mut journal, &mut meta, journal_dir, ops)?;

    Ok(MoveOutcome { journal, refused })
}

fn build_initial_meta(journal: &FileOpJournal, pairs: &[(Uuid, Uuid)]) -> JournalMeta {
    let file_identities = journal
        .photos
        .iter()
        .map(|record| {
            record
                .files
                .iter()
                .map(|file| identity_of(file, record.crossed_volume))
                .collect()
        })
        .collect();
    let file_states = journal
        .photos
        .iter()
        .map(|record| vec![FileStepState::default(); record.files.len()])
        .collect();
    JournalMeta {
        pairs: pairs.to_vec(),
        file_identities,
        file_states,
        undoing: false,
    }
}

/// A rename moves no content and reads none. A crossing reads everything as it
/// copies: the photo is checked there against its catalog fingerprint.
fn identity_of(file: &MovedFile, crossed: bool) -> Option<FileIdentity> {
    if crossed {
        return (file.kind != CollateralKind::Photo)
            .then(|| hash_regular_file(&file.source).ok())
            .flatten();
    }
    entry_of(&file.source).map(|entry| FileIdentity {
        entry: Some(entry),
        ..FileIdentity::default()
    })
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
/// targets and a partial copy; the carry verifies identities before accepting
/// already-delivered files, so a resume makes no second copy and never adopts
/// foreign bytes. Later phases need only the repoint and the discard, which
/// belong to the caller.
pub fn resume_move(
    journal: &FileOpJournal,
    journal_dir: &Path,
    available_bytes: Option<u64>,
    ops: &CarryOps<'_>,
) -> Result<MoveOutcome> {
    let mut journal = journal.clone();
    let mut meta = read_journal_with_meta(journal_dir, journal.op_id)
        .map(|(_, meta)| meta)
        .unwrap_or_default();
    room_for(crossing_bytes(&journal), available_bytes)?;
    carry_pending(&mut journal, &mut meta, journal_dir, ops)?;
    Ok(MoveOutcome {
        journal,
        refused: Vec::new(),
    })
}

enum CarryPhotoOutcome {
    Carried,
    FailedClean(String),
    RollbackIncomplete(String),
}

/// Carry every record that has not left [`FileOpPhase::Planned`]. A pair fails
/// together: the second file's failure puts the first back, and a file whose
/// partner failed is not carried. Incomplete rollbacks stay at `Planned` with
/// their error persisted so recovery can finish them instead of silently
/// committing a split pair.
fn carry_pending(
    journal: &mut FileOpJournal,
    meta: &mut JournalMeta,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<()> {
    const PARTNER_FAILED: &str = "the other file of its RAW + JPEG pair could not move";
    let pairs = meta.pairs.clone();
    for index in 0..journal.photos.len() {
        if journal.photos[index].phase != FileOpPhase::Planned {
            continue;
        }
        let partner = partner_of(&pairs, journal.photos[index].asset_id).and_then(|partner| {
            journal
                .photos
                .iter()
                .position(|record| record.asset_id == partner)
        });
        let outcome = match partner {
            Some(partner)
                if journal.photos[partner].phase == FileOpPhase::Failed
                    || (journal.photos[partner].phase == FileOpPhase::Planned
                        && journal.photos[partner].error.is_some()) =>
            {
                // An earlier run can have left files of this one at its target.
                match rollback_photo_files(index, journal, meta, journal_dir, ops) {
                    Ok(()) => CarryPhotoOutcome::FailedClean(PARTNER_FAILED.into()),
                    Err(error) => CarryPhotoOutcome::RollbackIncomplete(format!(
                        "{PARTNER_FAILED}; rollback incomplete: {error}"
                    )),
                }
            }
            _ => carry_photo(index, journal, meta, journal_dir, ops),
        };
        let mut changed = vec![index];
        if !matches!(outcome, CarryPhotoOutcome::Carried)
            && let Some(partner) = partner
            && journal.photos[partner].phase == FileOpPhase::FilesDone
        {
            match rollback_photo_files(partner, journal, meta, journal_dir, ops) {
                Ok(()) => {
                    let record = &mut journal.photos[partner];
                    record.phase = FileOpPhase::Failed;
                    record.error = Some(PARTNER_FAILED.into());
                    record.ts = Utc::now();
                    changed.push(partner);
                }
                Err(rollback_error) => {
                    // Keep partner out of `FilesDone` so the catalog never repoints
                    // one half of a split pair, and keep it resumable.
                    let record = &mut journal.photos[partner];
                    record.phase = FileOpPhase::Planned;
                    record.error = Some(format!(
                        "{PARTNER_FAILED}; rollback incomplete: {rollback_error}"
                    ));
                    record.ts = Utc::now();
                    changed.push(partner);
                }
            }
        }
        let record = &mut journal.photos[index];
        match outcome {
            CarryPhotoOutcome::Carried => {
                record.phase = FileOpPhase::FilesDone;
                record.error = None;
            }
            CarryPhotoOutcome::FailedClean(error) => {
                record.phase = FileOpPhase::Failed;
                record.error = Some(error);
            }
            CarryPhotoOutcome::RollbackIncomplete(error) => {
                record.phase = FileOpPhase::Planned;
                record.error = Some(error);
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
/// before reporting: a half-carried photo loses work, and any rollback failure
/// is persisted rather than ignored.
fn carry_photo(
    photo_index: usize,
    journal: &FileOpJournal,
    meta: &mut JournalMeta,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> CarryPhotoOutcome {
    let record = &journal.photos[photo_index];
    let recorded = record
        .content_fingerprint
        .as_deref()
        .and_then(parse_fingerprint);
    let strict_fp = record
        .content_fingerprint
        .as_deref()
        .and_then(parse_blake3_256);
    for index in 0..record.files.len() {
        let file = &record.files[index];
        let expected = recorded
            .as_deref()
            .filter(|_| file.kind == CollateralKind::Photo);
        let catalog_fp = strict_fp
            .as_ref()
            .filter(|_| file.kind == CollateralKind::Photo);
        let bytes = crate::fileops_plan::file_bytes(&file.source);
        if let Err(error) = carry_file(
            photo_index,
            index,
            journal,
            meta,
            journal_dir,
            expected,
            catalog_fp,
            ops,
        ) {
            let mut rollback_errors = Vec::new();
            for prev in (0..index).rev() {
                if let Err(rb_error) =
                    rollback_one_file(photo_index, prev, journal, meta, journal_dir, ops)
                {
                    let failed_state = FileStepState {
                        stage: FileStage::RollbackFailed,
                        temp_path: meta.file_state(photo_index, prev).temp_path,
                    };
                    meta.set_file_state(photo_index, prev, failed_state.clone());
                    let _ = append_file_step(
                        journal_dir,
                        journal,
                        meta,
                        photo_index,
                        prev,
                        &failed_state,
                    );
                    rollback_errors.push(format!(
                        "{}: {rb_error}",
                        record.files[prev].target.display()
                    ));
                }
            }
            if rollback_errors.is_empty() {
                return CarryPhotoOutcome::FailedClean(error.to_string());
            }
            return CarryPhotoOutcome::RollbackIncomplete(format!(
                "{error}; rollback incomplete: {}",
                rollback_errors.join("; ")
            ));
        }
        (ops.progress)(bytes, 1);
    }
    CarryPhotoOutcome::Carried
}

fn rollback_photo_files(
    photo_index: usize,
    journal: &FileOpJournal,
    meta: &mut JournalMeta,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> std::result::Result<(), String> {
    let file_count = journal.photos[photo_index].files.len();
    let mut errors = Vec::new();
    for file_index in (0..file_count).rev() {
        // Never moved: a file that took its new name meanwhile is not ours.
        if meta.file_state(photo_index, file_index).stage == FileStage::AtSource
            && path_occupied(&journal.photos[photo_index].files[file_index].source)
        {
            continue;
        }
        if let Err(error) =
            rollback_one_file(photo_index, file_index, journal, meta, journal_dir, ops)
        {
            let failed_state = FileStepState {
                stage: FileStage::RollbackFailed,
                temp_path: meta.file_state(photo_index, file_index).temp_path,
            };
            meta.set_file_state(photo_index, file_index, failed_state.clone());
            let _ = append_file_step(
                journal_dir,
                journal,
                meta,
                photo_index,
                file_index,
                &failed_state,
            );
            errors.push(format!(
                "{}: {error}",
                journal.photos[photo_index].files[file_index]
                    .target
                    .display()
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// One file at its target.
///
/// A source gone with the target in place is accepted only once the target's
/// content identity matches what the journal recorded, so a resume neither
/// copies twice nor adopts unrelated bytes. Same-volume moves use atomic
/// no-replace renames (or a journaled temp hop for case-only renames).
#[allow(clippy::too_many_arguments)]
fn carry_file(
    photo_index: usize,
    file_index: usize,
    journal: &FileOpJournal,
    meta: &mut JournalMeta,
    journal_dir: &Path,
    expected: Option<&[u8]>,
    catalog_fp: Option<&[u8; blake3::OUT_LEN]>,
    ops: &CarryOps<'_>,
) -> Result<()> {
    let record = &journal.photos[photo_index];
    let file = &record.files[file_index];
    let step = meta.file_state(photo_index, file_index);
    let expected_id = meta.file_identity(photo_index, file_index).cloned();

    // Crash recovery for a journaled two-phase case-only rename hop.
    if step.stage == FileStage::InTemp
        && let Some(temp) = &step.temp_path
    {
        if path_occupied(temp) {
            rename_noreplace_checked(temp, &file.target)?;
            sync_parents(temp, &file.target)?;
            record_file_stage(
                journal_dir,
                journal,
                meta,
                photo_index,
                file_index,
                FileStage::AtTarget,
            )?;
            return Ok(());
        }
        if path_occupied(&file.target) {
            if let IdentityCheck::Mismatch(reason) =
                verify_file_identity(&file.target, expected_id.as_ref(), catalog_fp)
            {
                return Err(CatalogError::FileOp(format!(
                    "refusing unverified target {}: {reason}",
                    file.target.display()
                )));
            }
            record_file_stage(
                journal_dir,
                journal,
                meta,
                photo_index,
                file_index,
                FileStage::AtTarget,
            )?;
            return Ok(());
        }
        return Err(CatalogError::FileOp(format!(
            "missing temp-hop file: {}",
            temp.display()
        )));
    }

    create_parent(&file.target)?;
    let source_present = path_occupied(&file.source);
    let target_present = path_occupied(&file.target);

    if !source_present && target_present {
        match verify_file_identity(&file.target, expected_id.as_ref(), catalog_fp) {
            IdentityCheck::Verified | IdentityCheck::Unrecorded => {
                record_file_stage(
                    journal_dir,
                    journal,
                    meta,
                    photo_index,
                    file_index,
                    FileStage::AtTarget,
                )?;
                return Ok(());
            }
            IdentityCheck::Mismatch(reason) => {
                return Err(CatalogError::FileOp(format!(
                    "refusing unverified target {}: {reason}",
                    file.target.display()
                )));
            }
        }
    }

    if !source_present {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("source file is missing: {}", file.source.display()),
        )
        .into());
    }

    if std::fs::symlink_metadata(&file.source)?
        .file_type()
        .is_symlink()
    {
        return Err(CatalogError::FileOp(format!(
            "refusing symlink source: {}",
            file.source.display()
        )));
    }

    if record.crossed_volume {
        (ops.copy)(&file.source, &file.target, expected).map_err(|reason| {
            CatalogError::FileOp(format!("{}: {reason}", file.source.display()))
        })?;
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            FileStage::AtTarget,
        )?;
        return Ok(());
    }

    if file.kind == CollateralKind::MaskRaster {
        copy_raster_no_replace(&file.source, &file.target)?;
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            FileStage::AtTarget,
        )?;
        return Ok(());
    }

    rename_same_volume(
        &file.source,
        &file.target,
        photo_index,
        file_index,
        journal,
        journal_dir,
        meta,
        FileStage::AtTarget,
    )?;
    Ok(())
}

/// Put one carried file back during a partial forward rollback.
///
/// Uses atomic no-replace on same-volume moves so a file created at `source` in
/// the meantime is never overwritten. On a crossing, removes the target copy
/// only once `source` holds the matching bytes.
fn rollback_one_file(
    photo_index: usize,
    file_index: usize,
    journal: &FileOpJournal,
    meta: &mut JournalMeta,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<()> {
    let record = &journal.photos[photo_index];
    let file = &record.files[file_index];
    if file.kind == CollateralKind::MaskRaster {
        return Ok(());
    }
    let step = meta.file_state(photo_index, file_index);
    let expected_id = meta.file_identity(photo_index, file_index).cloned();
    let catalog_fp = (file.kind == CollateralKind::Photo)
        .then(|| {
            record
                .content_fingerprint
                .as_deref()
                .and_then(parse_blake3_256)
        })
        .flatten();

    if step.stage == FileStage::InTemp
        && let Some(temp) = &step.temp_path
        && path_occupied(temp)
    {
        rename_noreplace_checked(temp, &file.source)?;
        sync_parents(temp, &file.source)?;
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            FileStage::AtSource,
        )?;
        return Ok(());
    }

    if !record.crossed_volume {
        if !path_occupied(&file.target) && path_occupied(&file.source) {
            return match verify_file_identity(
                &file.source,
                expected_id.as_ref(),
                catalog_fp.as_ref(),
            ) {
                IdentityCheck::Verified | IdentityCheck::Unrecorded => {
                    record_file_stage(
                        journal_dir,
                        journal,
                        meta,
                        photo_index,
                        file_index,
                        FileStage::AtSource,
                    )?;
                    Ok(())
                }
                IdentityCheck::Mismatch(reason) => Err(CatalogError::FileOp(format!(
                    "cannot confirm restored source {}: {reason}",
                    file.source.display()
                ))),
            };
        }
        create_parent(&file.source)?;
        rename_same_volume(
            &file.target,
            &file.source,
            photo_index,
            file_index,
            journal,
            journal_dir,
            meta,
            FileStage::AtSource,
        )?;
        drop_emptied_collateral_dir(file);
        return Ok(());
    }
    if !path_occupied(&file.target) {
        return Ok(());
    }
    create_parent(&file.source)?;
    (ops.copy)(&file.target, &file.source, None).map_err(CatalogError::FileOp)?;
    std::fs::remove_file(&file.target)?;
    drop_emptied_collateral_dir(file);
    record_file_stage(
        journal_dir,
        journal,
        meta,
        photo_index,
        file_index,
        FileStage::AtSource,
    )?;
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

/// Adds to each carried photo what it got under its new name since (its XMP, its
/// develop, a denoised plane, Remove fills, masks), for an undo to take back with
/// it, and has each XMP go back under the name the photo reads where it returns: a
/// namesake can have come there meanwhile. An edit whose place another file has
/// taken stops the undo of its photo, which never goes back without it; a plane is
/// made again.
pub fn adopt_later_collaterals(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    placement: &CollateralPlacement,
) -> Result<()> {
    let mut meta = read_journal_with_meta(journal_dir, journal.op_id)
        .map(|(_, meta)| meta)
        .unwrap_or_default();
    let mut adopted = false;
    for (photo_index, record) in journal.photos.iter_mut().enumerate() {
        if !carried(record.phase) || !path_occupied(&record.target) {
            continue;
        }
        let there = collaterals_of(&record.target, placement)?;
        // The one the photo reads: a plain one beside it is what it left behind.
        let own_there = there.iter().any(|found| {
            found.kind == CollateralKind::Xmp
                && found.exists
                && found.path.file_stem() == record.target.file_name()
        });
        for file_index in 0..record.files.len() {
            let file = &record.files[file_index];
            if own_there
                || file.kind != CollateralKind::Xmp
                || meta.file_state(photo_index, file_index).stage == FileStage::Restored
            {
                continue;
            }
            let landing = landing_xmp(
                &record.source,
                file.source.clone(),
                &file.target,
                &record.files,
            );
            if landing != file.source {
                record.files[file_index].source = landing;
                adopted = true;
            }
        }
        for found in there {
            let known = record.files.iter().any(|file| {
                file.target == found.path || same_directory_entry(&file.target, &found.path)
            });
            if known || !found.exists {
                continue;
            }
            let source = match found.kind {
                CollateralKind::MaskRaster => {
                    let folder = mask_asset_dir(&record.target, placement)?;
                    let Ok(name) = found.path.strip_prefix(&folder) else {
                        continue;
                    };
                    mask_asset_dir(&record.source, placement)?.join(name)
                }
                CollateralKind::Xmp => {
                    let named = record.source.with_file_name(
                        crate::fileops_plan::renamed_xmp(
                            &found.path,
                            &record.target,
                            &record.source,
                        )
                        .file_name()
                        .unwrap_or_default(),
                    );
                    landing_xmp(&record.source, named, &found.path, &record.files)
                }
                _ => renamed_collateral(&found, &record.target, &record.source, placement)?,
            };
            let left_behind = own_there
                && found.kind == CollateralKind::Xmp
                && found.path.file_stem() != record.target.file_name();
            let made_again = matches!(
                found.kind,
                CollateralKind::MaskRaster | CollateralKind::DenoisePlane
            );
            if (made_again || left_behind) && path_occupied(&source) {
                continue;
            }
            let state = FileStepState {
                stage: FileStage::AtTarget,
                temp_path: None,
            };
            meta.set_file_state(photo_index, record.files.len(), state);
            record.files.push(MovedFile {
                kind: found.kind,
                source,
                target: found.path,
            });
            adopted = true;
        }
    }
    if adopted {
        write_journal_with_meta(journal_dir, journal, &meta)?;
    }
    Ok(())
}

/// Put every carried file back. The plan is read from the journal: the targets'
/// naming rules depend on the source folder the photo has left.
///
/// Both same-volume and cross-volume undos record [`FileOpPhase::UndoFilesDone`]
/// once the files are back and parent directories synced; [`FileOpPhase::RolledBack`]
/// becomes terminal only after the caller commits the catalog repoint and runs
/// [`mark_undo_catalog_done`] + [`discard_undone_sources`]. Persisted RAW + JPEG
/// pairs are undone together so a partial failure never splits a pair.
pub fn undo_moved_files(
    journal: &FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<FileOpJournal> {
    let mut undone = journal.clone();
    let mut meta = read_journal_with_meta(journal_dir, undone.op_id)
        .map(|(_, meta)| meta)
        .unwrap_or_default();
    // Files an earlier run put back, cut short before the catalog followed them:
    // another photo can have taken the place since.
    for (photo_index, record) in undone.photos.iter_mut().enumerate() {
        if record.phase != FileOpPhase::UndoFilesDone {
            continue;
        }
        let identity = record
            .files
            .iter()
            .position(|file| file.kind == CollateralKind::Photo)
            .and_then(|file_index| meta.file_identity(photo_index, file_index));
        let fingerprint = record
            .content_fingerprint
            .as_deref()
            .and_then(parse_blake3_256);
        record.error = match verify_file_identity(&record.source, identity, fingerprint.as_ref()) {
            IdentityCheck::Mismatch(reason) => Some(format!(
                "{} is not the photo that was put back: {reason}",
                record.source.display()
            )),
            IdentityCheck::Verified | IdentityCheck::Unrecorded => None,
        };
    }
    let has_carried = undone.photos.iter().any(|record| carried(record.phase));
    if !has_carried {
        return Ok(undone);
    }

    meta.undoing = true;
    let _ = append_undoing_flag(journal_dir, &undone, &meta, true);

    let groups = photo_groups(&undone, &meta.pairs);
    for group in groups {
        let active: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&idx| carried(undone.photos[idx].phase))
            .collect();
        if active.is_empty() {
            continue;
        }
        let mut restored_steps: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut failed_at: Option<(usize, String)> = None;

        for &photo_index in &active {
            let file_count = undone.photos[photo_index].files.len();
            let mut moved_back = Vec::new();
            let mut photo_error = None;
            // The photo first: when it cannot go back, nothing of it moves.
            for file_index in 0..file_count {
                match undo_single_file(
                    photo_index,
                    file_index,
                    &undone,
                    journal_dir,
                    &mut meta,
                    ops,
                ) {
                    Ok(moved_now) => {
                        if moved_now {
                            moved_back.push(file_index);
                        }
                    }
                    Err(error) => {
                        photo_error = Some(error.to_string());
                        break;
                    }
                }
            }
            restored_steps.push((photo_index, moved_back));
            if let Some(error) = photo_error {
                failed_at = Some((photo_index, error));
                break;
            }
        }

        match failed_at {
            None => {
                for &photo_index in &active {
                    let record = &mut undone.photos[photo_index];
                    record.phase = FileOpPhase::UndoFilesDone;
                    record.error = None;
                    record.ts = Utc::now();
                }
                append_photo_changes(journal_dir, &undone, &active)?;
            }
            Some((failed_index, error)) => {
                const PAIR_UNDO_FAILED: &str =
                    "the other file of its RAW + JPEG pair could not be restored";
                // Take away again what this attempt put back, so neither the
                // failing photo nor its pair partner is left split across source
                // and target.
                let mut compensation_errors: Vec<(usize, Vec<String>)> = Vec::new();
                for (photo_index, moved_files) in restored_steps.into_iter().rev() {
                    let mut errs = Vec::new();
                    for file_index in moved_files.into_iter().rev() {
                        let record = &undone.photos[photo_index];
                        let file = &record.files[file_index];
                        let copied =
                            record.crossed_volume || file.kind == CollateralKind::MaskRaster;
                        let taken_back = if copied {
                            drop_restored_copy(file).and_then(|()| {
                                record_file_stage(
                                    journal_dir,
                                    &undone,
                                    &mut meta,
                                    photo_index,
                                    file_index,
                                    FileStage::AtTarget,
                                )
                            })
                        } else {
                            create_parent(&file.target).and_then(|()| {
                                rename_same_volume(
                                    &file.source,
                                    &file.target,
                                    photo_index,
                                    file_index,
                                    &undone,
                                    journal_dir,
                                    &mut meta,
                                    FileStage::AtTarget,
                                )
                            })
                        };
                        if let Err(comp_err) = taken_back {
                            let failed_state = FileStepState {
                                stage: FileStage::RollbackFailed,
                                temp_path: meta.file_state(photo_index, file_index).temp_path,
                            };
                            meta.set_file_state(photo_index, file_index, failed_state.clone());
                            let _ = append_file_step(
                                journal_dir,
                                &undone,
                                &meta,
                                photo_index,
                                file_index,
                                &failed_state,
                            );
                            errs.push(format!("{}: {comp_err}", file.source.display()));
                        }
                    }
                    if !errs.is_empty() {
                        compensation_errors.push((photo_index, errs));
                    }
                }

                for &photo_index in &active {
                    let base = if photo_index == failed_index {
                        error.clone()
                    } else {
                        PAIR_UNDO_FAILED.to_string()
                    };
                    let extra = compensation_errors
                        .iter()
                        .find(|(idx, _)| *idx == photo_index)
                        .map(|(_, errs)| format!("; rollback incomplete: {}", errs.join("; ")));
                    let record = &mut undone.photos[photo_index];
                    record.error = Some(match extra {
                        Some(suffix) => format!("{base}{suffix}"),
                        None => base,
                    });
                    record.ts = Utc::now();
                }
                append_photo_changes(journal_dir, &undone, &active)?;
            }
        }
    }

    meta.undoing = false;
    let _ = append_undoing_flag(journal_dir, &undone, &meta, false);
    Ok(undone)
}

/// Removes the copy of `file` an undo put at its source, while the one it was made
/// from still holds the same bytes: either can have been written since.
fn drop_restored_copy(file: &MovedFile) -> Result<()> {
    let (copy, original) = (
        hash_regular_file(&file.source)?,
        hash_regular_file(&file.target)?,
    );
    if copy != original {
        return Err(CatalogError::FileOp(format!(
            "{} was changed since and stays",
            file.source.display()
        )));
    }
    std::fs::remove_file(&file.source)?;
    drop_emptied_collateral_dir(&MovedFile {
        kind: file.kind,
        source: file.target.clone(),
        target: file.source.clone(),
    });
    Ok(())
}

fn photo_groups(journal: &FileOpJournal, pairs: &[(Uuid, Uuid)]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; journal.photos.len()];
    let mut groups = Vec::new();
    for index in 0..journal.photos.len() {
        if visited[index] {
            continue;
        }
        visited[index] = true;
        let mut group = vec![index];
        if let Some(partner_id) = partner_of(pairs, journal.photos[index].asset_id)
            && let Some(partner_idx) = journal
                .photos
                .iter()
                .position(|record| record.asset_id == partner_id)
            && !visited[partner_idx]
        {
            visited[partner_idx] = true;
            group.push(partner_idx);
        }
        groups.push(group);
    }
    groups
}

/// Restore one file during [`undo_moved_files`]. Returns whether this call put it
/// at its source, by a rename or, for a mask and on a crossing, by a copy: what
/// was there already is not the attempt's to take away again.
fn undo_single_file(
    photo_index: usize,
    file_index: usize,
    journal: &FileOpJournal,
    journal_dir: &Path,
    meta: &mut JournalMeta,
    ops: &CarryOps<'_>,
) -> Result<bool> {
    let record = &journal.photos[photo_index];
    let file = &record.files[file_index];
    let crossed = record.crossed_volume;
    let step = meta.file_state(photo_index, file_index);
    let expected_id = meta.file_identity(photo_index, file_index).cloned();
    let catalog_fp = (file.kind == CollateralKind::Photo)
        .then(|| {
            record
                .content_fingerprint
                .as_deref()
                .and_then(parse_blake3_256)
        })
        .flatten();

    if file.kind == CollateralKind::MaskRaster {
        let was_there = path_occupied(&file.source);
        if crossed {
            create_parent(&file.source)?;
            (ops.copy)(&file.target, &file.source, None).map_err(CatalogError::FileOp)?;
        } else if path_occupied(&file.target) {
            // Copied, as on the way there: another photo of the folder may
            // point at the same raster.
            create_parent(&file.source)?;
            copy_raster_no_replace(&file.target, &file.source)?;
        }
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            FileStage::Restored,
        )?;
        return Ok(!was_there && path_occupied(&file.source));
    }

    // Resume an interrupted temp-hop from an earlier undo attempt.
    if step.stage == FileStage::InTemp
        && let Some(temp) = &step.temp_path
    {
        if path_occupied(temp) {
            create_parent(&file.source)?;
            rename_noreplace_checked(temp, &file.source)?;
            sync_parents(temp, &file.source)?;
            drop_emptied_collateral_dir(file);
            record_file_stage(
                journal_dir,
                journal,
                meta,
                photo_index,
                file_index,
                FileStage::Restored,
            )?;
            return Ok(true);
        }
        if !path_occupied(&file.target) && path_occupied(&file.source) {
            return match verify_file_identity(
                &file.source,
                expected_id.as_ref(),
                catalog_fp.as_ref(),
            ) {
                IdentityCheck::Verified => {
                    record_file_stage(
                        journal_dir,
                        journal,
                        meta,
                        photo_index,
                        file_index,
                        FileStage::Restored,
                    )?;
                    Ok(false)
                }
                IdentityCheck::Unrecorded => Err(CatalogError::FileOp(format!(
                    "cannot verify already-present source without recorded identity: {}",
                    file.source.display()
                ))),
                IdentityCheck::Mismatch(reason) => Err(CatalogError::FileOp(format!(
                    "refusing unverified source {}: {reason}",
                    file.source.display()
                ))),
            };
        }
        return Err(CatalogError::FileOp(format!(
            "missing temp-hop file: {}",
            temp.display()
        )));
    }

    let target_present = path_occupied(&file.target);
    let source_present = path_occupied(&file.source);

    // Already restored on an earlier interrupted undo pass. The XMP and the
    // develop may have been edited since; the photo must still be the photo.
    let restored = step.stage == FileStage::Restored;
    if !target_present && source_present {
        if restored && file.kind != CollateralKind::Photo {
            return Ok(false);
        }
        return match verify_file_identity(&file.source, expected_id.as_ref(), catalog_fp.as_ref()) {
            IdentityCheck::Verified => {
                record_file_stage(
                    journal_dir,
                    journal,
                    meta,
                    photo_index,
                    file_index,
                    FileStage::Restored,
                )?;
                Ok(false)
            }
            IdentityCheck::Unrecorded if restored => Ok(false),
            IdentityCheck::Unrecorded => Err(CatalogError::FileOp(format!(
                "target missing and source identity cannot be verified: {}",
                file.source.display()
            ))),
            IdentityCheck::Mismatch(reason) => Err(CatalogError::FileOp(format!(
                "refusing unverified source {}: {reason}",
                file.source.display()
            ))),
        };
    }

    if !target_present {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("moved file is missing: {}", file.target.display()),
        )
        .into());
    }

    if std::fs::symlink_metadata(&file.target)?
        .file_type()
        .is_symlink()
    {
        return Err(CatalogError::FileOp(format!(
            "refusing symlink target during undo: {}",
            file.target.display()
        )));
    }

    // Another photo can have taken this one's place since: it stays there. A
    // crossing reads the whole file as it copies, and checks it then. The XMP and
    // the develop may well have changed, and go back as they are.
    if file.kind == CollateralKind::Photo
        && !crossed
        && let IdentityCheck::Mismatch(reason) =
            verify_file_identity(&file.target, expected_id.as_ref(), catalog_fp.as_ref())
    {
        return Err(CatalogError::FileOp(format!(
            "{} is not the photo that was moved: {reason}",
            file.target.display()
        )));
    }

    create_parent(&file.source)?;
    if crossed {
        let expected = catalog_fp
            .as_ref()
            .map(|fingerprint| fingerprint.as_slice());
        (ops.copy)(&file.target, &file.source, expected).map_err(CatalogError::FileOp)?;
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            FileStage::Restored,
        )?;
        return Ok(!source_present);
    }

    rename_same_volume(
        &file.target,
        &file.source,
        photo_index,
        file_index,
        journal,
        journal_dir,
        meta,
        FileStage::Restored,
    )?;
    drop_emptied_collateral_dir(file);
    Ok(true)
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

/// Finish an undo only after its catalog repoint is durable: on a crossing,
/// discard the verified copies left at the destination; on a same-volume undo,
/// the files are already back at their sources so the record advances directly
/// to terminal [`FileOpPhase::RolledBack`].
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
        if !record.crossed_volume {
            record.phase = FileOpPhase::RolledBack;
            record.ts = Utc::now();
            outcome.photos += 1;
            append_photo_changes(journal_dir, journal, &[index])?;
            continue;
        }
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

/// Stamps the photos whose files are back and whose catalog rows follow them; one
/// that kept an error was not pointed back.
pub fn mark_undo_catalog_done(journal: &mut FileOpJournal, journal_dir: &Path) -> Result<()> {
    for record in &mut journal.photos {
        if record.phase == FileOpPhase::UndoFilesDone && record.error.is_none() {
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

fn record_file_stage(
    journal_dir: &Path,
    journal: &FileOpJournal,
    meta: &mut JournalMeta,
    photo_index: usize,
    file_index: usize,
    stage: FileStage,
) -> Result<()> {
    let state = FileStepState {
        stage,
        temp_path: None,
    };
    meta.set_file_state(photo_index, file_index, state.clone());
    append_file_step(journal_dir, journal, meta, photo_index, file_index, &state)
}

fn parse_blake3_256(value: &str) -> Option<[u8; blake3::OUT_LEN]> {
    let raw = parse_fingerprint(value)?;
    raw.try_into().ok()
}

fn hash_regular_file(path: &Path) -> std::io::Result<FileIdentity> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let file = std::fs::File::open(path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
    }
    Ok(FileIdentity {
        entry: None,
        blake3: hasher.finalize().to_hex().to_string(),
        bytes,
    })
}

enum IdentityCheck {
    Verified,
    Unrecorded,
    Mismatch(String),
}

fn verify_file_identity(
    path: &Path,
    expected_id: Option<&FileIdentity>,
    catalog_fp: Option<&[u8; blake3::OUT_LEN]>,
) -> IdentityCheck {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => meta,
        Ok(_) => return IdentityCheck::Mismatch("path is not a regular file".into()),
        Err(error) => return IdentityCheck::Mismatch(error.to_string()),
    };
    if let Some(entry) = expected_id.and_then(|id| id.entry)
        && entry_of(path) == Some(entry)
    {
        return IdentityCheck::Verified;
    }
    let hashed = expected_id.filter(|id| !id.blake3.is_empty());
    if hashed.is_none() && catalog_fp.is_none() {
        return if expected_id.is_some() {
            IdentityCheck::Mismatch("another file is in its place".into())
        } else {
            IdentityCheck::Unrecorded
        };
    }
    if let Some(id) = hashed
        && meta.len() != id.bytes
    {
        return IdentityCheck::Mismatch(format!(
            "size differs (expected {} bytes, found {})",
            id.bytes,
            meta.len()
        ));
    }
    let actual = match hash_regular_file(path) {
        Ok(actual) => actual,
        Err(error) => return IdentityCheck::Mismatch(error.to_string()),
    };
    if let Some(fp) = catalog_fp {
        let expected_hex = hex::encode(fp);
        if actual.blake3 != expected_hex {
            return IdentityCheck::Mismatch(
                "content does not match recorded photo fingerprint".into(),
            );
        }
    }
    if let Some(id) = hashed
        && actual.blake3 != id.blake3
    {
        return IdentityCheck::Mismatch("content does not match recorded file identity".into());
    }
    IdentityCheck::Verified
}

/// Publish a content-addressed mask raster through a temp sibling + atomic
/// no-replace rename. An existing target means another writer already published
/// the same content address.
fn copy_raster_no_replace(source: &Path, target: &Path) -> Result<()> {
    if path_occupied(target) {
        return Ok(());
    }
    let (tmp, mut out) = loop {
        let candidate = target.with_file_name(format!(".redlnx-raster-{}.tmp", Uuid::now_v7()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    };
    let copy_result = (|| -> std::io::Result<()> {
        let mut src = std::fs::File::open(source)?;
        std::io::copy(&mut src, &mut out)?;
        out.flush()?;
        out.sync_all()?;
        Ok(())
    })();
    drop(out);
    if let Err(error) = copy_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(error.into());
    }
    match rename_no_replace(&tmp, target) {
        Ok(()) => {
            if let Some(parent) = target.parent() {
                sync_dir(parent)?;
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&tmp);
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::remove_file(&tmp);
            Err(error.into())
        }
    }
}

/// Rename on the same volume without replacing an existing destination.
/// When `from` and `to` resolve to the same directory entry under a different
/// spelling (case-only rename on NTFS/APFS), performs a journaled two-phase hop
/// through a unique sibling temp name.
#[allow(clippy::too_many_arguments)]
fn rename_same_volume(
    from: &Path,
    to: &Path,
    photo_index: usize,
    file_index: usize,
    journal: &FileOpJournal,
    journal_dir: &Path,
    meta: &mut JournalMeta,
    final_stage: FileStage,
) -> Result<()> {
    if from != to && same_directory_entry(from, to) {
        let temp = from.with_file_name(format!(".redlnx-hop-{}.tmp", Uuid::now_v7()));
        let in_temp = FileStepState {
            stage: FileStage::InTemp,
            temp_path: Some(temp.clone()),
        };
        meta.set_file_state(photo_index, file_index, in_temp.clone());
        append_file_step(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            &in_temp,
        )?;

        rename_noreplace_checked(from, &temp)?;
        sync_parents(from, &temp)?;

        if let Err(error) = rename_noreplace_checked(&temp, to) {
            if rename_noreplace_checked(&temp, from).is_ok() {
                let _ = sync_parents(&temp, from);
                let reset_stage = if final_stage == FileStage::AtTarget {
                    FileStage::AtSource
                } else {
                    FileStage::AtTarget
                };
                let _ = record_file_stage(
                    journal_dir,
                    journal,
                    meta,
                    photo_index,
                    file_index,
                    reset_stage,
                );
            }
            return Err(error);
        }
        sync_parents(&temp, to)?;
        record_file_stage(
            journal_dir,
            journal,
            meta,
            photo_index,
            file_index,
            final_stage,
        )?;
        return Ok(());
    }

    rename_noreplace_checked(from, to)?;
    sync_parents(from, to)?;
    record_file_stage(
        journal_dir,
        journal,
        meta,
        photo_index,
        file_index,
        final_stage,
    )?;
    Ok(())
}

fn rename_noreplace_checked(from: &Path, to: &Path) -> Result<()> {
    match rename_no_replace(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(CatalogError::FileOp(format!(
                "destination already exists (conflict, both files kept): {}",
                to.display()
            )))
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    // Past this length the call takes only a verbatim path, which the standard
    // rename makes. It replaces, so the target is looked at first.
    const LONGEST_PLAIN: usize = 248;
    let src: Vec<u16> = from.as_os_str().encode_wide().collect();
    let dst: Vec<u16> = to.as_os_str().encode_wide().collect();
    if src.len().max(dst.len()) >= LONGEST_PLAIN {
        if path_occupied(to) {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    if src.contains(&0) || dst.contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains NUL",
        ));
    }
    let mut src = src;
    let mut dst = dst;
    src.push(0);
    dst.push(0);
    // SAFETY: both buffers are NUL-terminated UTF-16 paths valid for this call.
    // Flags = 0 omits MOVEFILE_REPLACE_EXISTING so an existing target fails atomically.
    if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), 0) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn c_path(path: &Path) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))
}

/// The volume has no such operation. ENOTSUP, the answer of exFAT and SMB
/// volumes, has an `ErrorKind` on some systems only.
#[cfg(unix)]
fn not_supported(error: &std::io::Error) -> bool {
    const ENOTSUP: i32 = if cfg!(target_os = "macos") { 45 } else { 95 };
    matches!(
        error.kind(),
        std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput
    ) || error.raw_os_error() == Some(ENOTSUP)
}

#[cfg(unix)]
fn link_and_unlink(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    if let Err(error) = std::fs::remove_file(from) {
        let _ = std::fs::remove_file(to);
        return Err(error);
    }
    Ok(())
}

#[cfg(unix)]
fn fallback_after_noreplace_unsupported(from: &Path, to: &Path) -> std::io::Result<()> {
    match link_and_unlink(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(error),
        Err(error)
            if not_supported(&error) || error.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            // Only reached on filesystems that support neither atomic no-replace
            // rename nor hard links (such as FAT/exFAT on legacy kernels).
            if path_occupied(to) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("destination already exists: {}", to.display()),
                ));
            }
            std::fs::rename(from, to)
        }
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "linux")]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::{c_char, c_int, c_uint};
    const AT_FDCWD: c_int = -100;
    const RENAME_NOREPLACE: c_uint = 1;
    unsafe extern "C" {
        fn renameat2(
            olddirfd: c_int,
            oldpath: *const c_char,
            newdirfd: c_int,
            newpath: *const c_char,
            flags: c_uint,
        ) -> c_int;
    }
    let src = c_path(from)?;
    let dst = c_path(to)?;
    // SAFETY: `src` and `dst` are valid NUL-terminated paths for this call.
    if unsafe {
        renameat2(
            AT_FDCWD,
            src.as_ptr(),
            AT_FDCWD,
            dst.as_ptr(),
            RENAME_NOREPLACE,
        )
    } == 0
    {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if not_supported(&error) {
        fallback_after_noreplace_unsupported(from, to)
    } else {
        Err(error)
    }
}

#[cfg(target_os = "macos")]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::{c_char, c_int, c_uint};
    const RENAME_EXCL: c_uint = 0x0000_0004;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let src = c_path(from)?;
    let dst = c_path(to)?;
    // SAFETY: `src` and `dst` are valid NUL-terminated paths for this call.
    if unsafe { renamex_np(src.as_ptr(), dst.as_ptr(), RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if not_supported(&error) {
        fallback_after_noreplace_unsupported(from, to)
    } else {
        Err(error)
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        fallback_after_noreplace_unsupported(from, to)
    }
    #[cfg(not(unix))]
    {
        if path_occupied(to) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("destination already exists: {}", to.display()),
            ));
        }
        std::fs::rename(from, to)
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    let file = std::fs::File::open(dir)?;
    match file.sync_all() {
        Ok(()) => Ok(()),
        Err(error)
            if not_supported(&error) || error.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

fn sync_parents(a: &Path, b: &Path) -> Result<()> {
    let pa = a.parent().filter(|parent| !parent.as_os_str().is_empty());
    let pb = b.parent().filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = pa {
        sync_dir(parent)?;
    }
    if let Some(parent) = pb
        && Some(parent) != pa
    {
        sync_dir(parent)?;
    }
    Ok(())
}
