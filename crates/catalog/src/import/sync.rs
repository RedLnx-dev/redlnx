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

//! One-way lrcat → RedLnx delta planning, apply and undo.
//!
//! The `.lrcat` is always read through the shared snapshot reader. Plans are
//! persisted before review; apply rechecks both the source snapshot and local
//! canonical state so a dialog can never commit stale data.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;
use redlnx_common::types::DevelopSettings;
use redlnx_interop::lrcat::{LrcatImageRecord, LrcatSnapshot};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::Store;

use super::map::MappedImport;
use super::scope::{LrcatImportScope, apply_scope};
use super::sync_collections::{self, CollectionChange, CollectionUndo};
use super::sync_exif::{self, ExifChange, ExifSummary, ExifUndo};
use super::sync_iptc::{self, IptcChange, IptcSummary, IptcUndo};
use super::{bulk, flags, iptc, map, source};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncCategory {
    NewPhotos,
    Metadata,
    Collections,
    Develop,
    /// Camera EXIF + keywords. Unlike `Metadata` (rating/pick/label, canonical
    /// on the sidecar) this category writes the catalog index only — see
    /// `sync_exif`.
    Exif,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatMetadataState {
    pub rating: Option<i8>,
    pub pick_status: Option<i8>,
    pub label: Option<String>,
}

impl LrcatMetadataState {
    pub(super) fn from_image(image: &LrcatImageRecord) -> Self {
        Self {
            rating: image.rating.filter(|rating| *rating > 0),
            pick_status: image.pick_status.filter(|pick| *pick != 0),
            label: image
                .color_label
                .as_deref()
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_string),
        }
    }

    fn normalized(mut self) -> Self {
        self.rating = self.rating.filter(|rating| *rating > 0);
        self.pick_status = self.pick_status.filter(|pick| *pick != 0);
        self.label = self
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string);
        self
    }

    pub(super) fn encoded(&self) -> i32 {
        flags::encode(self.rating, self.pick_status, self.label.as_deref())
    }

    fn from_flags(value: i32) -> Self {
        let decoded = flags::decode(value);
        let label = match decoded.color_label {
            flags::COLOR_RED => Some("Red"),
            flags::COLOR_YELLOW => Some("Yellow"),
            flags::COLOR_GREEN => Some("Green"),
            flags::COLOR_BLUE => Some("Blue"),
            flags::COLOR_PURPLE => Some("Purple"),
            flags::COLOR_CUSTOM => Some("Custom"),
            _ => None,
        }
        .map(str::to_string);
        Self {
            rating: (decoded.rating > 0).then_some(decoded.rating as i8),
            pick_status: if decoded.reject {
                Some(-1)
            } else if decoded.pick {
                Some(1)
            } else {
                None
            },
            label,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncCounts {
    pub new_photos: usize,
    pub removed_photos: usize,
    pub metadata_changes: usize,
    pub collection_changes: usize,
    pub develop_changes: usize,
    pub exif_changes: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncConflict {
    pub id: String,
    pub asset_id: Option<Uuid>,
    pub path: Option<String>,
    pub category: SyncCategory,
    pub base: serde_json::Value,
    pub local: serde_json::Value,
    pub incoming: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncPlanSummary {
    pub run_id: Uuid,
    pub source_id: Uuid,
    pub source_label: String,
    pub counts: LrcatSyncCounts,
    pub removed_paths: Vec<String>,
    pub conflicts: Vec<LrcatSyncConflict>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncSelection {
    pub new_photos: bool,
    pub metadata: bool,
    pub collections: bool,
    pub develop: bool,
    #[serde(default)]
    pub exif: bool,
    #[serde(default, rename = "useLightroomConflicts")]
    pub use_lrcat_conflicts: Vec<String>,
    #[serde(default, rename = "useLightroomCategories")]
    pub use_lrcat_categories: Vec<SyncCategory>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncApplyReport {
    pub run_id: Uuid,
    pub new_photos: usize,
    pub metadata_applied: usize,
    pub develop_applied: usize,
    pub collections_applied: usize,
    pub exif_applied: usize,
    pub conflicts_kept: usize,
    /// Which photos kept their native value, per field (the EXIF category
    /// resolves per field), so each surviving difference is explained.
    pub exif_conflicts_kept: Vec<KeptExifConflict>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptExifConflict {
    pub path: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatSyncUndoReport {
    pub run_id: Uuid,
    pub restored_assets: usize,
    pub removed_new_photos: usize,
    pub restored_files: usize,
}

/// One finished sync run, for the recent-operations list.
#[derive(Debug, Clone)]
pub struct LrcatSyncRunSummary {
    pub run_id: Uuid,
    pub label: String,
    pub path: String,
    pub status: String,
    pub error: Option<String>,
    /// Photos the run changed or added; zero for a run that did not apply.
    pub photos: usize,
    pub ts: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct ValueDelta<T> {
    base: T,
    local: T,
    incoming: T,
    conflict: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct AssetChange {
    external_image_id: i64,
    external_global_id: String,
    asset_id: Uuid,
    variant_id: Uuid,
    path: String,
    observed_touch_seconds: Option<i64>,
    observed_touch_count: Option<i64>,
    metadata: Option<ValueDelta<LrcatMetadataState>>,
    develop: Option<ValueDelta<Option<serde_json::Value>>>,
    adopt_metadata: Option<LrcatMetadataState>,
    adopt_develop: bool,
    adopted_develop: Option<serde_json::Value>,
    invalid_xmp: bool,
    /// What an applied develop writes; absent on plans persisted before it.
    #[serde(default)]
    develop_merged: Option<MergedDevelop>,
    /// EXIF orientation, so a new sidecar carries the lrcat sensor frame.
    #[serde(default)]
    exif_orientation: Option<u16>,
}

/// The lrcat fields where only the lrcat side moved, RedLnx's where only RedLnx
/// did; a field both moved differently takes the lrcat value, written only
/// when the photographer picks the lrcat side for that conflict.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct MergedDevelop {
    value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PersistedSyncPlan {
    source_id: Uuid,
    source_label: String,
    source_path: String,
    snapshot_hash: String,
    scope: LrcatImportScope,
    counts: LrcatSyncCounts,
    removed_paths: Vec<String>,
    new_master_ids: Vec<String>,
    import_root_ids: Vec<String>,
    asset_changes: Vec<AssetChange>,
    collection_changes: Vec<CollectionChange>,
    /// Absent in plans persisted before the EXIF category existed; a draft from
    /// an older binary stays applicable, just without this category.
    #[serde(default)]
    exif_summary: ExifSummary,
    /// Absent in plans persisted before IPTC sync existed.
    #[serde(default)]
    iptc_summary: IptcSummary,
}

/// One file an apply overwrote. Stored in `lrcat_sync_file_backup`; runs from
/// before that table carry theirs in the run's jsonb, as hex or a byte array.
#[derive(Debug, Clone, serde::Deserialize)]
pub(super) struct FileBackup {
    path: String,
    existed: bool,
    #[serde(deserialize_with = "prior_bytes::deserialize")]
    prior: Option<Vec<u8>>,
    /// What the apply left there last, which tells it from an edit made since;
    /// `None` while it has written nothing.
    #[serde(skip)]
    left: Option<Contents>,
}

/// The hash of a file, `None` for one that is not there.
type Contents = Option<blake3::Hash>;

fn contents_of(path: &Path) -> std::io::Result<Contents> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(blake3::hash(&bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

mod prior_bytes {
    use serde::{Deserialize, Deserializer, de::Error};

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<u8>>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Hex(String),
            Array(Vec<u8>),
        }
        Option::<Stored>::deserialize(deserializer)?
            .map(|stored| match stored {
                Stored::Hex(text) => hex::decode(text).map_err(D::Error::custom),
                Stored::Array(bytes) => Ok(bytes),
            })
            .transpose()
    }
}

/// Every file an apply is about to overwrite, each read once.
#[derive(Default)]
pub(super) struct FileBackups {
    files: Vec<FileBackup>,
    /// The place of each in `files`.
    paths: HashMap<String, usize>,
}

impl FileBackups {
    /// Called after every write of a file backed up here.
    pub(super) fn wrote(&mut self, path: &Path) -> Result<()> {
        if let Some(index) = self.paths.get(&*path.to_string_lossy()) {
            self.files[*index].left = Some(contents_of(path)?);
        }
        Ok(())
    }

    /// The files the apply did write.
    fn written(&self) -> Vec<FileBackup> {
        self.files
            .iter()
            .filter(|backup| backup.left.is_some())
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct AssetUndo {
    external_image_id: i64,
    asset_id: Uuid,
    variant_id: Uuid,
    prior_flags: Option<i32>,
    prior_develop: Option<serde_json::Value>,
    prior_baseline_metadata: Option<serde_json::Value>,
    prior_baseline_develop: Option<serde_json::Value>,
    prior_baseline_develop_known: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct SyncUndoData {
    #[serde(default, skip_serializing)]
    files: Vec<FileBackup>,
    assets: Vec<AssetUndo>,
    new_asset_ids: Vec<Uuid>,
    collections: Vec<CollectionUndo>,
    #[serde(default)]
    exif: Vec<ExifUndo>,
    #[serde(default)]
    iptc: Vec<IptcUndo>,
}

#[derive(sqlx::FromRow)]
struct SyncRunRow {
    id: Uuid,
    label: String,
    normalized_path: String,
    status: String,
    error: Option<String>,
    photos: Option<i32>,
    ts: chrono::DateTime<chrono::Utc>,
}

#[derive(sqlx::FromRow)]
struct SourceRow {
    label: String,
    normalized_path: String,
}

/// Develop envelopes arrive as TEXT, not `jsonb`. One catalog holds one per
/// photo and a parsed `serde_json::Value` costs about twenty times its own
/// text: materializing 290k of them at once is tens of gigabytes for data that
/// is compared once and then dropped.
#[derive(sqlx::FromRow)]
struct AssetLinkRow {
    external_image_id: i64,
    external_global_id: Option<String>,
    asset_id: Uuid,
    variant_id: Option<Uuid>,
    baseline_metadata: Option<serde_json::Value>,
    baseline_develop: Option<String>,
    baseline_develop_known: bool,
    path: String,
    flags: Option<i32>,
    develop: Option<String>,
    variant_kind: Option<String>,
    observed_touch_seconds: Option<i64>,
}

/// A stored develop, read as the develop view reads it
/// ([`super::develop_fallback::constrain_imported_crop`]): otherwise every
/// imported photo would look moved in the lrcat catalog.
fn envelope(text: Option<&String>) -> Option<serde_json::Value> {
    let mut value: serde_json::Value = text.and_then(|text| serde_json::from_str(text).ok())?;
    if !super::develop_fallback::saved_in_redlnx(&value) {
        for pointer in [
            "/adjustments/transform/crop/constrain_to_image",
            "/adjustments/transform/constrain_crop",
        ] {
            if let Some(flag) = value.pointer_mut(pointer) {
                *flag = serde_json::Value::Bool(true);
            }
        }
    }
    Some(value)
}

struct LocalState {
    metadata: LrcatMetadataState,
    develop: Option<serde_json::Value>,
    invalid_xmp: bool,
}

impl Store {
    pub async fn prepare_lrcat_sync(&self, source_id: Uuid) -> Result<LrcatSyncPlanSummary> {
        let source_row = sqlx::query_as::<_, SourceRow>(
            "SELECT label, normalized_path FROM catalog_source WHERE id = $1",
        )
        .bind(source_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CatalogError::Invalid("Lightroom source not found".to_string()))?;
        // Without its collection links the plan would see every collection
        // as new and make it twice.
        self.relink_lost_source_collections(source_id).await?;
        let scope = load_scope(&self.pool, source_id).await?;
        let path = PathBuf::from(&source_row.normalized_path);
        let read_scope = scope.clone();
        let parse_pool = std::sync::Arc::new(super::parse_pool(self.parse_threads)?);
        let read_pool = std::sync::Arc::clone(&parse_pool);
        // The .lrcat read (blocking, on the parse pool) and the two Postgres
        // loads share nothing: they run together, not one after the other.
        let lrcat = tokio::task::spawn_blocking(move || {
            let snapshot = redlnx_interop::lrcat::load_catalog_snapshot(&path)
                .map_err(CatalogError::LrcatRead)?;
            let snapshot = apply_scope(snapshot, &read_scope)?;
            let hash = snapshot_hash(&snapshot);
            let frames = super::develop_bridge::frames_by_image(&snapshot.images);
            // Kept serialized: a `Value` tree costs ~20x its text (see
            // `AssetLinkRow`). Each photo's task inflates its own.
            let parsed: std::result::Result<Vec<_>, String> = read_pool.install(|| {
                snapshot
                    .develop_records
                    .par_iter()
                    .map(|record| {
                        let frame = frames.get(&record.image_id).copied().unwrap_or_default();
                        super::develop_bridge::lrcat_develop(&record.settings_blob, frame)
                            .map(|adjustments| {
                                (
                                    record.image_id,
                                    serde_json::json!({
                                        "schema": "lightroom-adjustments-v1",
                                        "adjustments": adjustments,
                                    })
                                    .to_string(),
                                )
                            })
                            .map_err(|error| format!("image {}: {error}", record.image_id))
                    })
                    .collect()
            });
            let develop_by_image = parsed
                .map_err(|error| CatalogError::LrcatRead(format!("develop parse failed: {error}")))?
                .into_iter()
                .collect::<HashMap<_, _>>();
            Ok::<_, CatalogError>((snapshot, develop_by_image, hash))
        });
        let ((snapshot, develop_by_image, snapshot_hash), links, existing_assets) = tokio::try_join!(
            async {
                lrcat
                    .await
                    .map_err(|error| CatalogError::LrcatRead(error.to_string()))
                    .and_then(|read| read)
            },
            load_asset_links(&self.pool, source_id),
            source::load_existing_asset_identities(&self.pool),
        )?;

        // Per-photo planning reads XMP sidecars and inflates develops: the parse
        // pool, off the async workers. Collections and EXIF only need the
        // snapshot and Postgres, so they run alongside it.
        let snapshot = std::sync::Arc::new(snapshot);
        let assets = {
            let snapshot = std::sync::Arc::clone(&snapshot);
            tokio::task::spawn_blocking(move || {
                parse_pool
                    .install(|| plan_assets(&snapshot, &links, &develop_by_image, &existing_assets))
            })
        };
        let (
            assets,
            (collection_changes, collection_conflicts),
            (exif_changes, exif_conflicts),
            (iptc_changes, iptc_conflicts, iptc_hash),
        ) = tokio::try_join!(
            async {
                assets
                    .await
                    .map_err(|error| CatalogError::LrcatRead(error.to_string()))
            },
            sync_collections::prepare(self, source_id, &snapshot),
            sync_exif::prepare(&self.pool, source_id, &snapshot),
            sync_iptc::prepare(
                &self.pool,
                source_id,
                Path::new(&source_row.normalized_path),
                &snapshot,
            ),
        )?;
        let AssetPlan {
            changes,
            mut conflicts,
            mut counts,
            new_master_ids,
            import_root_ids,
            removed_paths,
        } = assets;
        counts.collection_changes = collection_changes
            .iter()
            .filter(|change| !change.adopt_only)
            .count();
        counts.conflicts += collection_conflicts.len();
        conflicts.extend(collection_conflicts);
        let exif_summary = sync_exif::summarize(&exif_changes, &exif_conflicts);
        counts.exif_changes = exif_summary.changed;
        counts.conflicts += exif_conflicts.len();
        conflicts.extend(exif_conflicts);
        drop(exif_changes);
        let iptc_summary = sync_iptc::summarize(&iptc_changes, &iptc_conflicts, iptc_hash)?;
        counts.metadata_changes += iptc_summary.changed;
        counts.conflicts += iptc_conflicts.len();
        conflicts.extend(iptc_conflicts);
        drop(iptc_changes);

        let run_id = Uuid::now_v7();
        let persisted = PersistedSyncPlan {
            source_id,
            source_label: source_row.label.clone(),
            source_path: source_row.normalized_path,
            snapshot_hash: snapshot_hash.clone(),
            scope,
            counts: counts.clone(),
            removed_paths: removed_paths.clone(),
            new_master_ids,
            import_root_ids: import_root_ids.into_iter().collect(),
            asset_changes: changes,
            collection_changes,
            exif_summary,
            iptc_summary,
        };
        sqlx::query(
            "INSERT INTO lrcat_sync_run \
             (id, source_id, status, source_snapshot_hash, plan) \
             VALUES ($1, $2, 'draft', $3, $4)",
        )
        .bind(run_id)
        .bind(source_id)
        .bind(&snapshot_hash)
        // Encoded straight to text: a `Value` copy of the plan would double it.
        .bind(sqlx::types::Json(&persisted))
        .execute(&self.pool)
        .await?;

        Ok(LrcatSyncPlanSummary {
            run_id,
            source_id,
            source_label: source_row.label,
            counts,
            removed_paths,
            conflicts,
        })
    }

    /// `cancel` is polled between phases and photos. A cancelled apply unwinds
    /// like a failed one: the transaction drops and written sidecars are
    /// restored, so the catalog is never left half-synced.
    pub async fn apply_lrcat_sync(
        &self,
        run_id: Uuid,
        selection: &LrcatSyncSelection,
        cancel: &AtomicBool,
    ) -> Result<LrcatSyncApplyReport> {
        let cancelled = || {
            if cancel.load(Ordering::Relaxed) {
                Err(CatalogError::Invalid(
                    "Lightroom sync cancelled".to_string(),
                ))
            } else {
                Ok(())
            }
        };
        let plan = load_draft_plan(&self.pool, run_id).await?;
        if let Err(error) = cancelled() {
            close_run(&self.pool, run_id, "cancelled", &error).await?;
            return Err(error);
        }
        let source_path = PathBuf::from(&plan.source_path);
        let scope = plan.scope.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            let snapshot = redlnx_interop::lrcat::load_catalog_snapshot(&source_path)
                .map_err(CatalogError::LrcatRead)?;
            apply_scope(snapshot, &scope)
        })
        .await
        .map_err(|error| CatalogError::LrcatRead(error.to_string()))??;
        if snapshot_hash(&snapshot) != plan.snapshot_hash {
            let error = CatalogError::Invalid(
                "Lightroom changed after the sync review; prepare the sync again".to_string(),
            );
            close_run(&self.pool, run_id, "stale", &error).await?;
            return Err(error);
        }

        let (exif_changes, iptc_changes) =
            match ensure_local_plan_is_fresh(&self.pool, &plan, selection, &snapshot).await {
                Ok(changes) => changes,
                Err(error) => {
                    close_run(&self.pool, run_id, "stale", &error).await?;
                    return Err(error);
                }
            };
        claim_run(&self.pool, run_id).await?;

        let mut backups = FileBackups::default();
        let outcome = async {
            let mut undo_assets = Vec::new();
            let mut report = LrcatSyncApplyReport {
                run_id,
                ..Default::default()
            };
            let mapped = if selection.new_photos && !plan.import_root_ids.is_empty() {
                Some(
                    map_new_photos(
                        &self.pool,
                        &snapshot,
                        &plan.import_root_ids,
                        self.parse_threads,
                    )
                    .await?,
                )
            } else {
                None
            };
            let iptc_rows = match &mapped {
                Some((mapped, _)) => iptc::of_mapped(Path::new(&plan.source_path), mapped).await?,
                None => Vec::new(),
            };
            // Sidecars are written before the transaction opens, so the file I/O
            // does not hold user-edited rows locked; a later failure restores them.
            for change in &plan.asset_changes {
                cancelled()?;
                if let Some(incoming) = applied_metadata(selection, change) {
                    backup_once(&mut backups, &change.path)?;
                    let sidecar = write_metadata(&change.path, incoming)?;
                    backups.wrote(&sidecar)?;
                }
                if let Some(written) = applied_develop(selection, change) {
                    backup_once(&mut backups, &change.path)?;
                    let sidecar = write_develop(&change.path, written, change.exif_orientation)?;
                    backups.wrote(&sidecar)?;
                }
            }
            let mut iptc_decisions = sync_iptc::decide(&iptc_changes, selection);
            sync_iptc::write_sidecars(&mut iptc_decisions, &mut backups, cancel)?;
            let mut tx = self.pool.begin().await?;

            let new_asset_ids = if let Some((mapped, preexisting_asset_ids)) = mapped {
                let ids = mapped_new_master_ids(
                    &mapped,
                    &snapshot,
                    &plan.new_master_ids,
                    &preexisting_asset_ids,
                );
                insert_mapped_sync(&mut tx, plan.source_id, &mapped, selection).await?;
                bulk::insert_iptc(&mut tx, &iptc_rows).await?;
                let master_ids = iptc::master_external_ids(&mapped);
                bulk::seed_iptc_baselines(&mut tx, plan.source_id, &master_ids, &iptc_rows).await?;
                if let Some(min_id) = master_ids.iter().copied().min() {
                    sqlx::query(
                        "UPDATE catalog_source \
                         SET iptc_xmp_done = false, \
                             iptc_xmp_cursor = LEAST(iptc_xmp_cursor, $2) \
                         WHERE id = $1",
                    )
                    .bind(plan.source_id)
                    .bind(min_id.saturating_sub(1))
                    .execute(&mut *tx)
                    .await?;
                }
                report.new_photos = ids.len();
                ids
            } else {
                Vec::new()
            };

            for change in &plan.asset_changes {
                cancelled()?;
                let prior = load_asset_undo(&mut tx, plan.source_id, change).await?;
                let mut touched = change.adopt_metadata.is_some() || change.adopt_develop;
                if let Some(metadata) = &change.metadata
                    && selection.metadata
                {
                    if let Some(incoming) = applied_metadata(selection, change) {
                        upsert_flags(&mut tx, change.asset_id, incoming.encoded()).await?;
                        report.metadata_applied += 1;
                    } else {
                        report.conflicts_kept += 1;
                    }
                    update_metadata_baseline(&mut tx, plan.source_id, change, &metadata.incoming)
                        .await?;
                    touched = true;
                } else if let Some(metadata) = &change.adopt_metadata {
                    update_metadata_baseline(&mut tx, plan.source_id, change, metadata).await?;
                }

                if let Some(develop) = &change.develop
                    && selection.develop
                {
                    if let Some(written) = applied_develop(selection, change) {
                        upsert_develop(&mut tx, change.variant_id, written).await?;
                        report.develop_applied += 1;
                    } else {
                        report.conflicts_kept += 1;
                    }
                    update_develop_baseline(
                        &mut tx,
                        plan.source_id,
                        change,
                        develop.incoming.as_ref(),
                    )
                    .await?;
                    touched = true;
                } else if change.adopt_develop {
                    update_develop_baseline(
                        &mut tx,
                        plan.source_id,
                        change,
                        change.adopted_develop.as_ref(),
                    )
                    .await?;
                }
                if touched {
                    undo_assets.push(prior);
                }
            }

            cancelled()?;
            let (collections_applied, collection_conflicts_kept, collection_undo) =
                sync_collections::apply(
                    self,
                    &mut tx,
                    plan.source_id,
                    &plan.collection_changes,
                    selection,
                    &mut backups,
                )
                .await?;
            report.collections_applied = collections_applied;
            report.conflicts_kept += collection_conflicts_kept;

            cancelled()?;
            let iptc = sync_iptc::apply_db(&mut tx, plan.source_id, &iptc_decisions).await?;
            report.metadata_applied += iptc.applied;
            report.conflicts_kept += iptc.kept;
            let iptc_undo = iptc.undo;

            cancelled()?;
            let exif = sync_exif::apply(&mut tx, plan.source_id, &exif_changes, selection).await?;
            report.exif_applied = exif.applied;
            report.conflicts_kept += exif.kept.len();
            report.exif_conflicts_kept = exif.kept;
            let exif_undo = exif.undo;

            sqlx::query(
                "UPDATE catalog_source SET last_scanned_ts = now(), last_synced_ts = now(), \
                 updated_ts = now() WHERE id = $1",
            )
            .bind(plan.source_id)
            .execute(&mut *tx)
            .await?;

            cancelled()?;
            let undo = SyncUndoData {
                files: Vec::new(),
                assets: undo_assets,
                new_asset_ids,
                collections: collection_undo,
                exif: exif_undo,
                iptc: iptc_undo,
            };
            insert_file_backups(&mut tx, run_id, &backups.written()).await?;
            sqlx::query(
                "UPDATE lrcat_sync_run SET status = 'applied', applied_ts = now(), result = $2 \
                 WHERE id = $1 AND status = 'prepared'",
            )
            .bind(run_id)
            .bind(sqlx::types::Json(&undo))
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(report)
        }
        .await;
        match outcome {
            Ok(report) => Ok(report),
            Err(error) => {
                if matches!(&error, CatalogError::Io(io) if redlnx_common::canonical_io::was_published(io))
                {
                    let error = CatalogError::Invalid(format!(
                        "{error}; sidecars retained, catalog index requires reconciliation"
                    ));
                    let _ = close_run(&self.pool, run_id, "failed", &error).await;
                    return Err(error);
                }
                let status = if cancelled().is_err() {
                    "cancelled"
                } else {
                    "failed"
                };
                let error = match restore_files(&backups.written()) {
                    Ok(()) => error,
                    Err(restore_error) => CatalogError::Invalid(format!(
                        "{error}; files not rolled back: {restore_error}"
                    )),
                };
                let _ = close_run(&self.pool, run_id, status, &error).await;
                Err(error)
            }
        }
    }

    pub async fn undo_last_lrcat_sync(&self, source_id: Uuid) -> Result<LrcatSyncUndoReport> {
        let no_run =
            || CatalogError::Invalid("there is no applied Lightroom sync to undo".to_string());
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, result::text FROM lrcat_sync_run \
             WHERE source_id = $1 AND status = 'applied' \
             ORDER BY applied_ts DESC LIMIT 1",
        )
        .bind(source_id)
        .fetch_optional(&self.pool)
        .await?;
        let (run_id, text) = row.ok_or_else(no_run)?;
        let mut undo: SyncUndoData = serde_json::from_str(&text)?;

        let mut tx = self.pool.begin().await?;
        // The claim row-locks the run: a concurrent undo waits here, then finds
        // it no longer applied and restores nothing.
        let claimed = sqlx::query(
            "UPDATE lrcat_sync_run SET status = 'undone', undone_ts = now() \
             WHERE id = $1 AND status = 'applied'",
        )
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        if claimed.rows_affected() != 1 {
            return Err(no_run());
        }
        let stored: Vec<(String, Option<Vec<u8>>)> = sqlx::query_as(
            "DELETE FROM lrcat_sync_file_backup WHERE run_id = $1 RETURNING path, prior",
        )
        .bind(run_id)
        .fetch_all(&mut *tx)
        .await?;
        undo.files
            .extend(stored.into_iter().map(|(path, prior)| FileBackup {
                path,
                existed: prior.is_some(),
                prior,
                left: None,
            }));
        for asset in &undo.assets {
            restore_optional_flags(&mut tx, asset.asset_id, asset.prior_flags).await?;
            restore_optional_develop(&mut tx, asset.variant_id, asset.prior_develop.as_ref())
                .await?;
            sqlx::query(
                "UPDATE catalog_asset_source SET baseline_metadata = $3, baseline_develop = $4, \
                 baseline_develop_known = $5 \
                 WHERE source_id = $1 AND external_image_id = $2",
            )
            .bind(source_id)
            .bind(asset.external_image_id)
            .bind(&asset.prior_baseline_metadata)
            .bind(&asset.prior_baseline_develop)
            .bind(asset.prior_baseline_develop_known)
            .execute(&mut *tx)
            .await?;
        }
        sync_collections::restore(&mut tx, source_id, &undo.collections).await?;
        sync_exif::restore(&mut tx, source_id, &undo.exif).await?;
        sync_iptc::restore(&mut tx, source_id, &undo.iptc).await?;
        if !undo.new_asset_ids.is_empty() {
            sqlx::query("DELETE FROM asset WHERE id = ANY($1)")
                .bind(&undo.new_asset_ids)
                .execute(&mut *tx)
                .await?;
        }
        // Files last, before the commit: a failure up to here leaves the run
        // applied with its files untouched, and one past here leaves it
        // applied with files already restored, which a retry rewrites as is.
        // The run is never marked undone over unrestored files.
        restore_files(&undo.files)?;
        tx.commit().await?;
        let restored_base_assets: HashSet<Uuid> =
            undo.assets.iter().map(|asset| asset.asset_id).collect();
        let extra_iptc_assets = undo
            .iptc
            .iter()
            .filter(|entry| entry.touched && !restored_base_assets.contains(&entry.asset_id))
            .count();
        Ok(LrcatSyncUndoReport {
            run_id,
            restored_assets: undo.assets.len() + extra_iptc_assets,
            removed_new_photos: undo.new_asset_ids.len(),
            restored_files: undo.files.len(),
        })
    }

    /// Sync runs that reached an outcome, newest first. Drafts and in-flight
    /// runs are left out: they have nothing to report yet.
    pub async fn recent_lrcat_sync_runs(&self, limit: i64) -> Result<Vec<LrcatSyncRunSummary>> {
        let rows: Vec<SyncRunRow> = sqlx::query_as(
            "SELECT r.id, s.label, s.normalized_path, r.status, r.error, \
                    jsonb_array_length(r.result->'assets') \
                      + jsonb_array_length(r.result->'new_asset_ids') AS photos, \
                    COALESCE(r.undone_ts, r.applied_ts, r.created_ts) AS ts \
             FROM lrcat_sync_run r JOIN catalog_source s ON s.id = r.source_id \
             WHERE r.status IN ('applied', 'undone', 'failed', 'cancelled', 'stale') \
             ORDER BY ts DESC \
             LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| LrcatSyncRunSummary {
                run_id: row.id,
                label: row.label,
                path: row.normalized_path,
                status: row.status,
                error: row.error,
                photos: row.photos.unwrap_or_default().max(0) as usize,
                ts: row.ts,
            })
            .collect())
    }
}

/// The per-photo half of a sync plan, and every link it did not see.
struct AssetPlan {
    changes: Vec<AssetChange>,
    conflicts: Vec<LrcatSyncConflict>,
    counts: LrcatSyncCounts,
    new_master_ids: Vec<String>,
    import_root_ids: HashSet<String>,
    removed_paths: Vec<String>,
}

enum ImagePlan {
    Unlinked {
        root: String,
        new_master: Option<String>,
    },
    Linked {
        link_index: usize,
        change: Option<Box<(AssetChange, Vec<LrcatSyncConflict>)>>,
    },
}

/// Plans every photo in parallel, in the caller's pool. A photo's develops are
/// inflated, compared and dropped inside its own task: only what the plan keeps
/// is collected (see `AssetLinkRow`). The output keeps the snapshot's order.
fn plan_assets(
    snapshot: &LrcatSnapshot,
    links: &[AssetLinkRow],
    develop_by_image: &HashMap<i64, String>,
    existing_assets: &HashMap<String, map::ExistingAssetIdentity>,
) -> AssetPlan {
    let mut by_global = HashMap::new();
    let mut by_local = HashMap::new();
    for (index, link) in links.iter().enumerate() {
        if let Some(global) = &link.external_global_id {
            by_global.insert(global.as_str(), index);
        }
        by_local.insert(link.external_image_id, index);
    }
    let image_by_local: HashMap<i64, &LrcatImageRecord> = snapshot
        .images
        .iter()
        .map(|image| (image.image_id, image))
        .collect();

    let planned: Vec<ImagePlan> = snapshot
        .images
        .par_iter()
        .map(|image| {
            let link_index = by_global
                .get(image.external_id.as_str())
                .copied()
                .or_else(|| by_local.get(&image.image_id).copied());
            match link_index {
                Some(link_index) => ImagePlan::Linked {
                    link_index,
                    change: plan_linked(image, &links[link_index], develop_by_image).map(Box::new),
                },
                None => {
                    let master = image
                        .master_image
                        .and_then(|id| image_by_local.get(&id).copied())
                        .unwrap_or(image);
                    let master_already_exists = master.raw_path.as_deref().is_some_and(|path| {
                        existing_assets.contains_key(&map::media_path_key(path))
                    });
                    ImagePlan::Unlinked {
                        root: master.external_id.clone(),
                        new_master: (image.master_image.is_none() && !master_already_exists)
                            .then(|| image.external_id.clone()),
                    }
                }
            }
        })
        .collect();

    let mut seen_link_indices = HashSet::new();
    let mut plan = AssetPlan {
        changes: Vec::new(),
        conflicts: Vec::new(),
        counts: LrcatSyncCounts::default(),
        new_master_ids: Vec::new(),
        import_root_ids: HashSet::new(),
        removed_paths: Vec::new(),
    };
    for planned in planned {
        match planned {
            ImagePlan::Unlinked { root, new_master } => {
                plan.import_root_ids.insert(root);
                plan.new_master_ids.extend(new_master);
            }
            ImagePlan::Linked { link_index, change } => {
                seen_link_indices.insert(link_index);
                if let Some(planned) = change {
                    let (change, conflicts) = *planned;
                    plan.counts.metadata_changes += usize::from(change.metadata.is_some());
                    plan.counts.develop_changes += usize::from(change.develop.is_some());
                    plan.counts.conflicts += conflicts.len();
                    plan.conflicts.extend(conflicts);
                    plan.changes.push(change);
                }
            }
        }
    }
    // The persisted, reviewed plan must be deterministic and the link query is
    // unordered, so this list sorts itself.
    plan.removed_paths = links
        .iter()
        .enumerate()
        .filter(|(index, link)| {
            !seen_link_indices.contains(index) && link.variant_kind.as_deref() == Some("master")
        })
        .map(|(_, link)| link.path.clone())
        .collect();
    plan.removed_paths.sort();
    plan.counts.new_photos = plan.new_master_ids.len();
    plan.counts.removed_photos = plan.removed_paths.len();
    plan
}

/// One linked photo's change and its conflicts, or `None` when the sync has
/// nothing to do for it.
fn plan_linked(
    image: &LrcatImageRecord,
    link: &AssetLinkRow,
    develop_by_image: &HashMap<i64, String>,
) -> Option<(AssetChange, Vec<LrcatSyncConflict>)> {
    let variant_id = link.variant_id?;
    let incoming_metadata = LrcatMetadataState::from_image(image);
    let incoming_develop = nonempty_develop(
        develop_by_image
            .get(&image.image_id)
            .and_then(|envelope| serde_json::from_str(envelope).ok()),
    );
    let base_metadata = link
        .baseline_metadata
        .clone()
        .and_then(|value| serde_json::from_value(value).ok())
        .map(LrcatMetadataState::normalized);
    // The local read opens the XMP sidecar only to detect conflicts, so it
    // runs only where the lrcat value moved since the last sync
    // (`value_delta` is `None` otherwise): avoids one file read per photo.
    let base_develop = link
        .baseline_develop_known
        .then(|| normalized_develop(envelope(link.baseline_develop.as_ref())))
        .flatten();
    let metadata_moved = image.master_image.is_none()
        && base_metadata
            .as_ref()
            .is_some_and(|base| *base != incoming_metadata);
    let develop_moved = link.baseline_develop_known && base_develop != incoming_develop;
    let develop_reset = link.baseline_develop_known
        && !develop_moved
        && owned_fields_differ(
            canonical_develop(envelope(link.develop.as_ref())).as_ref(),
            incoming_develop.as_ref(),
        );
    let develop_synced = develop_moved || develop_reset;
    let local =
        (metadata_moved || develop_synced).then(|| read_local_state(link, base_metadata.as_ref()));
    let invalid_xmp = local.as_ref().is_some_and(|local| local.invalid_xmp);
    let metadata = metadata_moved
        .then(|| base_metadata.as_ref().zip(local.as_ref()))
        .flatten()
        .and_then(|(base, local)| {
            value_delta(
                base.clone(),
                local.metadata.clone(),
                incoming_metadata.clone(),
                local.invalid_xmp,
            )
        });
    let merge = develop_synced
        .then_some(local.as_ref())
        .flatten()
        .map(|local| {
            merge_develop(
                base_develop.as_ref(),
                local.develop.as_ref(),
                incoming_develop.as_ref(),
            )
        });
    let develop = develop_synced
        .then_some(local.as_ref())
        .flatten()
        .and_then(|local| {
            let unreadable = local.invalid_xmp && link.variant_kind.as_deref() == Some("master");
            let delta = value_delta(
                base_develop.clone(),
                local.develop.clone(),
                incoming_develop.clone(),
                unreadable,
            );
            let reset = (develop_reset
                && owned_fields_differ(local.develop.as_ref(), incoming_develop.as_ref()))
            .then(|| ValueDelta {
                base: base_develop.clone(),
                local: local.develop.clone(),
                incoming: incoming_develop.clone(),
                conflict: unreadable,
            });
            delta.or(reset).map(|mut delta| {
                // Whole envelopes differ as soon as either side touched
                // anything; only a field both moved differently conflicts.
                delta.conflict = unreadable || merge.as_ref().is_none_or(|merge| merge.conflict);
                delta
            })
        });
    let develop_merged = merge.and_then(|merge| merge.merged);

    let adopt_metadata =
        (image.master_image.is_none() && base_metadata.is_none()).then_some(incoming_metadata);
    let adopt_develop = !link.baseline_develop_known;
    let adopted_develop = adopt_develop.then_some(incoming_develop).flatten();
    if metadata.is_none()
        && develop.is_none()
        && adopt_metadata.is_none()
        && !adopt_develop
        && link.external_global_id.is_some()
    {
        return None;
    }

    let mut conflicts = Vec::new();
    if let Some(delta) = metadata.as_ref().filter(|delta| delta.conflict) {
        conflicts.push(conflict_for(image, link, SyncCategory::Metadata, delta));
    }
    if let Some(delta) = develop.as_ref().filter(|delta| delta.conflict) {
        conflicts.push(conflict_for(image, link, SyncCategory::Develop, delta));
    }
    let change = AssetChange {
        external_image_id: image.image_id,
        external_global_id: image.external_id.clone(),
        asset_id: link.asset_id,
        variant_id,
        path: link.path.clone(),
        observed_touch_seconds: image.touch_time_unix_seconds,
        observed_touch_count: image.touch_count,
        metadata,
        develop,
        adopt_metadata,
        adopt_develop,
        adopted_develop,
        invalid_xmp,
        develop_merged,
        exif_orientation: image
            .orientation
            .as_deref()
            .and_then(redlnx_interop::lrcat::orientation_exif_from_lr_code)
            .map(|orientation| orientation as u16),
    };
    Some((change, conflicts))
}

fn value_delta<T: Clone + PartialEq>(
    base: T,
    local: T,
    incoming: T,
    force_conflict: bool,
) -> Option<ValueDelta<T>> {
    (incoming != base).then(|| ValueDelta {
        conflict: force_conflict || (local != base && local != incoming),
        base,
        local,
        incoming,
    })
}

fn conflict_for<T: serde::Serialize>(
    image: &LrcatImageRecord,
    link: &AssetLinkRow,
    category: SyncCategory,
    delta: &ValueDelta<T>,
) -> LrcatSyncConflict {
    LrcatSyncConflict {
        id: conflict_id(&image.external_id, category),
        asset_id: Some(link.asset_id),
        path: Some(link.path.clone()),
        category,
        base: serde_json::to_value(&delta.base).unwrap_or(serde_json::Value::Null),
        local: serde_json::to_value(&delta.local).unwrap_or(serde_json::Value::Null),
        incoming: serde_json::to_value(&delta.incoming).unwrap_or(serde_json::Value::Null),
    }
}

fn conflict_id(external_global_id: &str, category: SyncCategory) -> String {
    let category = match category {
        SyncCategory::NewPhotos => "new_photos",
        SyncCategory::Metadata => "metadata",
        SyncCategory::Collections => "collections",
        SyncCategory::Develop => "develop",
        SyncCategory::Exif => "exif",
    };
    format!("asset:{external_global_id}:{category}")
}

fn conflict_selected(
    selection: &LrcatSyncSelection,
    change: &AssetChange,
    category: SyncCategory,
) -> bool {
    selection.use_lrcat_categories.contains(&category)
        || selection
            .use_lrcat_conflicts
            .iter()
            .any(|id| id == &conflict_id(&change.external_global_id, category))
}

/// The metadata an apply writes for `change`; `None` when the category is off,
/// nothing moved, or the photographer kept RedLnx's side of the conflict.
fn applied_metadata<'a>(
    selection: &LrcatSyncSelection,
    change: &'a AssetChange,
) -> Option<&'a LrcatMetadataState> {
    change
        .metadata
        .as_ref()
        .filter(|delta| {
            selection.metadata
                && (!delta.conflict || conflict_selected(selection, change, SyncCategory::Metadata))
        })
        .map(|delta| &delta.incoming)
}

/// The develop an apply writes for `change`, under the same rule as
/// `applied_metadata`.
fn applied_develop<'a>(
    selection: &LrcatSyncSelection,
    change: &'a AssetChange,
) -> Option<Option<&'a serde_json::Value>> {
    change
        .develop
        .as_ref()
        .filter(|delta| {
            selection.develop
                && (!delta.conflict || conflict_selected(selection, change, SyncCategory::Develop))
        })
        .map(|delta| {
            change
                .develop_merged
                .as_ref()
                .map_or(delta.incoming.as_ref(), |merged| merged.value.as_ref())
        })
}

pub(super) async fn load_scope(pool: &sqlx::PgPool, source_id: Uuid) -> Result<LrcatImportScope> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT scope_kind, external_id FROM catalog_source_scope \
         WHERE source_id = $1 ORDER BY scope_kind, external_id",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    let mut scope = LrcatImportScope::default();
    for (kind, id) in rows {
        match kind.as_str() {
            "folder" => scope.folder_ids.push(id),
            "collection" => scope.collection_ids.push(id.parse().map_err(|_| {
                CatalogError::Invalid(format!("invalid stored Lightroom collection id: {id}"))
            })?),
            _ => {}
        }
    }
    Ok(scope)
}

/// Every link of a source, deliberately unordered: callers index the rows by
/// HashMap and `removed_paths` sorts itself. An ORDER BY would sort ~1 GB of
/// detoasted develop text and spill to disk.
async fn load_asset_links(pool: &sqlx::PgPool, source_id: Uuid) -> Result<Vec<AssetLinkRow>> {
    Ok(sqlx::query_as::<_, AssetLinkRow>(
        "SELECT cas.external_image_id, cas.external_global_id, cas.asset_id, cas.variant_id, \
                cas.baseline_metadata, cas.baseline_develop::text, cas.baseline_develop_known, \
                f.path, rf.flags, d.adjustments::text AS develop, \
                v.kind AS variant_kind, cas.observed_touch_seconds \
         FROM catalog_asset_source cas \
         JOIN asset a ON a.id = cas.asset_id \
         JOIN file f ON f.id = COALESCE(a.primary_file_id, \
             (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
         LEFT JOIN ratings_flags rf ON rf.asset_id = cas.asset_id \
         LEFT JOIN variant v ON v.id = cas.variant_id \
         LEFT JOIN develop d ON d.variant_id = cas.variant_id \
         WHERE cas.source_id = $1",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?)
}

fn read_local_state(link: &AssetLinkRow, base: Option<&LrcatMetadataState>) -> LocalState {
    let fallback_metadata = base
        .filter(|base| Some(base.encoded()) == link.flags)
        .cloned()
        .unwrap_or_else(|| LrcatMetadataState::from_flags(link.flags.unwrap_or_default()));
    if link.variant_kind.as_deref() != Some("master") {
        return LocalState {
            metadata: fallback_metadata,
            develop: normalized_develop(envelope(link.develop.as_ref())),
            invalid_xmp: false,
        };
    }
    let xmp_path = redlnx_xmp::resolve_sidecar_path(Path::new(&link.path));
    // A sidecar the store's develop outranks is not what RedLnx shows.
    let outranked = || {
        link.develop.is_some()
            && std::fs::read_to_string(&xmp_path).is_ok_and(|content| {
                redlnx_xmp::foreign_sidecar_yields(&content, link.observed_touch_seconds)
            })
    };
    if !xmp_path.exists() || outranked() {
        return LocalState {
            metadata: fallback_metadata,
            develop: normalized_develop(envelope(link.develop.as_ref())),
            invalid_xmp: false,
        };
    }
    match redlnx_xmp::xmp_parser::parse_xmp_with_metadata(&xmp_path) {
        Ok((mut adjustments, metadata)) => {
            if let Some(stored) = envelope(link.develop.as_ref())
                .and_then(|value| value.get("adjustments").cloned())
                .and_then(|value| serde_json::from_value::<DevelopSettings>(value).ok())
            {
                super::develop_fallback::settle_foreign_colour(&mut adjustments, &stored);
            }
            LocalState {
                metadata: LrcatMetadataState {
                    rating: metadata.rating,
                    pick_status: metadata.pick_status,
                    label: metadata.label,
                }
                .normalized(),
                develop: normalized_develop(Some(serde_json::json!({
                    "schema": "lightroom-adjustments-v1",
                    "adjustments": adjustments,
                }))),
                invalid_xmp: false,
            }
        }
        Err(_) => LocalState {
            metadata: fallback_metadata,
            develop: normalized_develop(envelope(link.develop.as_ref())),
            invalid_xmp: true,
        },
    }
}

struct DevelopMerge {
    merged: Option<MergedDevelop>,
    conflict: bool,
}

fn develop_fields(
    value: Option<&serde_json::Value>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    match value {
        Some(value) => value.get("adjustments")?.as_object().cloned(),
        None => serde_json::to_value(DevelopSettings::default())
            .ok()?
            .as_object()
            .cloned(),
    }
}

/// Fields a sync always takes from the lrcat catalog, without a conflict.
const LRCAT_OWNED_FIELDS: [&str; 3] = [
    "output_sharpening",
    "camera_profile",
    "camera_profile_source",
];

fn owned_fields_differ(
    local: Option<&serde_json::Value>,
    incoming: Option<&serde_json::Value>,
) -> bool {
    match (develop_fields(local), develop_fields(incoming)) {
        (Some(local), Some(incoming)) => LRCAT_OWNED_FIELDS
            .iter()
            .any(|key| local.get(*key) != incoming.get(*key)),
        _ => false,
    }
}

/// Three-way merge of develops by top-level field, so a parser that learns a
/// new lrcat feature (spots, brushes, sensor-frame crop) reaches photos the
/// photographer has since edited in RedLnx without undoing those edits.
fn merge_develop(
    base: Option<&serde_json::Value>,
    local: Option<&serde_json::Value>,
    incoming: Option<&serde_json::Value>,
) -> DevelopMerge {
    let (Some(base), Some(local), Some(incoming)) = (
        develop_fields(base),
        develop_fields(local),
        develop_fields(incoming),
    ) else {
        return DevelopMerge {
            merged: None,
            conflict: true,
        };
    };
    let mut merged = local.clone();
    let mut conflict = false;
    for (key, theirs) in &incoming {
        if LRCAT_OWNED_FIELDS.contains(&key.as_str()) {
            merged.insert(key.clone(), theirs.clone());
            continue;
        }
        let before = base.get(key);
        if before == Some(theirs) {
            continue;
        }
        let mine = local.get(key);
        conflict |= mine != before && mine != Some(theirs);
        merged.insert(key.clone(), theirs.clone());
    }
    let merged = serde_json::Value::Object(merged);
    if serde_json::from_value::<DevelopSettings>(merged.clone()).is_err() {
        return DevelopMerge {
            merged: None,
            conflict: true,
        };
    }
    DevelopMerge {
        merged: Some(MergedDevelop {
            value: normalized_develop(Some(serde_json::json!({
                "schema": "lightroom-adjustments-v1",
                "adjustments": merged,
            }))),
        }),
        conflict,
    }
}

/// A develop in today's shape. One stored by an older RedLnx carries fields
/// added, removed or renamed since; compared raw, every photo would look moved
/// in the lrcat catalog and the sync would open 290k sidecars to look for conflicts.
fn canonical_develop(value: Option<serde_json::Value>) -> Option<serde_json::Value> {
    value.map(|mut value| {
        let canonical = value
            .get("adjustments")
            .cloned()
            .and_then(|adjustments| serde_json::from_value::<DevelopSettings>(adjustments).ok())
            .and_then(|parsed| serde_json::to_value(parsed).ok());
        if let Some(canonical) = canonical {
            value["adjustments"] = canonical;
        }
        value
    })
}

/// A stored develop in today's shape, or `None` when it adjusts nothing.
fn normalized_develop(value: Option<serde_json::Value>) -> Option<serde_json::Value> {
    nonempty_develop(canonical_develop(value))
}

/// `None` for a develop that adjusts nothing. The incoming lrcat develop is
/// parsed into today's shape already and needs no canonical pass.
fn nonempty_develop(value: Option<serde_json::Value>) -> Option<serde_json::Value> {
    value.filter(|value| {
        value
            .get("adjustments")
            .cloned()
            .and_then(|adjustments| serde_json::from_value::<DevelopSettings>(adjustments).ok())
            != Some(DevelopSettings::default())
    })
}

fn snapshot_hash(snapshot: &LrcatSnapshot) -> String {
    fn field(hasher: &mut Sha256, value: impl AsRef<[u8]>) {
        let bytes = value.as_ref();
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let mut hasher = Sha256::new();
    for image in &snapshot.images {
        field(&mut hasher, &image.external_id);
        field(&mut hasher, image.image_id.to_le_bytes());
        field(
            &mut hasher,
            image.master_image.unwrap_or_default().to_le_bytes(),
        );
        field(&mut hasher, image.raw_path.as_deref().unwrap_or_default());
        field(&mut hasher, image.rating.unwrap_or_default().to_le_bytes());
        field(
            &mut hasher,
            image.pick_status.unwrap_or_default().to_le_bytes(),
        );
        field(
            &mut hasher,
            image.color_label.as_deref().unwrap_or_default(),
        );
        field(
            &mut hasher,
            image
                .touch_time_unix_seconds
                .unwrap_or_default()
                .to_le_bytes(),
        );
        field(
            &mut hasher,
            image.touch_count.unwrap_or_default().to_le_bytes(),
        );
    }
    for develop in &snapshot.develop_records {
        field(&mut hasher, develop.image_id.to_le_bytes());
        field(&mut hasher, &develop.settings_blob);
    }
    for (id, parent, name) in &snapshot.collection_tree.collections {
        field(&mut hasher, id.to_le_bytes());
        field(&mut hasher, parent.unwrap_or_default().to_le_bytes());
        field(&mut hasher, name);
    }
    for (collection, image) in &snapshot.collection_tree.memberships {
        field(&mut hasher, collection.to_le_bytes());
        field(&mut hasher, image.to_le_bytes());
    }
    hex::encode(hasher.finalize())
}

async fn load_draft_plan(pool: &sqlx::PgPool, run_id: Uuid) -> Result<PersistedSyncPlan> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT plan::text FROM lrcat_sync_run WHERE id = $1 AND status = 'draft'")
            .bind(run_id)
            .fetch_optional(pool)
            .await?;
    let (text,) = row.ok_or_else(|| {
        CatalogError::Invalid("Lightroom sync plan is missing or no longer draft".to_string())
    })?;
    Ok(serde_json::from_str(&text)?)
}

async fn close_run(
    pool: &sqlx::PgPool,
    run_id: Uuid,
    status: &str,
    error: &CatalogError,
) -> Result<()> {
    sqlx::query("UPDATE lrcat_sync_run SET status = $2, error = $3 WHERE id = $1")
        .bind(run_id)
        .bind(status)
        .bind(error.to_string())
        .execute(pool)
        .await?;
    Ok(())
}

async fn claim_run(pool: &sqlx::PgPool, run_id: Uuid) -> Result<()> {
    let result = sqlx::query(
        "UPDATE lrcat_sync_run SET status = 'prepared' WHERE id = $1 AND status = 'draft'",
    )
    .bind(run_id)
    .execute(pool)
    .await?;
    if result.rows_affected() != 1 {
        return Err(CatalogError::Invalid(
            "Lightroom sync plan was already applied or invalidated".to_string(),
        ));
    }
    Ok(())
}

/// Returns the EXIF and IPTC changes to apply: recomputed here, against current
/// local state, and accepted only if they still summarize to what was reviewed.
async fn ensure_local_plan_is_fresh(
    pool: &sqlx::PgPool,
    plan: &PersistedSyncPlan,
    selection: &LrcatSyncSelection,
    snapshot: &LrcatSnapshot,
) -> Result<(Vec<ExifChange>, Vec<IptcChange>)> {
    // One read of every link, not a round-trip per change (a plan can hold
    // one change per photo). Sidecars open only for changes with a delta.
    let rows = load_asset_links(pool, plan.source_id).await?;
    let row_by_image: HashMap<i64, &AssetLinkRow> = rows
        .iter()
        .map(|row| (row.external_image_id, row))
        .collect();
    for change in &plan.asset_changes {
        let commits_metadata = change.metadata.as_ref().is_some_and(|delta| {
            selection.metadata
                && (!delta.conflict || conflict_selected(selection, change, SyncCategory::Metadata))
        });
        let commits_develop = change.develop.as_ref().is_some_and(|delta| {
            selection.develop
                && (!delta.conflict || conflict_selected(selection, change, SyncCategory::Develop))
        });
        if !commits_metadata && !commits_develop {
            continue;
        }
        let Some(row) = row_by_image.get(&change.external_image_id) else {
            continue;
        };
        let base = row
            .baseline_metadata
            .clone()
            .and_then(|value| serde_json::from_value(value).ok())
            .map(LrcatMetadataState::normalized);
        let local = read_local_state(row, base.as_ref());
        if commits_metadata
            && change
                .metadata
                .as_ref()
                .is_some_and(|delta| local.metadata != delta.local)
        {
            return Err(CatalogError::Invalid(
                "RedLnx metadata changed after the sync review; prepare the sync again".to_string(),
            ));
        }
        if commits_develop
            && change
                .develop
                .as_ref()
                .is_some_and(|delta| local.develop != delta.local)
        {
            return Err(CatalogError::Invalid(
                "RedLnx develop changed after the sync review; prepare the sync again".to_string(),
            ));
        }
    }
    sync_collections::ensure_fresh(pool, plan.source_id, &plan.collection_changes, selection)
        .await?;
    let exif_changes = if selection.exif {
        let (changes, conflicts) = sync_exif::prepare(pool, plan.source_id, snapshot).await?;
        sync_exif::verify_summary(
            &sync_exif::summarize(&changes, &conflicts),
            &plan.exif_summary,
        )?;
        changes
    } else {
        Vec::new()
    };
    let iptc_changes = if selection.metadata && !plan.iptc_summary.hash.is_empty() {
        let (changes, conflicts, hash) =
            sync_iptc::prepare(pool, plan.source_id, Path::new(&plan.source_path), snapshot)
                .await?;
        sync_iptc::verify_summary(
            &sync_iptc::summarize(&changes, &conflicts, hash)?,
            &plan.iptc_summary,
        )?;
        changes
    } else {
        Vec::new()
    };
    Ok((exif_changes, iptc_changes))
}

fn snapshot_for_roots(snapshot: &LrcatSnapshot, roots: &HashSet<String>) -> LrcatSnapshot {
    let local_by_global: HashMap<&str, i64> = snapshot
        .images
        .iter()
        .filter(|image| image.master_image.is_none())
        .map(|image| (image.external_id.as_str(), image.image_id))
        .collect();
    let selected_locals: HashSet<i64> = roots
        .iter()
        .filter_map(|id| local_by_global.get(id.as_str()).copied())
        .collect();
    let image_ids: HashSet<i64> = snapshot
        .images
        .iter()
        .filter(|image| selected_locals.contains(&image.master_image.unwrap_or(image.image_id)))
        .map(|image| image.image_id)
        .collect();
    LrcatSnapshot {
        images: snapshot
            .images
            .iter()
            .filter(|image| image_ids.contains(&image.image_id))
            .cloned()
            .collect(),
        develop_records: snapshot
            .develop_records
            .iter()
            .filter(|record| image_ids.contains(&record.image_id))
            .cloned()
            .collect(),
        keyword_tree: Default::default(),
        stacks: Vec::new(),
        collection_tree: Default::default(),
    }
}

async fn map_new_photos(
    pool: &sqlx::PgPool,
    snapshot: &LrcatSnapshot,
    roots: &[String],
    parse_threads: usize,
) -> Result<(MappedImport, HashSet<Uuid>)> {
    let roots: HashSet<String> = roots.iter().cloned().collect();
    let selected = snapshot_for_roots(snapshot, &roots);
    let existing = source::load_existing_asset_identities(pool).await?;
    let preexisting_asset_ids = existing
        .values()
        .map(|identity| identity.asset_id)
        .collect();
    let existing_trees = super::reuse::load_existing_trees(pool).await?;
    let mut mapped = super::on_parse_pool(parse_threads, move || {
        map::map_import(
            &selected.images,
            &selected.develop_records,
            &selected.keyword_tree,
            &selected.stacks,
            &selected.collection_tree,
            &existing,
            &existing_trees,
        )
    })
    .await?;
    mapped.files = super::stat_files(std::mem::take(&mut mapped.files), parse_threads).await?;
    Ok((mapped, preexisting_asset_ids))
}

fn mapped_new_master_ids(
    mapped: &MappedImport,
    snapshot: &LrcatSnapshot,
    new_master_ids: &[String],
    preexisting_asset_ids: &HashSet<Uuid>,
) -> Vec<Uuid> {
    let new: HashSet<&str> = new_master_ids.iter().map(String::as_str).collect();
    let master_globals: HashSet<&str> = snapshot
        .images
        .iter()
        .filter(|image| image.master_image.is_none() && new.contains(image.external_id.as_str()))
        .map(|image| image.external_id.as_str())
        .collect();
    mapped
        .asset_sources
        .iter()
        .filter(|row| {
            master_globals.contains(row.external_global_id.as_str())
                && !preexisting_asset_ids.contains(&row.asset_id)
        })
        .map(|row| row.asset_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

async fn insert_mapped_sync(
    tx: &mut PgConnection,
    source_id: Uuid,
    mapped: &MappedImport,
    selection: &LrcatSyncSelection,
) -> Result<()> {
    bulk::insert_assets(tx, &mapped.assets).await?;
    bulk::insert_files(tx, &mapped.files).await?;
    bulk::insert_variants(tx, &mapped.variants).await?;
    if selection.develop {
        bulk::insert_develops(tx, &mapped.develops).await?;
    }
    bulk::insert_metadata(tx, &mapped.metadata).await?;
    if selection.metadata {
        bulk::insert_ratings_flags(tx, &mapped.flags).await?;
    }
    bulk::insert_gps(tx, &mapped.gps).await?;
    source::insert_asset_sources(tx, source_id, &mapped.asset_sources).await?;
    Ok(())
}

async fn load_asset_undo(
    tx: &mut PgConnection,
    source_id: Uuid,
    change: &AssetChange,
) -> Result<AssetUndo> {
    let prior_flags =
        sqlx::query_as::<_, (i32,)>("SELECT flags FROM ratings_flags WHERE asset_id = $1")
            .bind(change.asset_id)
            .fetch_optional(&mut *tx)
            .await?
            .map(|(flags,)| flags);
    let prior_develop = sqlx::query_as::<_, (serde_json::Value,)>(
        "SELECT adjustments FROM develop WHERE variant_id = $1",
    )
    .bind(change.variant_id)
    .fetch_optional(&mut *tx)
    .await?
    .map(|(develop,)| develop);
    let (prior_baseline_metadata, prior_baseline_develop, prior_baseline_develop_known): (
        Option<serde_json::Value>,
        Option<serde_json::Value>,
        bool,
    ) = sqlx::query_as(
        "SELECT baseline_metadata, baseline_develop, baseline_develop_known \
         FROM catalog_asset_source \
         WHERE source_id = $1 AND external_image_id = $2",
    )
    .bind(source_id)
    .bind(change.external_image_id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(AssetUndo {
        external_image_id: change.external_image_id,
        asset_id: change.asset_id,
        variant_id: change.variant_id,
        prior_flags,
        prior_develop,
        prior_baseline_metadata,
        prior_baseline_develop,
        prior_baseline_develop_known,
    })
}

pub(super) fn backup_once(backups: &mut FileBackups, raw_path: &str) -> Result<()> {
    let path = redlnx_xmp::writable_sidecar_path(Path::new(raw_path));
    backup_file_once(backups, &path)?;
    redlnx_xmp::claim_sidecar(Path::new(raw_path))?;
    backups.wrote(&path)
}

pub(super) fn backup_file_once(backups: &mut FileBackups, path: &Path) -> Result<()> {
    let path_text = path.to_string_lossy().into_owned();
    if backups.paths.contains_key(&path_text) {
        return Ok(());
    }
    let existed = path.exists();
    let prior = existed.then(|| std::fs::read(path)).transpose()?;
    backups.paths.insert(path_text.clone(), backups.files.len());
    backups.files.push(FileBackup {
        path: path_text,
        existed,
        prior,
        left: None,
    });
    Ok(())
}

/// File bytes per statement, well under the protocol's 1 GB message limit.
const BACKUP_BATCH_BYTES: usize = 64 << 20;

async fn insert_file_backups(
    tx: &mut PgConnection,
    run_id: Uuid,
    backups: &[FileBackup],
) -> Result<()> {
    let mut rest = backups;
    while !rest.is_empty() {
        let mut bytes = 0;
        let len = rest
            .iter()
            .take_while(|backup| {
                bytes += backup.path.len() + backup.prior.as_ref().map_or(0, Vec::len);
                bytes <= BACKUP_BATCH_BYTES
            })
            .count()
            .clamp(1, 1000);
        let (batch, tail) = rest.split_at(len);
        let mut builder: QueryBuilder<Postgres> =
            QueryBuilder::new("INSERT INTO lrcat_sync_file_backup (run_id, path, prior) ");
        builder.push_values(batch, |mut row, backup| {
            row.push_bind(run_id)
                .push_bind(&backup.path)
                .push_bind(backup.prior.as_deref());
        });
        builder.build().execute(&mut *tx).await?;
        rest = tail;
    }
    Ok(())
}

fn write_metadata(raw_path: &str, state: &LrcatMetadataState) -> Result<PathBuf> {
    let sidecar = redlnx_xmp::claim_sidecar(Path::new(raw_path))?;
    redlnx_xmp::XmpWriter::new()
        .write_rating_label_pick(
            &sidecar,
            state.rating.unwrap_or_default(),
            state.label.as_deref(),
            Some(state.pick_status.unwrap_or_default()),
        )
        .map_err(xmp_write_error)?;
    Ok(sidecar)
}

pub(super) fn xmp_write_error(error: redlnx_common::PhotoStyleError) -> CatalogError {
    match error {
        redlnx_common::PhotoStyleError::Io(error) => CatalogError::Io(error),
        error => CatalogError::Invalid(error.to_string()),
    }
}

fn write_develop(
    raw_path: &str,
    value: Option<&serde_json::Value>,
    exif_orientation: Option<u16>,
) -> Result<PathBuf> {
    let adjustments = match value {
        Some(value) => serde_json::from_value::<DevelopSettings>(
            value.get("adjustments").cloned().ok_or_else(|| {
                CatalogError::Invalid("invalid Lightroom develop envelope".into())
            })?,
        )?,
        None => DevelopSettings::default(),
    };
    let sidecar = redlnx_xmp::claim_sidecar(Path::new(raw_path))?;
    redlnx_xmp::XmpWriter::new()
        .with_render_version(None)
        .with_orientation(exif_orientation)
        .write(&sidecar, &adjustments)
        .map_err(xmp_write_error)?;
    Ok(sidecar)
}

async fn upsert_flags(tx: &mut PgConnection, asset_id: Uuid, flags: i32) -> Result<()> {
    sqlx::query(
        "INSERT INTO ratings_flags (asset_id, flags) VALUES ($1, $2) \
         ON CONFLICT (asset_id) DO UPDATE SET flags = EXCLUDED.flags",
    )
    .bind(asset_id)
    .bind(flags)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn upsert_develop(
    tx: &mut PgConnection,
    variant_id: Uuid,
    value: Option<&serde_json::Value>,
) -> Result<()> {
    match value {
        Some(value) => {
            sqlx::query(
                "INSERT INTO develop (variant_id, adjustments) VALUES ($1, $2) \
                 ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments",
            )
            .bind(variant_id)
            .bind(value)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM develop WHERE variant_id = $1")
                .bind(variant_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    Ok(())
}

async fn update_metadata_baseline(
    tx: &mut PgConnection,
    source_id: Uuid,
    change: &AssetChange,
    state: &LrcatMetadataState,
) -> Result<()> {
    sqlx::query(
        "UPDATE catalog_asset_source SET external_global_id = $3, baseline_flags = $4, \
         baseline_metadata = $5, observed_touch_seconds = $6, observed_touch_count = $7, \
         last_seen_ts = now() WHERE source_id = $1 AND external_image_id = $2",
    )
    .bind(source_id)
    .bind(change.external_image_id)
    .bind(&change.external_global_id)
    .bind(state.encoded())
    .bind(serde_json::to_value(state)?)
    .bind(change.observed_touch_seconds)
    .bind(change.observed_touch_count)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn update_develop_baseline(
    tx: &mut PgConnection,
    source_id: Uuid,
    change: &AssetChange,
    state: Option<&serde_json::Value>,
) -> Result<()> {
    sqlx::query(
        "UPDATE catalog_asset_source SET external_global_id = $3, baseline_develop = $4, \
         baseline_develop_known = true, observed_touch_seconds = $5, \
         observed_touch_count = $6, last_seen_ts = now() \
         WHERE source_id = $1 AND external_image_id = $2",
    )
    .bind(source_id)
    .bind(change.external_image_id)
    .bind(&change.external_global_id)
    .bind(state)
    .bind(change.observed_touch_seconds)
    .bind(change.observed_touch_count)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn restore_optional_flags(
    tx: &mut PgConnection,
    asset_id: Uuid,
    value: Option<i32>,
) -> Result<()> {
    match value {
        Some(value) => upsert_flags(tx, asset_id, value).await,
        None => {
            sqlx::query("DELETE FROM ratings_flags WHERE asset_id = $1")
                .bind(asset_id)
                .execute(&mut *tx)
                .await?;
            Ok(())
        }
    }
}

async fn restore_optional_develop(
    tx: &mut PgConnection,
    variant_id: Uuid,
    value: Option<&serde_json::Value>,
) -> Result<()> {
    upsert_develop(tx, variant_id, value).await
}

/// Puts the files back. One that is no longer as the apply left it was edited
/// since: it stays, and is named.
fn restore_files(backups: &[FileBackup]) -> Result<()> {
    let mut failures = Vec::new();
    for backup in backups.iter().rev() {
        let path = Path::new(&backup.path);
        if let Some(left) = backup.left
            && contents_of(path).ok() != Some(left)
        {
            failures.push(format!(
                "{}: edited while the sync ran, kept as it is",
                path.display()
            ));
            continue;
        }
        if backup.existed {
            if let Some(bytes) = &backup.prior
                && let Err(error) = redlnx_common::canonical_io::atomic_write_canonical(path, bytes)
            {
                failures.push(format!("{}: {error}", path.display()));
            }
        } else if let Err(error) = std::fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            failures.push(format!("{}: {error}", path.display()));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(CatalogError::Invalid(failures.join("; ")))
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
