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

//! Missing photos the catalog already holds as another photo
//! (`redlnx_catalog::twins`): listed for the review, folded into their live
//! twin on request with the merge the duplicates review uses
//! (`Store::absorb_duplicate_assets`). Removing them instead is the ordinary
//! remove-from-catalog, journaled there.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use redlnx_catalog::availability::VolumeProbe;
use redlnx_catalog::import::flags;
use redlnx_catalog::{Store, Twin, resolve_twins};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::library::library_pool;
use super::library_file_ops::{forget_missing, parse_asset_ids};

/// The live twin of each photo among `ids` that has exactly one.
pub(super) async fn twins_of(
    store: &Store,
    ids: &[Uuid],
    tolerant: bool,
) -> Result<Vec<Twin>, String> {
    let candidates = store
        .twin_candidates(ids, tolerant)
        .await
        .map_err(|error| error.to_string())?;
    let pairs = tauri::async_runtime::spawn_blocking(move || {
        resolve_twins(candidates, &mut VolumeProbe::default())
    })
    .await
    .map_err(|error| format!("twin check failed: {error}"))?;
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let carries = store
        .twin_carries(
            &pairs
                .iter()
                .map(|(asset_id, twin_id, _)| (*asset_id, *twin_id))
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(|error| error.to_string())?;
    Ok(pairs
        .into_iter()
        .map(|(asset_id, twin_asset_id, twin_path)| Twin {
            asset_id,
            twin_asset_id,
            twin_path,
            carries: carries.get(&asset_id).copied().unwrap_or_default(),
        })
        .collect())
}

/// Which of the missing `asset_ids` are already in the catalog as another
/// photo. Exact capture instants only: cheap enough to run when the review
/// opens; the search weighs time-zone shifts too.
#[tauri::command]
pub async fn library_missing_twins(asset_ids: Vec<String>) -> Result<Vec<Twin>, String> {
    let ids = parse_asset_ids(&asset_ids)?;
    let store = Store::new(library_pool().await?);
    twins_of(&store, &ids, false).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinPick {
    pub asset_id: String,
    pub twin_asset_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinMergeReport {
    pub merged: usize,
    /// Pairs not merged: no longer a missing photo with that live twin, or
    /// holding edits, virtual copies or a corrected capture time.
    pub skipped: usize,
    /// Keeper sidecars that could not take the grading they gained.
    pub sidecar_failures: Vec<String>,
}

/// Fold each picked missing photo into its live twin. Every pair is derived
/// again; one that no longer matches, or holds what a merge does not carry, is
/// skipped and counted: virtual copies, a corrected capture time, edits (the
/// missing photo's develop lives in files that are gone). No photo file is
/// moved or deleted; the keeper's XMP, the canonical home of rating, label and
/// pick, receives the axes it lacked.
#[tauri::command]
pub async fn library_missing_twins_merge(picks: Vec<TwinPick>) -> Result<TwinMergeReport, String> {
    if super::library_dedup::batch_running() {
        return Err("a duplicates merge is running".to_string());
    }
    let missing = parse_asset_ids(
        &picks
            .iter()
            .map(|pick| pick.asset_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let twins = parse_asset_ids(
        &picks
            .iter()
            .map(|pick| pick.twin_asset_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let wanted: HashMap<Uuid, Uuid> = missing.into_iter().zip(twins).collect();
    let ids: Vec<Uuid> = wanted.keys().copied().collect();
    let store = Store::new(library_pool().await?);
    let mut by_keeper: BTreeMap<Uuid, (String, Vec<Uuid>)> = BTreeMap::new();
    for twin in twins_of(&store, &ids, true).await? {
        if wanted.get(&twin.asset_id) == Some(&twin.twin_asset_id)
            && !twin.carries.manual
            && !twin.carries.develop
        {
            by_keeper
                .entry(twin.twin_asset_id)
                .or_insert_with(|| (twin.twin_path.clone(), Vec::new()))
                .1
                .push(twin.asset_id);
        }
    }
    let keepers: Vec<Uuid> = by_keeper.keys().copied().collect();
    let before = store
        .ratings_flags_of(&keepers)
        .await
        .map_err(|error| error.to_string())?;
    let mut merged = 0;
    for (keeper, (_, donors)) in &by_keeper {
        merged += store
            .absorb_duplicate_assets(*keeper, donors)
            .await
            .map_err(|error| error.to_string())?
            .absorbed_assets;
        forget_missing(donors);
    }
    let after = store
        .ratings_flags_of(&keepers)
        .await
        .map_err(|error| error.to_string())?;
    let graded: Vec<(PathBuf, i32)> = by_keeper
        .iter()
        .filter_map(|(keeper, (path, _))| {
            let now = after.get(keeper).copied().unwrap_or(0);
            (before.get(keeper).copied().unwrap_or(0) == 0 && now != 0)
                .then(|| (PathBuf::from(path), now))
        })
        .collect();
    let sidecar_failures = tauri::async_runtime::spawn_blocking(move || write_gradings(&graded))
        .await
        .map_err(|error| format!("sidecar write failed: {error}"))?;
    store
        .reemit_collections_for_assets(&super::library_collections::collections_dir(), &keepers)
        .await
        .map_err(|error| error.to_string())?;
    Ok(TwinMergeReport {
        merged,
        skipped: wanted.len() - merged,
        sidecar_failures,
    })
}

/// Write each keeper's gained grading into its XMP, only on the axes the
/// sidecar does not state already: the file wins over the index.
fn write_gradings(graded: &[(PathBuf, i32)]) -> Vec<String> {
    const LABELS: [&str; 6] = ["", "Red", "Yellow", "Green", "Blue", "Purple"];
    let mut failures = Vec::new();
    for (photo, value) in graded {
        let sidecar = redlnx_xmp::writable_sidecar_path(photo);
        let read = redlnx_xmp::existing_sidecar_path(photo);
        let stated = match std::fs::read_to_string(read.as_ref().unwrap_or(&sidecar)) {
            Ok(content) => match redlnx_xmp::xmp_parser::parse_import_grading(&content) {
                Ok(grading) => Some(grading),
                Err(error) => {
                    failures.push(unwritten(&sidecar, &std::io::Error::other(error)));
                    continue;
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                failures.push(unwritten(&sidecar, &error));
                continue;
            }
        };
        let decoded = flags::decode(*value);
        let rating = (decoded.rating > 0
            && !stated
                .as_ref()
                .is_some_and(|grading| grading.rating_present))
        .then_some(decoded.rating as i8);
        let label = LABELS
            .get(usize::try_from(decoded.color_label).unwrap_or(0))
            .filter(|label| !label.is_empty())
            .filter(|_| !stated.as_ref().is_some_and(|grading| grading.label_present))
            .map(|label| Some(*label));
        let pick = (decoded.pick || decoded.reject)
            .then_some(if decoded.pick { 1 } else { -1 })
            .filter(|_| !stated.as_ref().is_some_and(|grading| grading.pick_present));
        if rating.is_none() && label.is_none() && pick.is_none() {
            continue;
        }
        let written = redlnx_xmp::claim_sidecar(photo)
            .map_err(redlnx_common::PhotoStyleError::from)
            .and_then(|_| {
                redlnx_xmp::XmpWriter::new().write_grading(&sidecar, rating, label, pick)
            });
        match written {
            Ok(()) => redlnx_app::command_support::security_block::resolve(
                redlnx_app::command_support::security_block::Feature::Metadata,
                &sidecar,
            ),
            Err(error) => failures.push(unwritten(&sidecar, &error)),
        }
    }
    failures
}

/// The report line of a sidecar the merge could not write, listed for the
/// system status as well.
fn unwritten(sidecar: &std::path::Path, error: &(dyn std::error::Error + 'static)) -> String {
    use redlnx_app::command_support::security_block::{Feature, record_write};
    record_write(Feature::Metadata, sidecar, sidecar, error);
    format!("{}: {error}", sidecar.display())
}
