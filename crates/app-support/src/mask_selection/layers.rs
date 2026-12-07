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

use super::identity::Producers;
use super::sources::render_kind;
use redlnx_catalog::collateral_path::{CollateralPlacement, mask_asset_dir, photo_sidecar_path};
use redlnx_catalog::mask_selection_file::read_mask_selections;
use redlnx_common::mask_asset_path::{MaskAssetEncoding, valid_mask_asset_key};
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use std::path::Path;
use uuid::Uuid;

/// Bind, where `store` holds none for `geometry_key`, the newest collateral
/// version of each of `kinds` the producer of this build drew for it: a mask
/// that comes back (an undo, a jump in the history, a geometry it had before)
/// finds its pixels instead of a producer pass. Returns whether every kind is
/// bound.
pub fn restore_layers(
    photo_path: &Path,
    placement: &CollateralPlacement,
    store: &RasterStore,
    owner: Option<Uuid>,
    geometry_key: &str,
    kinds: &[SemanticMaskKind],
) -> Result<bool, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    let records = read_mask_selections(&sidecar).map_err(|error| error.to_string())?;
    let asset_dir = mask_asset_dir(photo_path, placement).map_err(|error| error.to_string())?;
    let producers = Producers::default();
    let mut all = true;
    for &kind in kinds {
        if store.kind_binding(kind).is_some()
            && store.kind_geometry_key(kind).as_deref() == Some(geometry_key)
        {
            continue;
        }
        let record = records.iter().rev().find(|record| {
            record.variant_id == owner
                && record.mask_id.is_empty()
                && record.semantic_kind.map(render_kind) == Some(kind)
                && record.geometry_key.as_deref() == Some(geometry_key)
                && record.asset_encoding != MaskAssetEncoding::Png8
                && valid_mask_asset_key(&record.raster_key)
                && producers.accepts(record.producer.as_deref())
        });
        let Some(record) = record else {
            all = false;
            continue;
        };
        let id = match super::restore::load_raster(store, &asset_dir, record) {
            Ok(id) => id,
            Err(_) => {
                all = false;
                continue;
            }
        };
        store.bind_kind_with_geometry(kind, id, geometry_key);
    }
    Ok(all)
}
