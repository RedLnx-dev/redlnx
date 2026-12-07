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

use super::tree::{click_selection_ids, regenerable_selection_ids};
use redlnx_common::DevelopSettings;
use redlnx_engine::raster_store::RasterStore;

/// When the saved selections cannot be read at all, every exact selection of
/// the edit stays required and applies nothing.
pub fn mark_exact_masks_unavailable(
    store: &RasterStore,
    adjustments: &DevelopSettings,
    reason: &str,
) {
    for id in click_selection_ids(adjustments) {
        if store.bound_mask_entry(&id).is_none() {
            store.mark_mask_unavailable(&id, reason);
        }
    }
}

/// Export never renders an edit with a selection it cannot resolve exactly. A
/// selection drawn from its own prompt that could not be drawn applies nothing,
/// as it does in Develop.
pub fn require_resolved_exact_masks(
    store: &RasterStore,
    adjustments: &DevelopSettings,
) -> Result<(), String> {
    let regenerable = regenerable_selection_ids(adjustments);
    let mut missing: Vec<String> = store
        .missing_required_masks()
        .into_iter()
        .filter(|id| !regenerable.contains(id))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    missing.sort();
    Err(format!(
        "mask asset unavailable: {}",
        missing
            .iter()
            .map(|id| match store.unavailable_mask_reason(id) {
                Some(reason) => format!("{id}: {reason}"),
                None => id.clone(),
            })
            .collect::<Vec<_>>()
            .join("; ")
    ))
}

/// Validate exact selections without requiring regenerable semantic layers.
pub fn validate_required_rasters_for_geometry(
    store: &RasterStore,
    adjustments: &DevelopSettings,
    target_geometry_key: Option<&str>,
) -> Result<(), String> {
    validate_required_rasters(store, adjustments)?;
    for id in click_selection_ids(adjustments) {
        if store
            .mask_geometry_key(&id)
            .as_deref()
            .is_some_and(|key| Some(key) != target_geometry_key)
        {
            return Err(format!(
                "{id}: exact click selection geometry changed; recreate the selection"
            ));
        }
    }
    Ok(())
}

pub fn validate_required_rasters(
    store: &RasterStore,
    adjustments: &DevelopSettings,
) -> Result<(), String> {
    let regenerable = regenerable_selection_ids(adjustments);
    let missing: Vec<_> = click_selection_ids(adjustments)
        .into_iter()
        .filter(|id| store.bound_mask_entry(id).is_none() && !regenerable.contains(id))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "missing exact click-selection rasters: {}",
            missing.join(", ")
        ))
    }
}
