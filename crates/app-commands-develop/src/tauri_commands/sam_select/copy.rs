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

use crate::state::AppState;
use tauri::{AppHandle, Manager};

/// Bind each source selection's raster to its duplicate's id, so a duplicated
/// selection draws the same pixels and is saved as its own record. A source
/// without a bound raster is skipped: its duplicate is drawn like any other.
pub(super) fn copy_mask_selections(
    app: AppHandle,
    photo_path: String,
    pairs: Vec<(String, String)>,
) -> Result<(), String> {
    use redlnx_render::operators::masks_semantic::MaskRasterSource;
    let state = app.state::<AppState>();
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no manual-edit session open".to_string())?;
    if session.photo_path != std::path::Path::new(&photo_path) {
        return Err("mask copy belongs to a replaced photo".to_string());
    }
    let store = &session.raster_store;
    let snapshot = store.snapshot();
    for (from, to) in pairs {
        let Some((raster, _)) = store.bound_mask_entry(&from) else {
            continue;
        };
        match store.mask_geometry_key(&from) {
            Some(geometry) => store.bind_mask_with_geometry(&to, raster, &geometry),
            None => store.bind_mask(&to, raster),
        }
        if snapshot.requires_exact_id(&from) {
            store.require_exact_mask(&to);
        }
    }
    Ok(())
}
