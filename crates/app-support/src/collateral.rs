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

//! The one place the collateral-placement setting is interpreted.
//!
//! The only translator from the persisted `RuntimeSettings.collateral_placement`
//! string to a `CollateralPlacement`, so the promise "in app-only RedLnx writes
//! nothing into the photo folder" is decided once. `app-only` maps onto the
//! catalog folder; anything else, a missing key included, onto the default
//! beside the photos. The catalog is written in both modes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use redlnx_catalog::CollateralPlacement;
use redlnx_catalog::collateral_path::{photo_denoise_plane_path, photo_retouch_fill_path};
use redlnx_render::denoise_plane::DenoisePlaneStore;
use redlnx_render::retouch_fills::RetouchFills;

use crate::types::RuntimeSettings;

pub const APP_ONLY: &str = "app-only";

pub fn placement(settings: &RuntimeSettings) -> CollateralPlacement {
    if settings
        .collateral_placement
        .trim()
        .eq_ignore_ascii_case(APP_ONLY)
    {
        return CollateralPlacement::app_storage(crate::catalog_dir::dir());
    }
    CollateralPlacement::BesidePhotos
}

/// The placement as the saved settings have it, for catalog writes made
/// without the app state at hand (collections and workspaces carried into the
/// photo folders).
pub fn saved_placement() -> CollateralPlacement {
    placement(&crate::app_paths::load_runtime_settings(
        &crate::app_paths::default_runtime_settings_path(),
    ))
}

/// Where a render should store this photo's AI-denoised plane. `None` for a
/// path with no resolvable name, which is also the "recompute it" answer.
pub fn denoise_plane_store(
    placement: &CollateralPlacement,
    photo_path: &Path,
) -> Option<DenoisePlaneStore> {
    photo_denoise_plane_path(photo_path, placement)
        .ok()
        .map(DenoisePlaneStore::at)
}

/// Where a render keeps this photo's Remove fills. `None` for a path with no
/// resolvable name: every fill is searched again.
pub fn retouch_fills(placement: &CollateralPlacement, photo_path: &Path) -> Option<RetouchFills> {
    photo_retouch_fill_path(photo_path, placement)
        .ok()
        .map(RetouchFills::at)
}

/// Age past which a temporary file of the atomic writer is a leftover: no
/// write lasts this long, so a writer still running (here, or on another
/// machine sharing the folder) is never touched.
const STALE_TEMP_AGE: Duration = Duration::from_secs(60 * 60);

/// Removes the temporary files the atomic writer (`.redlnx-<uuid>.tmp`) left
/// in `dir` when the process stopped between their creation and their rename.
/// Once per folder and process; only that exact name, only stale ones.
pub fn sweep_stale_temps(dir: &Path) {
    static SWEPT: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    if !SWEPT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(dir.to_path_buf())
    {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::debug!(dir = %dir.display(), %error, "temporary files not swept");
            return;
        }
    };
    for entry in entries.flatten() {
        let is_temp = entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix(".redlnx-")
                .and_then(|rest| rest.strip_suffix(".tmp"))
                .is_some_and(|id| uuid::Uuid::try_parse(id).is_ok())
        });
        let stale = || {
            entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age >= STALE_TEMP_AGE)
        };
        if !is_temp || !stale() {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => {
                tracing::info!(path = %entry.path().display(), "stale temporary file removed")
            }
            Err(error) => {
                tracing::warn!(path = %entry.path().display(), %error, "stale temporary file not removed")
            }
        }
    }
}
