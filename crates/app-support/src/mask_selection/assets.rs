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

// SPDX-License-Identifier: AGPL-3.0-only

use redlnx_catalog::collateral_path::{CollateralPlacement, mask_asset_dir, photo_sidecar_path};
use redlnx_catalog::mask_selection_file::{
    MaskSelectionRecord, clone_mask_selection_owner, collect_unreferenced_assets,
    read_mask_selections, referenced_rasters,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The asset file names the edit of `owner` binds now (its current records):
/// what an export reads beside the develop.
pub fn bound_asset_names(
    photo_path: &Path,
    placement: &CollateralPlacement,
    owner: Option<Uuid>,
) -> Vec<String> {
    let Ok(sidecar) = photo_sidecar_path(photo_path, placement) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read_mask_selections(&sidecar)
        .unwrap_or_default()
        .iter()
        .filter(|record| record.variant_id == owner && !record.superseded)
        .map(MaskSelectionRecord::asset_file_name)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// An export fingerprint that also moves when a mask is drawn again with the
/// develop unchanged: `base` itself for a photo whose edit binds no asset.
pub fn fingerprint_with_masks(
    base: String,
    photo_path: &Path,
    placement: Option<&CollateralPlacement>,
) -> String {
    let names = placement
        .map(|placement| bound_asset_names(photo_path, placement, None))
        .unwrap_or_default();
    if names.is_empty() {
        return base;
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(base.as_bytes());
    for name in &names {
        hasher.update(b"\0");
        hasher.update(name.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

/// Mask assets one collateral folder holds before the versions no history
/// step cites stop being kept for comparison.
pub const MASK_VERSIONS_BUDGET_BYTES: u64 = 1 << 30;
/// How often a folder is swept for assets nothing references: the first save
/// in it after the app starts, then at this interval.
const MASK_SWEEP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6 * 3600);
/// A sweep spares the files younger than this: a save writes its asset
/// before the record that names it.
const MASK_SWEEP_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(600);

/// Per collateral folder: when it was last swept and the asset bytes it held.
static SWEEPS: std::sync::Mutex<Option<HashMap<PathBuf, (std::time::Instant, u64)>>> =
    std::sync::Mutex::new(None);

pub(super) fn measured_asset_bytes(folder: &Path) -> Option<u64> {
    SWEEPS
        .lock()
        .ok()?
        .as_ref()?
        .get(folder)
        .map(|(_, bytes)| *bytes)
}

/// The periodic cleanup of the collateral folder of `photo_path`: deletes the
/// assets no record and no history step of any sidecar there references, and
/// measures what stays for the space threshold. Returns `None` when it is not
/// due. A sidecar that cannot be read collects nothing.
pub fn sweep_assets_if_due(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<Option<usize>, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    let Some(folder) = sidecar.parent().map(Path::to_path_buf) else {
        return Ok(None);
    };
    {
        let mut sweeps = SWEEPS.lock().map_err(|_| "mask sweep lock poisoned")?;
        let sweeps = sweeps.get_or_insert_with(HashMap::new);
        if sweeps
            .get(&folder)
            .is_some_and(|(at, _)| at.elapsed() < MASK_SWEEP_INTERVAL)
        {
            return Ok(None);
        }
        let bytes = sweeps.get(&folder).map_or(0, |(_, bytes)| *bytes);
        sweeps.insert(folder.clone(), (std::time::Instant::now(), bytes));
    }
    let asset_dir = mask_asset_dir(photo_path, placement).map_err(|error| error.to_string())?;
    let removed = match referenced_rasters(&folder, &HashSet::new()) {
        Ok(referenced) => {
            redlnx_catalog::mask_selection_file::collect_unreferenced_assets_older_than(
                &asset_dir,
                &referenced,
                MASK_SWEEP_MIN_AGE,
            )
            .map_err(|error| error.to_string())?
        }
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::mask_selection",
                folder = %folder.display(),
                %error,
                "a sidecar in the folder could not be read — nothing swept, so no sibling loses a mask"
            );
            0
        }
    };
    let bytes = std::fs::read_dir(&asset_dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok()?.metadata().ok())
                .filter(|metadata| metadata.is_file())
                .map(|metadata| metadata.len())
                .sum()
        })
        .unwrap_or(0);
    if let Ok(mut sweeps) = SWEEPS.lock()
        && let Some(sweeps) = sweeps.as_mut()
    {
        sweeps.insert(folder.clone(), (std::time::Instant::now(), bytes));
    }
    tracing::info!(
        target: "redlnx_app::mask_selection",
        folder = %folder.display(),
        removed,
        bytes,
        over_budget = bytes >= MASK_VERSIONS_BUDGET_BYTES,
        "mask assets swept"
    );
    Ok(Some(removed))
}

pub fn clone_owner(
    photo_path: &Path,
    placement: &CollateralPlacement,
    source_owner: Option<Uuid>,
    target_owner: Uuid,
) -> Result<usize, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    clone_mask_selection_owner(&sidecar, source_owner, target_owner)
        .map_err(|error| error.to_string())
}

/// Delete the assets this photo stopped referencing, unless a sibling sidecar
/// in the same collateral folder still points at them (assets are addressed by
/// content, so two photos of a shoot can share one).
///
/// Runs only when the record set shrank (a person re-clicked, a mask deleted),
/// so an ordinary save never walks the folder. Failures are logged and
/// swallowed: a leftover asset is a wasted file, never a lost edit.
pub(super) fn collect_dropped_assets(
    sidecar: &Path,
    asset_dir: &Path,
    previous: &[MaskSelectionRecord],
    current: &[MaskSelectionRecord],
) {
    let live: HashSet<String> = current
        .iter()
        .map(MaskSelectionRecord::asset_file_name)
        .collect();
    if previous
        .iter()
        .all(|record| live.contains(&record.asset_file_name()))
    {
        return;
    }
    let Some(folder) = sidecar.parent() else {
        return;
    };
    // This sidecar too, as just written: its history cites what it binds no more.
    let Ok(mut referenced) = referenced_rasters(folder, &HashSet::new()) else {
        tracing::warn!(
            target: "redlnx_app::mask_selection",
            folder = %folder.display(),
            "a sidecar in the folder could not be read — nothing collected, so no sibling loses a mask"
        );
        return;
    };
    referenced.extend(current.iter().map(MaskSelectionRecord::asset_file_name));
    match collect_unreferenced_assets(asset_dir, &referenced) {
        Ok(0) => {}
        Ok(removed) => tracing::info!(
            target: "redlnx_app::mask_selection",
            removed,
            "collected mask assets nothing references any more"
        ),
        Err(error) => tracing::warn!(
            target: "redlnx_app::mask_selection",
            %error,
            "could not collect unreferenced mask assets"
        ),
    }
}
