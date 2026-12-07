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
//
// Look-pack Tauri surface. `redlnx_render::packs` scans the bundled and user
// dirs and resolves each entry to an `Arc<Lut3D>`, skipping bad ones; this
// module
//
//   * loads the registry at startup and again after a LUT import
//     (AppState::pack_looks),
//   * exposes it to the UI (`list_look_packs`),
//   * keeps the session commands for imported styles,
//   * resolves each photo's chosen pack for preview and export.
//
// The chosen look goes through `apply_3d_lut` at the same post-adjustments
// seam as the extracted style. A user pack in `<catalog>/packs/` loads exactly
// like the bundled t3mujin pack.

use std::sync::{Arc, RwLock};

use redlnx_render::{Lut3D, PackLoader, PackRegistry};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;
use crate::tauri_commands::colour_tables::ColourTableOrigin;

/// A resolved pack or legacy imported-style look. Cheap to clone (`Arc`-shared cube).
///
/// It carries its own provenance: a registry key does not say whether the
/// winning pack is bundled or the user's, and an imported style's cube is in
/// no registry.
#[derive(Clone)]
pub struct ActivePackLook {
    pub key: String,
    pub lut: Arc<Lut3D>,
    pub intensity: f32,
    /// What the pinned look is called, for the develop readout.
    pub label: String,
    pub origin: ColourTableOrigin,
    /// The entry file the cube was read from, or the style that brought it.
    pub source: String,
}

/// The bundled and user packs, scanned on first use. A bad pack is skipped,
/// never blocks startup.
pub fn load_registry() -> Arc<PackRegistry> {
    let slot = registry_slot()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    slot.clone()
}

/// Scan again after the user's packs changed (a LUT import), for every reader
/// from the next render on.
pub fn reload_registry() -> Arc<PackRegistry> {
    let fresh = Arc::new(scan_registry());
    *registry_slot()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = fresh.clone();
    fresh
}

fn registry_slot() -> &'static RwLock<Arc<PackRegistry>> {
    static REGISTRY: std::sync::OnceLock<RwLock<Arc<PackRegistry>>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Arc::new(scan_registry())))
}

fn scan_registry() -> PackRegistry {
    let dirs = redlnx_app::runtime_setup::resolve_pack_asset_dirs();
    let mut registry = PackLoader::scan(&dirs);
    registry.extend(redlnx_app::camera_looks::camera_look_pack_entries());
    tracing::info!(
        looks = registry.len(),
        dirs = dirs.len(),
        "look packs loaded"
    );
    registry
}

/// One row of the look-pack list the UI renders in the develop selector.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LookPackEntry {
    pub key: String,
    pub label: String,
    pub pack: String,
    pub attribution: String,
}

/// Every loaded look (bundled + user), stable key order, for the UI selector.
#[tauri::command]
pub fn list_look_packs(state: State<'_, AppState>) -> Vec<LookPackEntry> {
    state
        .pack_looks()
        .looks()
        .map(|look| LookPackEntry {
            key: look.key.clone(),
            label: look.label.clone(),
            pack: look.pack.clone(),
            attribution: look.attribution.clone(),
        })
        .collect()
}

/// Pin the active look by key (`None` or empty clears it). An unknown key is
/// an error, not a silent no-op.
#[tauri::command]
pub fn set_active_look_pack(state: State<'_, AppState>, key: Option<String>) -> Result<(), String> {
    let mut slot = state
        .active_pack_look
        .lock()
        .map_err(|_| "active-look-pack lock poisoned")?;
    match key.filter(|k| !k.trim().is_empty()) {
        None => {
            *slot = None;
            Ok(())
        }
        Some(key) => {
            let registry = state.pack_looks();
            let look = registry
                .get(&key)
                .ok_or_else(|| format!("unknown look-pack key '{key}'"))?;
            *slot = Some(ActivePackLook {
                key: look.key.clone(),
                lut: look.lut.clone(),
                intensity: 1.0,
                label: look.label.clone(),
                origin: pack_origin(&look.file),
                source: look.file.to_string_lossy().into_owned(),
            });
            Ok(())
        }
    }
}

/// Resolve only the pack selected by this photo, at the amount it chose. A
/// missing asset is a no-op; it must never substitute the look from another
/// photo or the session slot.
pub(super) fn resolve_photo_pack(
    registry: &PackRegistry,
    adjustments: &redlnx_common::DevelopSettings,
) -> Option<ActivePackLook> {
    let look = registry.get(adjustments.look_pack.as_deref()?)?;
    Some(ActivePackLook {
        key: look.key.clone(),
        lut: look.lut.clone(),
        intensity: adjustments
            .look_pack_amount
            .filter(|amount| amount.is_finite())
            .map_or(1.0, |amount| amount.clamp(0.0, 1.0)),
        label: look.label.clone(),
        origin: pack_origin(&look.file),
        source: look.file.to_string_lossy().into_owned(),
    })
}

pub(super) fn snapshot_for_photo(
    state: &AppState,
    adjustments: &redlnx_common::DevelopSettings,
    use_imported_style: bool,
) -> Option<ActivePackLook> {
    if adjustments.look_pack.is_some() {
        return resolve_photo_pack(&state.pack_looks(), adjustments);
    }
    if !use_imported_style {
        return None;
    }
    state
        .active_pack_look
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .filter(|look| look.origin == ColourTableOrigin::ImportedStyle)
}

impl ActivePackLook {
    pub(super) fn post_lut(&self) -> redlnx_render::PostLut {
        redlnx_render::PostLut {
            lut: self.lut.clone(),
            weight: self.intensity,
        }
    }
}

pub(crate) fn apply_active_look(image: &mut redlnx_render::LinearImage, active: &ActivePackLook) {
    redlnx_render::apply_3d_lut_weighted(image, &active.lut, active.intensity);
}

/// Bundled or the user's own, by the directory the entry was read from: the
/// user packs dir is scanned last and overrides bundled keys, so only the
/// winning file tells.
fn pack_origin(file: &std::path::Path) -> ColourTableOrigin {
    if file.starts_with(redlnx_app::catalog_dir::packs_dir()) {
        ColourTableOrigin::UserPack
    } else {
        ColourTableOrigin::BundledPack
    }
}
