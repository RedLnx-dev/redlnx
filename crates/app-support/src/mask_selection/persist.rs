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

use super::assets::{MASK_VERSIONS_BUDGET_BYTES, collect_dropped_assets, measured_asset_bytes};
use super::sources::{optional_kinds, render_kind, semantic_sources};
use super::tree::{click_selection_ids, selection_geometry_key, selection_skin_tone};
use redlnx_catalog::collateral_path::{CollateralPlacement, mask_asset_dir, photo_sidecar_path};
use redlnx_catalog::mask_selection_file::{
    MaskSelectionRecord, MaskSelectionWrite, SemanticRasterKind, read_mask_selections,
    write_mask_selections_for_owner_with,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::mask_asset;
use redlnx_engine::raster_store::RasterStore;
use std::path::Path;
use uuid::Uuid;

/// Persist master click selections. Semantic workflows also provide target
/// geometry through `persist_owner`. Returns the number of records written.
pub fn persist(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &DevelopSettings,
) -> Result<usize, String> {
    persist_owner(photo_path, placement, store, adjustments, None, None)
}

/// Write what the store resolves now. Editorial layers that are not ready are
/// produced again on reopen; an exact selection that is unavailable keeps the
/// record it already had, so a save never drops pixels it cannot recreate.
pub fn persist_owner(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &DevelopSettings,
    owner: Option<Uuid>,
    geometry_key: Option<&str>,
) -> Result<usize, String> {
    persist_owner_with(
        photo_path,
        placement,
        store,
        adjustments,
        owner,
        geometry_key,
        false,
    )
    .map(|persisted| persisted.records)
}

/// What [`crate::mask_selection::persist_owner_with`] wrote: the record count and the asset file
/// names of the state, which its history step cites.
pub struct PersistedMasks {
    pub records: usize,
    pub assets: Vec<String>,
}

/// [`crate::mask_selection::persist_owner`]; `cite_latest_step` when the rasters were bound after the
/// newest step was saved, for the state that step holds.
pub fn persist_owner_with(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &DevelopSettings,
    owner: Option<Uuid>,
    geometry_key: Option<&str>,
    cite_latest_step: bool,
) -> Result<PersistedMasks, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    let asset_dir = mask_asset_dir(photo_path, placement).map_err(|error| error.to_string())?;
    let previous = read_mask_selections(&sidecar).map_err(|error| error.to_string())?;
    let carried = |mask_id: &str, kind: Option<SemanticRasterKind>| {
        previous
            .iter()
            .rev()
            .find(|record| {
                record.variant_id == owner
                    && record.mask_id == mask_id
                    && record.semantic_kind == kind
            })
            .cloned()
            .map(|mut record| {
                record.superseded = false;
                record
            })
    };
    let current = |key: Option<String>| geometry_key.is_none() || key.as_deref() == geometry_key;

    let mut records = Vec::new();
    for (mask_id, raster_id) in store.mask_bindings() {
        let Some(skin_tone) = selection_skin_tone(adjustments, &mask_id) else {
            continue;
        };
        let Some(entry) = store.get(&raster_id) else {
            continue;
        };
        mask_asset::write_asset(&asset_dir, raster_id.as_str(), &entry)?;
        let mut record = MaskSelectionRecord::new(
            mask_id.clone(),
            raster_id.as_str().to_string(),
            entry.width,
            entry.height,
            skin_tone,
        );
        record.geometry_key = store
            .mask_geometry_key(&mask_id)
            .map(|geometry| selection_geometry_key(adjustments, &mask_id, &geometry));
        record.producer = store.producer(&raster_id);
        records.push(record);
    }
    for mask_id in click_selection_ids(adjustments) {
        if store.bound_mask_entry(&mask_id).is_some() {
            continue;
        }
        let Some(skin_tone) = selection_skin_tone(adjustments, &mask_id) else {
            continue;
        };
        if let Some((raster_id, entry, geometry)) = store.held_mask_entry(&mask_id) {
            mask_asset::write_asset(&asset_dir, raster_id.as_str(), &entry)?;
            let mut record = MaskSelectionRecord::new(
                mask_id.clone(),
                raster_id.as_str().to_string(),
                entry.width,
                entry.height,
                skin_tone,
            );
            record.geometry_key = Some(selection_geometry_key(adjustments, &mask_id, &geometry));
            record.producer = store.producer(&raster_id);
            records.push(record);
        } else if let Some(record) = carried(&mask_id, None) {
            records.push(record);
        }
    }
    let (kinds, depth_refs) = semantic_sources(adjustments);
    let kept = optional_kinds(&kinds);
    for kind in kinds.into_iter().chain(kept) {
        let kind_geometry = store.kind_geometry_key(render_kind(kind));
        let Some((raster_id, entry)) = store
            .kind_binding(render_kind(kind))
            .filter(|_| current(kind_geometry.clone()))
        else {
            continue;
        };
        let encoding = mask_asset::write_semantic_asset(&asset_dir, raster_id.as_str(), &entry)?;
        let mut record = MaskSelectionRecord::semantic(
            kind,
            String::new(),
            raster_id.as_str().to_string(),
            entry.width,
            entry.height,
        );
        record.asset_encoding = encoding;
        record.geometry_key = kind_geometry;
        record.producer = store.producer(&raster_id);
        records.push(record);
    }
    for depth_ref in depth_refs {
        let depth_geometry = store.mask_geometry_key(&depth_ref);
        let Some((raster_id, entry)) = store
            .bound_mask_entry(&depth_ref)
            .filter(|_| current(depth_geometry.clone()))
        else {
            records.extend(carried(&depth_ref, Some(SemanticRasterKind::Depth)));
            continue;
        };
        let encoding = mask_asset::write_semantic_asset(&asset_dir, raster_id.as_str(), &entry)?;
        let mut record = MaskSelectionRecord::semantic(
            SemanticRasterKind::Depth,
            depth_ref.clone(),
            raster_id.as_str().to_string(),
            entry.width,
            entry.height,
        );
        record.asset_encoding = encoding;
        record.geometry_key = depth_geometry;
        record.producer = store.producer(&raster_id);
        records.push(record);
    }
    records.sort_by(|left, right| {
        (left.mask_id.as_str(), left.semantic_kind)
            .cmp(&(right.mask_id.as_str(), right.semantic_kind))
    });
    let write = MaskSelectionWrite {
        cite_latest_step,
        keep_replaced_versions: sidecar
            .parent()
            .and_then(measured_asset_bytes)
            .is_none_or(|bytes| bytes < MASK_VERSIONS_BUDGET_BYTES),
    };
    let merged = write_mask_selections_for_owner_with(&sidecar, owner, &records, write)
        .map_err(|error| error.to_string())?;

    collect_dropped_assets(&sidecar, &asset_dir, &previous, &merged);
    let mut assets: Vec<String> = records
        .iter()
        .map(MaskSelectionRecord::asset_file_name)
        .collect();
    assets.sort();
    assets.dedup();
    Ok(PersistedMasks {
        records: records.len(),
        assets,
    })
}
