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

//! What a move across volumes adds to a move: copied bytes, and a source that
//! outlives the copy.
//!
//! `fs::rename` cannot cross a volume, so files are copied and verified, and the
//! sources are erased in a second step only once the catalog points at the
//! copies ([`FileOpPhase::CatalogDone`]). The source disposal policy is fixed in
//! the journal before the first copy.
//!
//! Copying and trashing are injected: this crate stays hasher-free
//! ([`crate::fingerprint`]) and has no desktop trash.

use std::path::Path;

use chrono::Utc;
use serde::Serialize;

use crate::collaterals::CollateralKind;
use crate::error::{CatalogError, Result};
use crate::fileops_journal::{
    FileOpJournal, FileOpPhase, MovedFile, SourceDisposal, TransferMode, append_photo_changes,
};

/// Copy source to target and prove the bytes arrived, holding them against the
/// identity recorded for them when there is one
/// (`redlnx_core::content_identity::copy_verified`). Called again on an
/// existing target before its source is removed, to prove the two still match
/// to the standard the journal's [`TransferMode`] records.
pub type VerifiedCopy<'a> =
    dyn Fn(&Path, &Path, Option<&[u8]>) -> std::result::Result<(), String> + 'a;

/// Send a path to the system trash.
pub type SendToTrash<'a> = dyn Fn(&Path) -> std::result::Result<(), String> + 'a;

/// The two operations a crossing needs and the catalog does not own.
pub struct CarryOps<'a> {
    pub source_disposal: SourceDisposal,
    pub transfer_mode: TransferMode,
    /// Completed bytes and files: copied while carrying, removed or checked
    /// while discarding.
    pub progress: &'a dyn Fn(u64, usize),
    pub copy: &'a VerifiedCopy<'a>,
    pub trash: &'a SendToTrash<'a>,
}

/// Bytes a crossing still has to write: a rename consumes none, and a file
/// already sitting at its target is not written twice.
pub fn crossing_bytes(journal: &FileOpJournal) -> u64 {
    journal
        .photos
        .iter()
        .filter(|record| record.crossed_volume && !terminal(record.phase))
        .flat_map(|record| record.files.iter())
        .filter(|file| !file.target.exists())
        .map(|file| crate::fileops_plan::file_bytes(&file.source))
        .sum()
}

/// Refuse a crossing the destination cannot hold, before a byte is written. An
/// unknown free space never refuses; a known one refuses with both numbers.
pub fn room_for(needed_bytes: u64, available_bytes: Option<u64>) -> Result<()> {
    match available_bytes {
        Some(available) if needed_bytes > available => Err(CatalogError::Invalid(format!(
            "destination holds {available} bytes and the copy needs {needed_bytes}"
        ))),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscardOutcome {
    /// Photos whose sources were removed — the crossings that are complete.
    pub photos: usize,
    pub files: usize,
    /// Where the discard gave up and why. Everything after it keeps its source.
    pub stopped: Option<String>,
}

/// Remove the sources of every completed crossing using its recorded policy.
///
/// Only a record at [`FileOpPhase::CatalogDone`] is eligible: the catalog
/// addresses the copies. Mask rasters keep their source: they are shared by
/// content with photos that stayed.
///
/// The first path the platform refuses stops the discard (a volume without a
/// recycle bin refuses every path).
pub fn discard_carried_sources(
    journal: &mut FileOpJournal,
    journal_dir: &Path,
    ops: &CarryOps<'_>,
) -> Result<DiscardOutcome> {
    let mut outcome = DiscardOutcome::default();
    let policy = journal.source_disposal;
    for index in 0..journal.photos.len() {
        let record = &journal.photos[index];
        if !record.crossed_volume || record.phase != FileOpPhase::CatalogDone {
            continue;
        }
        let mut failure = None;
        let mut discarded = 0usize;
        for file in record.files.iter().filter(|file| discardable(file)) {
            let bytes = std::fs::metadata(&file.source).map_or(0, |metadata| metadata.len());
            match discard_verified_file(file, policy, ops) {
                Ok(removed) => {
                    discarded += usize::from(removed);
                    (ops.progress)(bytes, 1);
                }
                Err(reason) => {
                    failure = Some(format!("{}: {reason}", file.source.display()));
                    break;
                }
            }
        }
        outcome.files += discarded;
        let record = &mut journal.photos[index];
        match &failure {
            None => {
                outcome.photos += 1;
                record.phase = FileOpPhase::Committed;
                record.error = None;
            }
            Some(reason) => {
                record.error = Some(reason.clone());
            }
        }
        record.ts = Utc::now();
        append_photo_changes(journal_dir, journal, &[index])?;
        if failure.is_some() {
            outcome.stopped = failure;
            break;
        }
    }
    Ok(outcome)
}

fn discardable(file: &MovedFile) -> bool {
    file.kind != CollateralKind::MaskRaster
}

/// Phases with nothing left to carry.
fn terminal(phase: FileOpPhase) -> bool {
    matches!(
        phase,
        FileOpPhase::Committed | FileOpPhase::RolledBack | FileOpPhase::Failed
    )
}

/// Refuse changed or missing destinations before deleting a remaining source.
pub(crate) fn discard_verified_file(
    file: &MovedFile,
    policy: SourceDisposal,
    ops: &CarryOps<'_>,
) -> std::result::Result<bool, String> {
    if !file
        .source
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        return Ok(false);
    }
    destination_matches(&file.source, &file.target)?;
    (ops.copy)(&file.source, &file.target, None)?;
    match policy {
        SourceDisposal::Trash => (ops.trash)(&file.source)?,
        SourceDisposal::Delete => {
            std::fs::remove_file(&file.source).map_err(|error| error.to_string())?
        }
    }
    Ok(true)
}

/// The check no transfer mode skips: a source goes only while a regular file of
/// the same size stands at its destination.
pub(crate) fn destination_matches(source: &Path, target: &Path) -> std::result::Result<(), String> {
    let target_len = match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        _ => {
            return Err(format!(
                "verified destination is missing: {}",
                target.display()
            ));
        }
    };
    let source_len = std::fs::metadata(source)
        .map_err(|error| error.to_string())?
        .len();
    if source_len != target_len {
        return Err(format!("destination differs in size: {}", target.display()));
    }
    Ok(())
}
