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

//! `.lrcat` (SQLite) catalog parsing, split per concern.
//!
//! A facade: each concern lives in its own file and the public API (`Lrcat*`
//! types, `load_develop_records*`, `list_*`, `parse_adjustments`,
//! `detect_training_poison_reason`) is re-exported as `redlnx_interop::lrcat::*`.
//!
//! - [`types`] — public records/summaries + crate-internal data carriers
//! - [`catalog`] — SQLite access, schema probing, `ValueRef` coercion
//! - [`metadata_filter`] — rating/label/pick → SQL
//! - [`develop_records`] — `load_develop_records*` + scoping + collection CTEs
//! - [`images`] — full-library image index (`load_image_index`)
//! - [`provenance_columns`] — edit-provenance columns (develop flag, touchTime,
//!   virtual-copy master/name)
//! - [`camera_metadata`] — per-image camera metadata harvesting
//! - [`iptc`] — per-image IPTC fields
//! - [`summaries`] — collection & folder summaries
//! - [`blob_parse`] — low-level Lua-table / XMP-setting extractors
//! - [`adjustments`] — `parse_adjustments` + direct Lua/XMP develop-settings parsing
//! - [`masks`] — catalog-specific mask / point-colour / local-curve parsing
//! - [`geometry`] — sensor-frame crop / mask / spot-removal geometry
//! - [`poison`] — AI-training-poison detection

mod adjustments;
mod blob_parse;
mod camera_metadata;
mod catalog;
mod collections;
mod develop_records;
mod geometry;
mod history;
mod images;
mod iptc;
mod keywords;
mod masks;
mod metadata_filter;
mod poison;
mod provenance_columns;
mod snapshot;
mod stacks;
mod summaries;
mod types;

pub use adjustments::parse_adjustments;
pub use catalog::{
    LRCAT_OPEN_IN_LIGHTROOM_MARKER, is_catalog_locked, is_open_in_lightroom_error,
    parse_capture_time,
};
pub use collections::load_collection_tree;
pub use develop_records::{
    load_develop_records, load_develop_records_filtered,
    load_develop_records_filtered_with_metadata,
};
pub use geometry::{LrcatSpot, orient_sensor_geometry, parse_lrcat_spots, sensor_to_oriented};
pub use history::{
    HISTORY_TABLE, LrcatHistoryScan, LrcatHistoryStep, LrcatHistorySummary,
    MAX_HISTORY_STEP_DECOMPRESSED_BYTES, inspect_history, inspect_history_for_images,
    scan_history_steps_for_images,
};
pub use images::{load_image_index, orientation_exif_from_lr_code};
pub use iptc::{
    MAX_XMP_PACKET_DECOMPRESSED_BYTES, RawXmpPayload, STRUCTURED_IPTC_KEYS,
    load_additional_xmp_blobs, load_image_iptc, load_image_iptc_batch, parse_lrcat_xmp_iptc,
};
pub use keywords::load_keyword_tree;
pub use poison::detect_training_poison_reason;
pub use snapshot::load_catalog_snapshot;
pub use stacks::load_stacks;
pub use summaries::{
    list_collection_summaries, list_collection_summaries_filtered, list_collections,
    list_folder_summaries, list_folder_summaries_filtered, list_root_folders,
};
pub use types::{
    LrcatCollectionSummary, LrcatCollectionTree, LrcatDevelopRecord, LrcatFolderSummary,
    LrcatImageRecord, LrcatKeywordTree, LrcatLoadResult, LrcatMetadataFilter, LrcatSmartCollection,
    LrcatSmartRule, LrcatSnapshot, LrcatStack,
};

// Lua blob primitives shared with the `.lrtemplate` reader (same grammar).
pub(crate) use blob_parse::{
    extract_named_table_block, extract_setting_value, lua_table_entries_to_attrs,
};

// Internal helpers and mask types the test module reaches through `super::*`.
#[cfg(test)]
pub(crate) use redlnx_common::masking::Mask;

#[cfg(test)]
#[path = "../lrcat_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../lrcat_mask_codec_golden_tests.rs"]
mod mask_codec_golden_tests;
