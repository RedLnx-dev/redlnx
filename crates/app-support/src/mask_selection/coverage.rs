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
use super::sources::semantic_sources;
use redlnx_catalog::collateral_path::{CollateralPlacement, photo_sidecar_path};
use redlnx_catalog::mask_selection_file::{
    MaskSelectionRecord, SemanticRasterKind, read_mask_selections,
};
use redlnx_common::DevelopSettings;
use redlnx_common::mask_asset_path::{MaskAssetEncoding, valid_mask_asset_key};
use std::path::Path;
use uuid::Uuid;

/// Inspect only sidecar metadata before photo admission. A complete persisted
/// set needs no producer token; restore later verifies the assets and hashes.
pub fn has_persisted_generated_rasters_owner(
    photo_path: &Path,
    placement: &CollateralPlacement,
    adjustments: &DevelopSettings,
    owner: Option<Uuid>,
    target_geometry_key: Option<&str>,
) -> Result<bool, String> {
    let sidecar = photo_sidecar_path(photo_path, placement).map_err(|error| error.to_string())?;
    let records = read_mask_selections(&sidecar).map_err(|error| error.to_string())?;
    Ok(covers_semantic_sources(
        &records,
        adjustments,
        owner,
        target_geometry_key,
    ))
}

fn covers_semantic_sources(
    records: &[MaskSelectionRecord],
    adjustments: &DevelopSettings,
    owner: Option<Uuid>,
    target_geometry_key: Option<&str>,
) -> bool {
    let (kinds, depth_refs) = semantic_sources(adjustments);
    if kinds.is_empty() {
        return false;
    }
    let producers = Producers::default();
    let contains = |kind, mask_id: &str| {
        records.iter().any(|record| {
            record.variant_id == owner
                && record.geometry_key.as_deref().is_some()
                && record.geometry_key.as_deref() == target_geometry_key
                && producers.accepts(record.producer.as_deref())
                && record.semantic_kind == Some(kind)
                && record.mask_id == mask_id
                && record.asset_encoding != MaskAssetEncoding::Png8
                && valid_mask_asset_key(&record.raster_key)
        })
    };
    kinds.into_iter().all(|kind| contains(kind, ""))
        && depth_refs
            .iter()
            .all(|depth_ref| contains(SemanticRasterKind::Depth, depth_ref))
}
