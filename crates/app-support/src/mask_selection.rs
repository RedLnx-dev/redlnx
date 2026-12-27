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

//! Raster masks across a save and a reopen: the join between the catalog's
//! per-photo collateral and the render session's raster store.
//!
//! `redlnx-catalog` owns the sidecar location and selection records,
//! `redlnx-engine` the content-addressed raster store and codec; the app knows
//! both, so the join lives here.
//!
//! What travels where:
//!   - the XMP sidecar keeps the interop-safe Subject mask;
//!   - the `.redlnx` sidecar records click selections and semantic raster
//!     references, including native amounts that `crs` has no field for;
//!   - the raster bytes live beside the sidecar under `masks/`, addressed by
//!     content, so the sidecar stays small;
//!   - each record names the producer that drew it and each history step the
//!     assets of its state: a layer another producer drew is drawn again, and
//!     the version it replaces, or one a step cites, stays for undo and for
//!     comparison until no step cites it and the folder sweep takes it.
//!
//! On reopen, the XMP parser routes every Subject mask into the typed
//! `subject_masks` slot while the render reads only `masks`, so a click
//! selection left in the slot would be inert. [`restore()`] moves exactly the
//! masks the collateral names — never
//! one authored in the XMP — back into `masks`, which is also the list the
//! develop panel shows.

#[path = "mask_selection/persist.rs"]
mod persist;
pub use persist::{PersistedMasks, persist, persist_owner, persist_owner_with};

#[path = "mask_selection/restore.rs"]
mod restore;
pub use restore::{restore, restore_master_with_geometry, restore_owner};

#[path = "mask_selection/identity.rs"]
mod identity;
pub use identity::{ProducerFamily, producer_identity};

#[path = "mask_selection/layers.rs"]
mod layers;
pub use layers::restore_layers;

#[path = "mask_selection/assets.rs"]
mod assets;
pub use assets::{
    MASK_VERSIONS_BUDGET_BYTES, bound_asset_names, clone_owner, fingerprint_with_masks,
    sweep_assets_if_due,
};

#[path = "mask_selection/validation.rs"]
mod validation;
pub use validation::{
    mark_exact_masks_unavailable, require_resolved_exact_masks, validate_required_rasters,
    validate_required_rasters_for_geometry,
};

#[path = "mask_selection/coverage.rs"]
mod coverage;
pub use coverage::has_persisted_generated_rasters_owner;

#[path = "mask_selection/sources.rs"]
mod sources;

#[path = "mask_selection/tree.rs"]
mod tree;
pub use tree::{click_selection_ids, regenerable_selection_ids, selection_geometry_key};

/// Shown on a selection whose geometry differs from the open photo's.
pub const GEOMETRY_CHANGED: &str =
    "lens, film inversion or source geometry changed since this selection was made";

#[cfg(test)]
use redlnx_catalog::collateral_path::{CollateralPlacement, mask_asset_dir, photo_sidecar_path};
#[cfg(test)]
use redlnx_catalog::mask_selection_file::{SemanticRasterKind, read_mask_selections};
#[cfg(test)]
use redlnx_common::mask_asset_path::{MaskAssetEncoding, mask_asset_path_for};
#[cfg(test)]
use redlnx_common::{DevelopSettings, Mask};
#[cfg(test)]
use redlnx_engine::mask_asset;
#[cfg(test)]
use redlnx_engine::raster_store::RasterStore;
#[cfg(test)]
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
#[cfg(test)]
use tree::subject_in_tree;
#[cfg(test)]
use uuid::Uuid;

#[cfg(test)]
#[path = "mask_selection_tests.rs"]
mod tests;
