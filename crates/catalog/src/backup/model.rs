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

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The bundle folder's extension, and the manifest's `format`.
pub const BACKUP_EXT: &str = "redlnxbackup";
/// Up to schema 4, the bundle folder's name and the manifest's `format`.
pub const NAME_BEFORE_SCHEMA_5: &str = ".RedLnxCatalog";
pub const BUNDLE_SCHEMA_VERSION: u32 = 8;
pub const MANIFEST_FILE: &str = "manifest.json";
pub const DATA_FILE: &str = "catalog.json";
pub const STYLE_LIBRARY_FILE: &str = "style-library.json";
pub const COLLECTIONS_DIR: &str = "collections";
pub const STYLES_DIR: &str = "styles";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupCarrier {
    Database,
    CollectionFiles,
    StyleFiles,
    Rebuildable,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInventory {
    pub table: &'static str,
    pub included: bool,
    pub carrier: BackupCarrier,
    pub reason: &'static str,
}

macro_rules! table {
    ($table:literal, $included:literal, $carrier:ident, $reason:literal) => {
        TableInventory {
            table: $table,
            included: $included,
            carrier: BackupCarrier::$carrier,
            reason: $reason,
        }
    };
}

pub const TABLE_INVENTORY: &[TableInventory] = &[
    table!(
        "asset",
        false,
        Rebuildable,
        "identity is rebuilt from files and fingerprints"
    ),
    table!(
        "file",
        false,
        Rebuildable,
        "filesystem index with absolute machine-local paths"
    ),
    table!(
        "variant",
        false,
        Rebuildable,
        "edit identity is rebuilt from sidecars"
    ),
    table!("metadata", false, Rebuildable, "EXIF projection"),
    table!("ratings_flags", false, Rebuildable, "XMP projection"),
    table!(
        "variant_ratings_flags",
        true,
        Database,
        "virtual-copy grading has no file carrier"
    ),
    table!(
        "collection",
        true,
        CollectionFiles,
        "canonical collection files plus train flag projection"
    ),
    table!(
        "collection_closure",
        false,
        Rebuildable,
        "derived from collection parent links"
    ),
    table!(
        "collection_member_tombstone",
        true,
        CollectionFiles,
        "deleted members kept on record in the collection files"
    ),
    table!(
        "collection_member",
        true,
        CollectionFiles,
        "fingerprint-keyed canonical collection files"
    ),
    table!(
        "workspace",
        true,
        CollectionFiles,
        "canonical workspace files beside the collection files"
    ),
    table!(
        "workspace_folder",
        true,
        CollectionFiles,
        "canonical workspace files beside the collection files"
    ),
    table!(
        "workspace_collection",
        true,
        CollectionFiles,
        "canonical workspace files beside the collection files"
    ),
    table!(
        "stack",
        true,
        Database,
        "user grouping has no independent file carrier"
    ),
    table!(
        "stack_member",
        true,
        Database,
        "portable fingerprint projection"
    ),
    table!(
        "asset_lineage",
        true,
        Database,
        "ordered merge provenance and recipe"
    ),
    table!(
        "raw_pair_separated",
        true,
        Database,
        "RAW pairs unstacked by hand have no file carrier"
    ),
    table!("keyword", false, Rebuildable, "XMP keyword projection"),
    table!(
        "asset_keyword",
        false,
        Rebuildable,
        "XMP keyword projection"
    ),
    table!("gps", false, Rebuildable, "EXIF/XMP projection"),
    table!(
        "iptc",
        true,
        Database,
        "catalog-only IPTC rows (no sidecar carrier); XMP-backed rows remain rebuildable"
    ),
    table!(
        "develop",
        true,
        Database,
        "native RedLnx rows are user-owned; imported Lightroom/XMP rows remain rebuildable"
    ),
    table!(
        "develop_history_step",
        false,
        Rebuildable,
        "projection of the history in the .redlnx sidecars"
    ),
    table!(
        "ai_denoise_plane",
        false,
        Rebuildable,
        "census of the denoise planes stored beside the photos"
    ),
    table!(
        "cull_choice",
        false,
        Rebuildable,
        "projection of the cull choices in the .redlnx sidecars"
    ),
    table!(
        "export_recipe",
        false,
        Rebuildable,
        "index of the recipe files"
    ),
    table!(
        "export_run",
        false,
        Rebuildable,
        "machine-local ledger of interrupted exports"
    ),
    table!(
        "export_run_item",
        false,
        Rebuildable,
        "machine-local ledger of interrupted exports"
    ),
    table!(
        "hot_folder",
        false,
        Rebuildable,
        "a folder this machine watches"
    ),
    table!(
        "hot_folder_file",
        false,
        Rebuildable,
        "a folder this machine watches"
    ),
    table!(
        "embedding",
        false,
        Rebuildable,
        "derived costly index excluded from the portable delta"
    ),
    table!(
        "face_scan",
        false,
        Rebuildable,
        "the faces job scans the photos again"
    ),
    table!(
        "face_detection",
        false,
        Rebuildable,
        "the faces job scans the photos again"
    ),
    table!(
        "face_embedding",
        false,
        Rebuildable,
        "the faces job scans the photos again"
    ),
    table!(
        "face_assignment",
        false,
        Rebuildable,
        "the grouping assigns again; a user's assignment is kept as its confirm constraint"
    ),
    table!("person", true, Database, "the people and their names"),
    table!(
        "person_constraint",
        true,
        Database,
        "the user's corrections, held by photo fingerprint and box"
    ),
    table!(
        "merge_history",
        true,
        Database,
        "the user's merges of two people"
    ),
    table!(
        "semantic",
        false,
        Rebuildable,
        "derived scoring projection excluded from the portable delta"
    ),
    table!(
        "ingest_status",
        false,
        Rebuildable,
        "queue state is rebuilt by scanning"
    ),
    table!(
        "style",
        true,
        StyleFiles,
        "style manifests are rebuilt from style files"
    ),
    table!(
        "style_embedding",
        false,
        Rebuildable,
        "derived costly style index"
    ),
    table!(
        "job_policy",
        true,
        Database,
        "user consent and scheduling policy"
    ),
    table!(
        "batch_apply_journal",
        true,
        Database,
        "undo history and prior sidecar bytes"
    ),
    table!(
        "train_folder",
        true,
        Database,
        "user-curated training source"
    ),
    table!(
        "capture_time_correction",
        true,
        Database,
        "user-authored reversible correction"
    ),
    table!(
        "capture_time_correction_history",
        true,
        Database,
        "user-authored correction history"
    ),
    table!(
        "near_dup_pair",
        false,
        Rebuildable,
        "derived near-duplicate candidates"
    ),
    table!(
        "folder_check",
        false,
        Rebuildable,
        "machine-local folder times of the last missing-files check"
    ),
    table!(
        "file_missing",
        false,
        Rebuildable,
        "derived answer of the last missing-files check"
    ),
    table!(
        "export_destination",
        false,
        Rebuildable,
        "machine-local folders exports wrote into, which watched folders leave out"
    ),
    table!(
        "removed_file",
        false,
        Rebuildable,
        "machine-local files of removed photos, which watched folders leave out"
    ),
    table!(
        "auto_import_dir",
        false,
        Rebuildable,
        "machine-local folder times of the watched trees' last listing"
    ),
    table!(
        "catalog_root",
        false,
        Rebuildable,
        "where this machine last opened the catalog folder"
    ),
    table!(
        "catalog_source",
        true,
        Database,
        "the imported Lightroom catalogs"
    ),
    table!(
        "lrcat_sync_run",
        false,
        Rebuildable,
        "a sync's undo names this catalog's asset ids"
    ),
    table!(
        "lrcat_sync_file_backup",
        false,
        Rebuildable,
        "the sidecar bytes a sync's undo puts back, with its run"
    ),
    table!(
        "catalog_source_scope",
        true,
        Database,
        "what each Lightroom import took in"
    ),
    table!(
        "catalog_asset_source",
        true,
        Database,
        "fingerprint-keyed links from photos to their Lightroom images"
    ),
    table!(
        "catalog_collection_source",
        true,
        Database,
        "links from collections to their Lightroom collections"
    ),
    table!(
        "catalog_collection_member_source",
        true,
        Database,
        "fingerprint-keyed Lightroom collection memberships"
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCount {
    pub table: String,
    pub rows: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub format: String,
    pub schema_version: u32,
    pub catalog_migration_version: u32,
    pub created_at: DateTime<Utc>,
    pub estimated_bytes: u64,
    pub table_counts: Vec<TableCount>,
    pub collection_files: u64,
    pub includes_style_library: bool,
    pub includes_style_files: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDump {
    pub table: String,
    pub rows: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogBackupData {
    pub schema_version: u32,
    pub tables: Vec<TableDump>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEstimate {
    pub destination: String,
    pub estimated_bytes: u64,
    pub table_counts: Vec<TableCount>,
    pub collection_files: u64,
    pub includes_style_library: bool,
    pub includes_style_files: bool,
    pub inventory: &'static [TableInventory],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RestoreMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub bundle_path: String,
    pub manifest: BackupManifest,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub restored_rows: u64,
    pub restored_collection_files: u64,
    pub restored_style_files: u64,
    pub conflicts: u64,
    pub unmatched_assets: u64,
    pub collection_members: usize,
    pub unmatched_collection_members: usize,
}
