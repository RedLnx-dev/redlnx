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

use super::GEOMETRY_CHANGED;
use super::identity::Producers;
use super::sources::{clear_stale_depth_refs, optional_kinds, render_kind, semantic_sources};
use super::tree::{
    click_selection_ids, regenerable_selection_ids, rehydrate_mask, selection_geometry_key,
};
use redlnx_catalog::collateral_path::{CollateralPlacement, mask_asset_dir, photo_sidecar_path};
use redlnx_catalog::mask_selection_file::{
    MaskSelectionRecord, SemanticRasterKind, read_mask_selections,
};
use redlnx_common::DevelopSettings;
use redlnx_common::mask_asset_path::{
    MaskAssetEncoding, mask_asset_path_for, valid_mask_asset_key,
};
use redlnx_engine::mask_asset;
use redlnx_engine::raster_store::RasterStore;
use std::collections::HashSet;
use std::path::Path;
use uuid::Uuid;

/// Rebind persisted rasters into a fresh session store and put click masks
/// back where the render reads them. Returns the number of records restored.
pub fn restore(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &mut DevelopSettings,
) -> Result<usize, String> {
    restore_impl(photo_path, placement, store, adjustments, None, None, true)
}

/// Restore master adjustments read through XMP, including native collateral amounts.
pub fn restore_master_with_geometry(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &mut DevelopSettings,
    target_geometry_key: Option<&str>,
) -> Result<usize, String> {
    restore_impl(
        photo_path,
        placement,
        store,
        adjustments,
        None,
        target_geometry_key,
        true,
    )
}

pub fn restore_owner(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &mut DevelopSettings,
    owner: Option<Uuid>,
    target_geometry_key: Option<&str>,
) -> Result<usize, String> {
    restore_impl(
        photo_path,
        placement,
        store,
        adjustments,
        owner,
        target_geometry_key,
        false,
    )
}

fn restore_impl(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    adjustments: &mut DevelopSettings,
    owner: Option<Uuid>,
    target_geometry_key: Option<&str>,
    restore_native_amounts: bool,
) -> Result<usize, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    let all_records = read_mask_selections(&sidecar).map_err(|error| error.to_string())?;
    let records = owner_records(&all_records, owner, adjustments, store);
    let asset_dir = mask_asset_dir(photo_path, placement).map_err(|error| error.to_string())?;
    // A layer another producer drew is drawn again; its record stays.
    let producers = Producers::default();
    let matching = |record: &MaskSelectionRecord| {
        record.geometry_key.as_deref().is_some()
            && record.geometry_key.as_deref() == target_geometry_key
            && producers.accepts(record.producer.as_deref())
    };
    let RestorePlan {
        records,
        needed_kinds,
        kept,
        needed_depth_refs,
        has_persisted_depth,
        regenerable,
        expected,
    } = plan_restore(records, store, adjustments, target_geometry_key, &matching);
    let expected_key = |record: &MaskSelectionRecord| {
        target_geometry_key.map(|target| {
            expected
                .get(&record.mask_id)
                .cloned()
                .unwrap_or_else(|| target.to_string())
        })
    };

    let mut restored = 0;
    let mut unavailable = Vec::new();
    // Exact selections (clicks and persisted depth references) cannot be
    // regenerated: each problem stays on its own mask. Editorial layers are
    // produced again, so a bad record for them is only skipped.
    let mut refuse = |record: &MaskSelectionRecord, reason: String| {
        if !record.mask_id.is_empty() {
            store.mark_mask_unavailable(&record.mask_id, reason.clone());
        }
        unavailable.push(format!("{}: {reason}", record.mask_id));
    };
    for record in &records {
        if let Some(kind) = record.semantic_kind {
            if !matching(record) {
                continue;
            }
            if record.mask_id.is_empty() {
                if !needed_kinds.contains(&kind) && !kept.contains(&kind) {
                    continue;
                }
            } else if kind != SemanticRasterKind::Depth
                || !needed_depth_refs.contains(&record.mask_id)
            {
                continue;
            }
        } else if !rehydrate_mask(adjustments, record, restore_native_amounts) {
            continue;
        }
        // Drawn again from its own prompt by the producer this build runs.
        if record.semantic_kind.is_none()
            && regenerable.contains(&record.mask_id)
            && !producers.accepts(record.producer.as_deref())
        {
            continue;
        }
        let stale_click = record.semantic_kind.is_none()
            && record.geometry_key.is_some()
            && record.geometry_key != expected_key(record);
        if let Err(reason) = validate_record(record) {
            refuse(record, reason);
            continue;
        }
        if record.semantic_kind.is_none()
            || (record.semantic_kind == Some(SemanticRasterKind::Depth)
                && !record.mask_id.is_empty())
        {
            store.require_exact_mask(&record.mask_id);
        }
        if store
            .bound_mask_entry(&record.mask_id)
            .is_some_and(|(id, _)| id.as_str() == record.raster_key)
            && record.semantic_kind.is_none()
        {
            if stale_click {
                store.mark_mask_unavailable(&record.mask_id, GEOMETRY_CHANGED);
            } else {
                restored += 1;
            }
            continue;
        }
        let raster_id = match load_raster(store, &asset_dir, record) {
            Ok(raster) => raster,
            Err(reason) => {
                refuse(record, reason);
                continue;
            }
        };
        if let Some(kind) = record.semantic_kind {
            if record.mask_id.is_empty() {
                store.bind_kind_with_geometry(
                    render_kind(kind),
                    raster_id,
                    record.geometry_key.as_deref().expect("matched geometry"),
                );
            } else if kind == SemanticRasterKind::Depth {
                store.bind_mask_with_geometry(
                    &record.mask_id,
                    raster_id,
                    record.geometry_key.as_deref().expect("matched geometry"),
                );
            } else {
                refuse(record, "invalid semantic raster binding".into());
                continue;
            }
        } else if let Some(geometry_key) = record.geometry_key.as_deref() {
            let bound = target_geometry_key
                .filter(|_| !stale_click)
                .unwrap_or(geometry_key);
            store.bind_mask_with_geometry(&record.mask_id, raster_id, bound);
            if stale_click {
                store.mark_mask_unavailable(&record.mask_id, GEOMETRY_CHANGED);
                continue;
            }
        } else {
            store.bind_mask(&record.mask_id, raster_id);
        }
        restored += 1;
    }
    for id in click_selection_ids(adjustments) {
        if store
            .mask_geometry_key(&id)
            .is_some_and(|key| Some(key.as_str()) != target_geometry_key)
        {
            store.mark_mask_unavailable(&id, GEOMETRY_CHANGED);
        } else if store.bound_mask_entry(&id).is_none()
            && store.unavailable_mask_reason(&id).is_none()
        {
            store.mark_mask_unavailable(&id, "the saved selection is missing");
        }
    }
    if has_persisted_depth {
        for depth_ref in needed_depth_refs {
            if store.bound_mask_entry(&depth_ref).is_none()
                && store.unavailable_mask_reason(&depth_ref).is_none()
            {
                store.mark_mask_unavailable(&depth_ref, "the saved depth map is missing");
            }
        }
    }
    if !unavailable.is_empty() {
        tracing::warn!(
            target: "redlnx_app::mask_selection",
            photo = %photo_path.display(),
            unavailable = %unavailable.join("; "),
            "mask assets unavailable; the affected masks reopen without their rasters"
        );
    }
    Ok(restored)
}

fn validate_record(record: &MaskSelectionRecord) -> Result<(), String> {
    if (record.semantic_kind.is_some() && record.asset_encoding == MaskAssetEncoding::Png8)
        || (record.semantic_kind.is_none() && record.asset_encoding != MaskAssetEncoding::Png8)
        || (record
            .semantic_kind
            .is_some_and(|kind| kind != SemanticRasterKind::Depth)
            && !record.mask_id.is_empty())
    {
        return Err("invalid raster record".into());
    }
    if !valid_mask_asset_key(&record.raster_key) {
        return Err("invalid raster content key".into());
    }
    Ok(())
}

pub(super) fn load_raster(
    store: &RasterStore,
    asset_dir: &Path,
    record: &MaskSelectionRecord,
) -> Result<redlnx_engine::raster_store::RasterId, String> {
    let path = mask_asset_path_for(asset_dir, &record.raster_key, record.asset_encoding);
    let loaded = match record.asset_encoding {
        MaskAssetEncoding::Png8 => mask_asset::read_asset(&path),
        MaskAssetEncoding::F32Le => mask_asset::read_f32_asset(&path),
        MaskAssetEncoding::Png16 => mask_asset::read_png16_asset(&path),
    };
    let entry = match loaded {
        Ok(entry) => entry,
        Err(error) => return Err(format!("mask asset is unreadable: {error}")),
    };
    // The file name is the content address, so re-uploading must reproduce
    // it. A mismatch means the asset was swapped or truncated: refuse it
    // rather than bind a selection that covers different pixels.
    let raster_id = store.upload(entry.width, entry.height, entry.weights);
    if raster_id.as_str() != record.raster_key {
        return Err("mask asset does not match its content address".into());
    }
    if let Some(producer) = &record.producer {
        store.set_producer(&raster_id, producer);
    }
    Ok(raster_id)
}

fn owner_records(
    all_records: &[MaskSelectionRecord],
    owner: Option<Uuid>,
    adjustments: &DevelopSettings,
    store: &RasterStore,
) -> Vec<MaskSelectionRecord> {
    let mut records: Vec<_> = all_records
        .iter()
        .filter(|record| record.variant_id == owner)
        .cloned()
        .collect();
    // Historical click ids share this photo's namespace even when copied to
    // another owner. Prefer the active owner's native record when available.
    for id in click_selection_ids(adjustments) {
        if !records
            .iter()
            .any(|record| record.semantic_kind.is_none() && record.mask_id == id)
            && let Some(record) = all_records
                .iter()
                .find(|record| record.semantic_kind.is_none() && record.mask_id == id)
        {
            records.push(record.clone());
        }
    }
    for id in click_selection_ids(adjustments) {
        store.require_exact_mask(&id);
    }
    records
}

struct RestorePlan {
    records: Vec<MaskSelectionRecord>,
    needed_kinds: HashSet<SemanticRasterKind>,
    kept: Vec<SemanticRasterKind>,
    needed_depth_refs: HashSet<String>,
    has_persisted_depth: bool,
    regenerable: HashSet<String>,
    expected: std::collections::HashMap<String, String>,
}

fn plan_restore(
    records: Vec<MaskSelectionRecord>,
    store: &RasterStore,
    adjustments: &mut DevelopSettings,
    target_geometry_key: Option<&str>,
    matching: &impl Fn(&MaskSelectionRecord) -> bool,
) -> RestorePlan {
    let (needed_kinds, original_depth_refs) = semantic_sources(adjustments);
    // Of a layer's versions that fit, the newest is the one bound.
    let mut fitting = HashSet::new();
    let mut newest_first: Vec<_> = records.into_iter().rev().collect();
    newest_first.retain(|record| {
        record.semantic_kind.is_none()
            || !matching(record)
            || fitting.insert((record.semantic_kind, record.mask_id.clone()))
    });
    newest_first.reverse();
    let records = newest_first;
    let regenerable = regenerable_selection_ids(adjustments);
    // A selection drawn from its own prompt was saved under its prompt too: a
    // raster made for other parts or another gesture under the same id is stale.
    let expected: std::collections::HashMap<String, String> = target_geometry_key
        .map(|target| {
            click_selection_ids(adjustments)
                .into_iter()
                .map(|id| {
                    let key = selection_geometry_key(adjustments, &id, target);
                    (id, key)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut stale_depth_refs = HashSet::new();
    let kept = optional_kinds(&needed_kinds);
    for kind in needed_kinds.iter().chain(&kept).copied() {
        if !records
            .iter()
            .filter(|record| record.semantic_kind == Some(kind) && record.mask_id.is_empty())
            .any(matching)
            && (target_geometry_key.is_none()
                || store.kind_geometry_key(render_kind(kind)).as_deref() != target_geometry_key)
        {
            store.unbind_kind(render_kind(kind));
        }
    }
    let has_matching_depth_kind = records.iter().any(|record| {
        record.semantic_kind == Some(SemanticRasterKind::Depth)
            && record.mask_id.is_empty()
            && matching(record)
    });
    for depth_ref in &original_depth_refs {
        let record = records.iter().find(|record| {
            record.semantic_kind == Some(SemanticRasterKind::Depth) && record.mask_id == *depth_ref
        });
        let stale = match record {
            Some(record) => !matching(record),
            None => !has_matching_depth_kind,
        };
        if stale
            && (target_geometry_key.is_none()
                || store.mask_geometry_key(depth_ref).as_deref() != target_geometry_key)
        {
            store.unbind_mask(depth_ref);
            stale_depth_refs.insert(depth_ref.clone());
        }
    }
    clear_stale_depth_refs(&mut adjustments.masks, &stale_depth_refs);
    let (_, needed_depth_refs) = semantic_sources(adjustments);
    let has_persisted_depth = records
        .iter()
        .any(|record| record.semantic_kind == Some(SemanticRasterKind::Depth) && matching(record));
    if has_persisted_depth {
        for depth_ref in &needed_depth_refs {
            store.require_exact_mask(depth_ref);
        }
    }

    RestorePlan {
        records,
        needed_kinds,
        kept,
        needed_depth_refs,
        has_persisted_depth,
        regenerable,
        expected,
    }
}
