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

//! Data types of the `.lrcat` parsers: the public `Lrcat*` records and
//! summaries, and the crate-internal carriers (`SettingsSource`,
//! `CameraMetadata`, `CameraModelLookup`).

#[derive(Debug, Clone)]
pub struct LrcatDevelopRecord {
    pub image_id: i64,
    pub settings_blob: String,
    pub collection_names: Vec<String>,
    pub raw_path: Option<String>,
    pub rating: Option<i8>,
    pub color_label: Option<String>,
    pub pick_status: Option<i8>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub iso: Option<u32>,
    pub focal_length: Option<f32>,
    pub aperture: Option<f32>,
    pub exposure_time: Option<f32>,
    pub capture_date: Option<String>,
    /// `true` when the photo was worked on in Develop
    /// (`hasDevelopAdjustmentsEx > 0`); `false` = untouched / default
    /// settings; `None` when the schema lacks the flag.
    pub has_develop_adjustments: Option<bool>,
    /// Last-edited timestamp (`Adobe_images.touchTime`) as unix seconds.
    /// Updated by metadata touches too — a recency proxy, not strict
    /// develop time. `None` when never touched or column missing.
    pub touch_time_unix_seconds: Option<i64>,
    /// Master image id when this record is a virtual copy
    /// (`Adobe_images.masterImage`), `None` for masters.
    pub master_image: Option<i64>,
    /// User-visible virtual-copy label (`Adobe_images.copyName`).
    pub copy_name: Option<String>,
    /// Harvested GPS latitude in decimal degrees (`AgHarvestedExifMetadata`).
    pub gps_latitude: Option<f64>,
    /// Harvested GPS longitude in decimal degrees.
    pub gps_longitude: Option<f64>,
}

/// One row per `Adobe_images` record, developed or not (`LrcatDevelopRecord`
/// covers non-trivial develop blobs only). Camera fields and GPS come from the
/// shared harvested-metadata map.
#[derive(Debug, Clone, Default)]
pub struct LrcatImageRecord {
    /// Stable catalog identity (`Adobe_images.id_global`). Older synthetic
    /// schemas fall back to the source-scoped `local:<id_local>` form.
    pub external_id: String,
    pub image_id: i64,
    /// `Some(master)` for virtual copies (0/NULL sentinel already filtered).
    pub master_image: Option<i64>,
    pub copy_name: Option<String>,
    pub raw_path: Option<String>,
    /// Stable folder identity when the catalog has one, otherwise the
    /// source-scoped `local:<AgLibraryFolder.id_local>` fallback.
    pub folder_external_id: Option<String>,
    pub rating: Option<i8>,
    pub color_label: Option<String>,
    pub pick_status: Option<i8>,
    /// `Adobe_images.fileFormat` (e.g. `RAW`, `DNG`, `JPG`), informational.
    pub file_format: Option<String>,
    /// `Adobe_images.orientation` raw code (e.g. `AB`); not mapped to EXIF
    /// here, the mapping is unverified on real catalogs.
    pub orientation: Option<String>,
    /// `Adobe_images.fileWidth`/`fileHeight` — pixel dims of the file
    /// (pre-orientation), populated on 99.98% of a real v13 catalog.
    pub file_width: Option<i64>,
    pub file_height: Option<i64>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub focal_length: Option<f32>,
    pub aperture: Option<f32>,
    pub exposure_time: Option<f32>,
    pub capture_date: Option<String>,
    pub gps_latitude: Option<f64>,
    pub gps_longitude: Option<f64>,
    /// `AgHarvestedExifMetadata.gpsAltitude` in metres and `flashFired` — the
    /// harvest's perimeter is stated in `camera_metadata`.
    pub gps_altitude_meters: Option<f64>,
    pub flash: Option<bool>,
    /// Per-image change hints, not a per-category changelog: sync still
    /// compares normalized values.
    pub touch_time_unix_seconds: Option<i64>,
    pub touch_count: Option<i64>,
}

/// One consistent read of every import concern from a single read-only
/// SQLite transaction.
#[derive(Debug, Clone)]
pub struct LrcatSnapshot {
    pub images: Vec<LrcatImageRecord>,
    pub develop_records: Vec<LrcatDevelopRecord>,
    pub keyword_tree: LrcatKeywordTree,
    pub stacks: Vec<LrcatStack>,
    pub collection_tree: LrcatCollectionTree,
}

/// Raw keyword hierarchy + per-image memberships from `AgLibraryKeyword` /
/// `AgLibraryKeywordImage`. Ids are lrcat-local; `parent` is `None` for roots
/// (including children of the unnamed lrcat root row, which is dropped).
#[derive(Debug, Clone, Default)]
pub struct LrcatKeywordTree {
    pub keywords: Vec<(i64, Option<i64>, String)>,
    pub memberships: Vec<(i64, i64)>,
}

/// One catalog stack: members `(image_id, position)` ordered by position;
/// the representative is position 1.
#[derive(Debug, Clone)]
pub struct LrcatStack {
    pub id: i64,
    pub members: Vec<(i64, i64)>,
}

/// Raw collection hierarchy + memberships `(collection_id, image_id)` from
/// `AgLibraryCollection` / `AgLibraryCollectionImage`, unfiltered by develop
/// state (unlike the flat per-record `collection_names`).
#[derive(Debug, Clone, Default)]
pub struct LrcatCollectionTree {
    pub collections: Vec<(i64, Option<i64>, String)>,
    pub memberships: Vec<(i64, i64)>,
    /// Rule-based collections, kept out of `collections`: they store a
    /// search, not members.
    pub smart_collections: Vec<LrcatSmartCollection>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LrcatSmartCollection {
    pub id: i64,
    pub parent: Option<i64>,
    pub name: String,
    /// `intersect` (all rules) or `union` (any rule).
    pub combine: String,
    /// `None` when a rule is a nested group or has no criteria.
    pub rules: Option<Vec<LrcatSmartRule>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LrcatSmartRule {
    pub criteria: String,
    pub operation: String,
    pub value: Option<String>,
    /// `days` | `weeks` | `months` | `years` for an `inLast` date rule.
    pub value_units: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LrcatLoadResult {
    pub records: Vec<LrcatDevelopRecord>,
    pub source_table: String,
}

#[derive(Debug, Clone)]
pub struct LrcatCollectionSummary {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub developed_image_count: usize,
    pub direct_developed_image_count: usize,
}

#[derive(Debug, Clone)]
pub struct LrcatFolderSummary {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub developed_image_count: usize,
    pub direct_developed_image_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct LrcatMetadataFilter {
    pub rating_values: Vec<i8>,
    pub color_labels: Vec<String>,
    pub pick_states: Vec<String>,
}

impl LrcatMetadataFilter {
    pub(crate) fn has_filters(&self) -> bool {
        !self.rating_values.is_empty()
            || !self.color_labels.is_empty()
            || !self.pick_states.is_empty()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SettingsSource {
    pub(crate) table: String,
    pub(crate) image_column: String,
    pub(crate) settings_column: String,
    pub(crate) order_column: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CameraMetadata {
    pub(crate) make: Option<String>,
    pub(crate) model: Option<String>,
    /// Lens name, resolved through `AgInternedExifLens` the same way the camera
    /// model is: the harvest table stores a reference, not the text.
    pub(crate) lens: Option<String>,
    pub(crate) iso: Option<u32>,
    pub(crate) focal_length: Option<f32>,
    pub(crate) aperture: Option<f32>,
    pub(crate) exposure_time: Option<f32>,
    pub(crate) capture_date: Option<String>,
    pub(crate) gps_latitude: Option<f64>,
    pub(crate) gps_longitude: Option<f64>,
    pub(crate) gps_altitude_meters: Option<f64>,
    pub(crate) flash: Option<bool>,
}

#[derive(Debug, Clone)]
pub(crate) struct CameraModelLookup {
    pub(crate) table: String,
    pub(crate) id_column: String,
    pub(crate) value_column: String,
    pub(crate) make_column: Option<String>,
}
