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

//! Exact-duplicate merge (catalog dedup layer 1): fold the develop/metadata
//! state of duplicate copies onto the chosen keeper before the copies are
//! removed, so no work is lost. The sidecar leg follows the D3 write order of
//! `batch_commit` and reuses its [`BatchJournal`] port — journal snapshot
//! (pending) first, merged sidecar second, row finalized third. The PG-side
//! membership merge is the catalog's job (`redlnx-catalog::dedup`); trashing
//! the duplicate files is the caller's, strictly after both merges.
//!
//! The merge rule is default-aware and keeper-first: a field where the keeper
//! already diverges from `DevelopSettings::default()` is never
//! overwritten; a field still at default is filled from the first donor (in
//! the given order) that diverges. The comparison runs on the serialized JSON
//! so every sidecar field — including additive `Option` fields — follows one
//! rule instead of a hand-written per-field list. `record` is excluded: a
//! donor's record of machine writes describes the donor's file, never the
//! keeper.

use std::path::{Path, PathBuf};

use redlnx_common::{AppliedByProvenance, DevelopSettings};

use crate::batch_commit::{BatchJournal, CommitStamp, JournalEntry, JournalStatus};
use redlnx_xmp::{
    claim_sidecar, existing_sidecar_path, reads_shared_sidecar, writable_sidecar_path,
};

/// Journal `pack_id` of every dedup-merge sidecar write.
pub const DEDUP_PACK_ID: &str = "dedup-exact-l1";

/// Fields never merged from a donor (per-file provenance, not develop state).
const EXCLUDED_FIELDS: &[&str] = &["record"];

/// What the sidecar leg did for one group.
#[derive(Debug, Clone, PartialEq)]
pub struct SidecarMergeOutcome {
    /// The keeper's sidecar path (existing or the canonical `.xmp` sibling).
    pub keeper_xmp: PathBuf,
    /// Donor sidecars that existed and fed the merge — the caller trashes
    /// them together with their raw files. One another photo reads too is not
    /// here.
    pub donor_sidecars: Vec<PathBuf>,
    /// Whether the keeper sidecar was (re)written. `false` = the donors had
    /// nothing the keeper lacked, no journal row, no write.
    pub wrote: bool,
}

/// Default-aware, keeper-first union of adjustments. Returns a NEW value —
/// inputs are never mutated.
pub fn merge_adjustments(keeper: &DevelopSettings, donors: &[DevelopSettings]) -> DevelopSettings {
    let default =
        serde_json::to_value(DevelopSettings::default()).expect("default adjustments serialize");
    let mut merged = serde_json::to_value(keeper).expect("keeper adjustments serialize");
    for donor in donors {
        let donor = serde_json::to_value(donor).expect("donor adjustments serialize");
        let Some(fields) = donor.as_object() else {
            continue;
        };
        for (key, value) in fields {
            if EXCLUDED_FIELDS.contains(&key.as_str()) {
                continue;
            }
            let default_value = default.get(key).unwrap_or(&serde_json::Value::Null);
            if value == default_value {
                continue;
            }
            let current = merged.get(key).unwrap_or(&serde_json::Value::Null);
            if current == default_value || current.is_null() {
                merged[key.as_str()] = value.clone();
            }
        }
    }
    serde_json::from_value(merged).expect("merged adjustments deserialize")
}

/// D3-ordered sidecar merge for one duplicate group: parse the keeper and
/// every existing donor sidecar, compute the keeper-first union, and — only
/// when the union differs from the keeper's current state — journal the prior
/// (pending), write the merged sidecar, finalize the row. A crash in any
/// window leaves the duplicates on disk, so re-running the dedup converges.
pub fn merge_group_sidecars(
    keeper_raw: &Path,
    donor_raws: &[PathBuf],
    journal: &mut dyn BatchJournal,
    stamp: &CommitStamp,
) -> Result<SidecarMergeOutcome, String> {
    let keeper_xmp = writable_sidecar_path(keeper_raw);
    // Shared with a namesake until the write.
    let keeper_read = existing_sidecar_path(keeper_raw);
    let read_sidecars: Vec<PathBuf> = donor_raws
        .iter()
        .filter_map(|raw| existing_sidecar_path(raw))
        .collect();
    let donor_sidecars: Vec<PathBuf> = donor_raws
        .iter()
        .filter(|raw| !reads_shared_sidecar(raw))
        .filter_map(|raw| existing_sidecar_path(raw))
        .collect();

    let keeper_state = if let Some(keeper_read) = &keeper_read {
        redlnx_xmp::parse_xmp(keeper_read)
            .map_err(|error| format!("parse keeper sidecar: {error}"))?
    } else {
        DevelopSettings::default()
    };
    let donor_states: Vec<DevelopSettings> = read_sidecars
        .iter()
        .map(|path| {
            redlnx_xmp::parse_xmp(path)
                .map_err(|error| format!("parse donor sidecar {}: {error}", path.display()))
        })
        .collect::<Result<_, _>>()?;

    let merged = merge_adjustments(&keeper_state, &donor_states);
    if donor_states.is_empty() || merged == keeper_state {
        return Ok(SidecarMergeOutcome {
            keeper_xmp,
            donor_sidecars,
            wrote: false,
        });
    }

    let prior_xmp = if let Some(keeper_read) = &keeper_read {
        Some(
            std::fs::read(keeper_read)
                .map_err(|error| format!("snapshot keeper sidecar: {error}"))?,
        )
    } else {
        None
    };
    let entry = JournalEntry {
        asset_id: keeper_raw.to_string_lossy().into_owned(),
        xmp_path: keeper_xmp.clone(),
        prior_state: serde_json::to_value(&keeper_state).ok(),
        prior_xmp,
        applied_state: serde_json::to_value(&merged)
            .map_err(|error| format!("serialize merged state: {error}"))?,
        provenance: AppliedByProvenance {
            pack_id: DEDUP_PACK_ID.to_string(),
            pack_hash: "n/a".to_string(),
            model_id: "n/a".to_string(),
            seam_version: "n/a".to_string(),
            batch_id: stamp.batch_id.clone(),
            ts: stamp.ts.clone(),
            confidence: 1.0,
        },
        status: JournalStatus::Pending,
        rolled_back_at: None,
    };
    journal
        .record_pending(&entry)
        .map_err(|error| error.to_string())?;
    claim_sidecar(keeper_raw).map_err(|error| format!("claim keeper sidecar: {error}"))?;
    redlnx_xmp::XmpWriter::new()
        .write(&keeper_xmp, &merged)
        .map_err(|error| format!("write merged sidecar: {error}"))?;
    journal
        .mark_committed(&stamp.batch_id, &entry.asset_id)
        .map_err(|error| error.to_string())?;

    Ok(SidecarMergeOutcome {
        keeper_xmp,
        donor_sidecars,
        wrote: true,
    })
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build adjustments field-by-field
#[path = "dedup_merge_tests.rs"]
mod tests;
