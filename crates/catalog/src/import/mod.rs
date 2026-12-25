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

//! Catalog import: one or more read-only lrcat sources into one
//! rebuildable store. Each source is atomic and idempotent by normalized path;
//! fingerprint reconciliation is deterministic and never deletes live files.
//!
//! Faithful import only: the develop jsonb wraps the parsed
//! `DevelopSettings` verbatim under the imported `schema` tag; converting it
//! to the RedLnx develop-state is the bridge's job. `content_fingerprint`
//! stays NULL (computed at ingest — no disk I/O here) and `ingest_status` is
//! untouched (ingest-pipeline semantics, out of scope).

mod adopt;
mod bulk;
mod develop_bridge;
mod develop_fallback;
mod develop_reset;
pub mod flags;
mod history;
mod iptc;
mod map;
mod reuse;
mod scope;
mod smart_rules;
mod source;
mod sync;
mod sync_collections;
mod sync_exif;
mod sync_iptc;
pub(crate) mod variants;

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use sqlx::PgPool;
use uuid::Uuid;

use crate::collateral_path::CollateralPlacement;
use crate::error::{CatalogError, Result};
use crate::store::Store;
pub use adopt::{SourceAdoptionReport, adopt_lrcat_source};
pub use develop_bridge::lrcat_image_develop;
pub use develop_fallback::{
    ImportedDevelop, IncomingDevelop, SidecarChange, XmpStamp, same_develop,
};
pub use develop_reset::{DevelopResetReport, DevelopResetRestoreReport};
pub use history::{
    HISTORY_CONFIRM_SOURCE_BYTES, HISTORY_CONFIRM_STEPS, LrcatHistoryImportReport,
    LrcatHistoryPreflight, LrcatImportOptions, inspect_lrcat_history,
};
pub use map::ImportCounters;
pub(crate) use map::file_kind_from_path;
pub use scope::{
    LrcatCollectionNode, LrcatFolderNode, LrcatImportManifest, LrcatImportScope, inspect_lrcat,
};
pub use source::{
    CatalogSourceSummary, SOURCE_FILE_EXT, SourceRebuildReport, SourceReconcileReport,
};
pub use sync::KeptExifConflict;
pub use sync::{
    LrcatMetadataState, LrcatSyncApplyReport, LrcatSyncConflict, LrcatSyncCounts,
    LrcatSyncPlanSummary, LrcatSyncRunSummary, LrcatSyncSelection, LrcatSyncUndoReport,
    SyncCategory,
};

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct ImportReport {
    pub source_id: Option<Uuid>,
    pub already_imported: bool,
    pub assets: usize,
    pub files: usize,
    pub master_variants: usize,
    pub virtual_copy_variants: usize,
    pub variant_carrier_events: usize,
    pub variant_carrier_deferred: usize,
    pub develop_rows: usize,
    pub metadata_rows: usize,
    pub ratings_flags_rows: usize,
    pub gps_rows: usize,
    pub keywords: usize,
    pub asset_keywords: usize,
    pub collections: usize,
    pub collection_closure_rows: usize,
    pub collection_members: usize,
    pub smart_collections: usize,
    pub stacks: usize,
    pub stack_members: usize,
    pub counters: ImportCounters,
    pub read_secs: f64,
    pub map_secs: f64,
    pub insert_secs: f64,
    pub merged_assets: usize,
    pub conflicts: usize,
    pub history: Option<LrcatHistoryImportReport>,
}

/// Stage boundaries surfaced to the caller (UI progress); values match the
/// phase timing fields of [`ImportReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportStage {
    Read,
    Map,
    Insert,
    History,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogImportStatus {
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CatalogImportProgress {
    pub index: usize,
    pub total: usize,
    pub path: String,
    pub label: String,
    pub stage: ImportStage,
    pub status: CatalogImportStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CatalogImportResult {
    pub path: String,
    pub report: Option<ImportReport>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BatchImportReport {
    pub catalogs: Vec<CatalogImportResult>,
    pub succeeded: usize,
    pub failed: usize,
}

/// The pool a run's develop parse works in. `threads` is the caller's CPU
/// share; 0 lets rayon size it to the machine (callers without a share). The
/// parse never runs on rayon's global pool: the app's interactive renders run
/// their operators there.
fn parse_pool(threads: usize) -> Result<rayon::ThreadPool> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|index| format!("lrcat-parse-{index}"))
        .build()
        .map_err(|error| CatalogError::Invalid(format!("Lightroom parse pool: {error}")))
}

/// Run `work` off the async workers, inside a parse pool of its own.
async fn on_parse_pool<T: Send + 'static>(
    threads: usize,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || parse_pool(threads).map(|pool| pool.install(work)))
        .await
        .map_err(|error| CatalogError::Invalid(format!("Lightroom parse task failed: {error}")))?
}

/// The size and mtime of each mapped photo file: the import's duplicate check
/// finds a file by its size, and would miss these until the fingerprint
/// backfill reached them. Each volume is asked once; a file on one that is
/// unplugged or silent keeps none.
pub(crate) async fn stat_files(
    mut files: Vec<map::ImportFileRow>,
    threads: usize,
) -> Result<Vec<map::ImportFileRow>> {
    on_parse_pool(threads, move || {
        let mut volumes = crate::availability::VolumeProbe::default();
        let online: Vec<bool> = files
            .iter()
            .map(|file| {
                volumes.state_of(Path::new(&file.path)) == crate::availability::VolumeState::Online
            })
            .collect();
        files
            .par_iter_mut()
            .zip(online)
            .filter(|(_, online)| *online)
            .for_each(|(file, _)| {
                (file.bytes, file.mtime) = crate::ingress::file_stat(Path::new(&file.path));
            });
        files
    })
    .await
}

/// Import a `.lrcat` (opened read-only) into the store behind `pool`. The
/// placement travels with every entry point: an import that guessed it would
/// scatter collateral into folders the photographer asked us to leave alone.
pub async fn import_lrcat(
    pool: &PgPool,
    lrcat_path: &Path,
    placement: &CollateralPlacement,
) -> Result<ImportReport> {
    import_lrcat_with_progress(pool, lrcat_path, placement, 0, |_| {}).await
}

/// `parse_threads` sizes the develop parse's pool: the caller's CPU share, or
/// 0 to size it to the machine.
pub async fn import_lrcat_with_progress(
    pool: &PgPool,
    lrcat_path: &Path,
    placement: &CollateralPlacement,
    parse_threads: usize,
    on_stage: impl Fn(ImportStage) + Send + Sync,
) -> Result<ImportReport> {
    import_lrcat_scoped_with_progress(
        pool,
        lrcat_path,
        &LrcatImportScope::default(),
        placement,
        parse_threads,
        on_stage,
    )
    .await
}

pub async fn import_lrcat_scoped_with_progress(
    pool: &PgPool,
    lrcat_path: &Path,
    scope: &LrcatImportScope,
    placement: &CollateralPlacement,
    parse_threads: usize,
    on_stage: impl Fn(ImportStage) + Send + Sync,
) -> Result<ImportReport> {
    import_lrcat_scoped_with_options_and_progress(
        pool,
        lrcat_path,
        scope,
        LrcatImportOptions::default(),
        placement,
        parse_threads,
        on_stage,
    )
    .await
}

pub async fn import_lrcat_scoped_with_options_and_progress(
    pool: &PgPool,
    lrcat_path: &Path,
    scope: &LrcatImportScope,
    options: LrcatImportOptions,
    placement: &CollateralPlacement,
    parse_threads: usize,
    on_stage: impl Fn(ImportStage) + Send + Sync,
) -> Result<ImportReport> {
    let normalized_path = source::normalize_source_path(lrcat_path)?;
    if let Some(source_id) = source::find_source_by_path(pool, &normalized_path).await? {
        let variant_carrier =
            variants::emit_projected_photo_variants(pool, source_id, placement).await?;
        let history = if options.include_history {
            let targets = crate::history::load_source_history_targets(pool, source_id).await?;
            let image_ids: Vec<i64> = targets.keys().copied().collect();
            let preflight = history::inspect_lrcat_history_for_images(lrcat_path, &image_ids)?;
            history::enforce_confirmation(preflight, options)?;
            on_stage(ImportStage::History);
            Some(
                history::import_source_history(pool, lrcat_path, source_id, preflight, placement)
                    .await?,
            )
        } else {
            None
        };
        let reconciled = Store::new(pool.clone())
            .reconcile_catalog_source_assets()
            .await?;
        on_stage(ImportStage::Done);
        return Ok(ImportReport {
            source_id: Some(source_id),
            already_imported: true,
            merged_assets: reconciled.merged_assets,
            conflicts: reconciled.conflicts,
            history,
            variant_carrier_events: variant_carrier.written,
            variant_carrier_deferred: variant_carrier.deferred,
            ..Default::default()
        });
    }
    let source_id = Uuid::now_v7();
    let source_label = source::source_label(lrcat_path);

    on_stage(ImportStage::Read);
    let read_started = std::time::Instant::now();
    let path = lrcat_path.to_path_buf();
    let snapshot = tokio::task::spawn_blocking(move || -> std::result::Result<_, String> {
        redlnx_interop::lrcat::load_catalog_snapshot(&path)
    })
    .await
    .map_err(|join_error| CatalogError::LrcatRead(join_error.to_string()))?
    .map_err(CatalogError::LrcatRead)?;
    let snapshot = scope::apply_scope(snapshot, scope)?;
    let redlnx_interop::lrcat::LrcatSnapshot {
        mut images,
        develop_records,
        keyword_tree,
        stacks,
        collection_tree,
    } = snapshot;
    if images.is_empty() && !develop_records.is_empty() {
        images = map::fallback_index_from_develop_records(&develop_records);
    }
    // The catalog takes ownership of these paths here, so this is where they
    // take its spelling — once, before the mapper derives the file rows, the
    // per-master path index and the sidecar carriers from them. An lrcat
    // catalog already holds `/`, but a catalog carried over from a Windows-era
    // library can hold either.
    for image in &mut images {
        if let Some(raw_path) = image.raw_path.as_deref() {
            image.raw_path = Some(crate::path_text::canonical_path_text(raw_path));
        }
    }
    let history_preflight = if options.include_history {
        let image_ids: Vec<i64> = images.iter().map(|image| image.image_id).collect();
        let preflight = history::inspect_lrcat_history_for_images(lrcat_path, &image_ids)?;
        history::enforce_confirmation(preflight, options)?;
        Some(preflight)
    } else {
        None
    };
    let read_secs = read_started.elapsed().as_secs_f64();

    on_stage(ImportStage::Map);
    let map_started = std::time::Instant::now();
    let existing_assets = source::load_existing_asset_identities(pool).await?;
    let existing_trees = reuse::load_existing_trees(pool).await?;
    let mut mapped = on_parse_pool(parse_threads, move || {
        map::map_import(
            &images,
            &develop_records,
            &keyword_tree,
            &stacks,
            &collection_tree,
            &existing_assets,
            &existing_trees,
        )
    })
    .await?;
    mapped.files = stat_files(std::mem::take(&mut mapped.files), parse_threads).await?;
    let iptc_rows = iptc::of_mapped(lrcat_path, &mapped).await?;
    let map_secs = map_started.elapsed().as_secs_f64();

    on_stage(ImportStage::Insert);
    let insert_started = std::time::Instant::now();
    let mut tx = pool.begin().await?;
    source::insert_source(&mut tx, source_id, &normalized_path, &source_label).await?;
    source::insert_source_scope(&mut tx, source_id, scope).await?;
    bulk::insert_assets(&mut tx, &mapped.assets).await?;
    bulk::insert_files(&mut tx, &mapped.files).await?;
    bulk::insert_variants(&mut tx, &mapped.variants).await?;
    bulk::insert_develops(&mut tx, &mapped.develops).await?;
    bulk::insert_metadata(&mut tx, &mapped.metadata).await?;
    bulk::insert_ratings_flags(&mut tx, &mapped.flags).await?;
    bulk::insert_gps(&mut tx, &mapped.gps).await?;
    bulk::insert_iptc(&mut tx, &iptc_rows).await?;
    bulk::insert_keywords(&mut tx, &mapped.keywords).await?;
    bulk::insert_asset_keywords(&mut tx, &mapped.asset_keywords).await?;
    bulk::insert_collections(&mut tx, &mapped.collections).await?;
    bulk::insert_smart_collections(&mut tx, &mapped.smart_collections).await?;
    bulk::insert_collection_closure(&mut tx, &mapped.collection_closure).await?;
    bulk::insert_collection_members(&mut tx, &mapped.collection_members).await?;
    bulk::insert_stacks(&mut tx, &mapped.stacks).await?;
    bulk::insert_stack_members(&mut tx, &mapped.stack_members).await?;
    source::insert_asset_sources(&mut tx, source_id, &mapped.asset_sources).await?;
    let master_ids = iptc::master_external_ids(&mapped);
    bulk::seed_iptc_baselines(&mut tx, source_id, &master_ids, &iptc_rows).await?;
    source::insert_collection_sources(&mut tx, source_id, &mapped.collection_sources).await?;
    source::insert_collection_member_sources(&mut tx, source_id, &mapped.collection_member_sources)
        .await?;
    let carrier_rows = mapped.variant_carriers.clone();
    let carrier_placement = placement.clone();
    let variant_carrier = tokio::task::spawn_blocking(move || {
        variants::emit_imported_photo_variants(&carrier_rows, source_id, &carrier_placement)
    })
    .await
    .map_err(|error| {
        CatalogError::Invalid(format!("photo variant import task failed: {error}"))
    })??;
    tx.commit().await?;
    let insert_secs = insert_started.elapsed().as_secs_f64();
    let history = if let Some(preflight) = history_preflight {
        on_stage(ImportStage::History);
        Some(
            history::import_source_history(pool, lrcat_path, source_id, preflight, placement)
                .await?,
        )
    } else {
        None
    };
    let reconciled = Store::new(pool.clone())
        .reconcile_catalog_source_assets()
        .await?;
    on_stage(ImportStage::Done);

    Ok(ImportReport {
        source_id: Some(source_id),
        already_imported: false,
        assets: mapped.assets.len(),
        files: mapped.files.len(),
        master_variants: mapped
            .variants
            .iter()
            .filter(|variant| variant.kind == "master")
            .count(),
        virtual_copy_variants: mapped
            .variants
            .iter()
            .filter(|variant| variant.kind == "virtual_copy")
            .count(),
        variant_carrier_events: variant_carrier.written,
        variant_carrier_deferred: variant_carrier.deferred,
        develop_rows: mapped.develops.len(),
        metadata_rows: mapped.metadata.len(),
        ratings_flags_rows: mapped.flags.len(),
        gps_rows: mapped.gps.len(),
        keywords: mapped.keywords.len(),
        asset_keywords: mapped.asset_keywords.len(),
        collections: mapped.collections.len(),
        collection_closure_rows: mapped.collection_closure.len(),
        collection_members: mapped.collection_members.len(),
        smart_collections: mapped.smart_collections.len(),
        stacks: mapped.stacks.len(),
        stack_members: mapped.stack_members.len(),
        counters: mapped.counters,
        read_secs,
        map_secs,
        insert_secs,
        merged_assets: reconciled.merged_assets,
        conflicts: reconciled.conflicts,
        history,
    })
}

/// Import every selected catalog in order. A catalog is one transaction: a
/// failed source is reported and the queue proceeds with the next source.
pub async fn import_lrcats_with_progress(
    pool: &PgPool,
    paths: &[PathBuf],
    placement: &CollateralPlacement,
    parse_threads: usize,
    on_progress: impl Fn(CatalogImportProgress) + Send + Sync,
) -> BatchImportReport {
    let mut batch = BatchImportReport::default();
    let total = paths.len();
    for (offset, path) in paths.iter().enumerate() {
        let index = offset + 1;
        let path_text = path.to_string_lossy().into_owned();
        let label = source::source_label(path);
        let progress_path = path_text.clone();
        let progress_label = label.clone();
        let result = import_lrcat_with_progress(pool, path, placement, parse_threads, |stage| {
            on_progress(CatalogImportProgress {
                index,
                total,
                path: progress_path.clone(),
                label: progress_label.clone(),
                stage,
                status: CatalogImportStatus::Running,
                error: None,
            });
        })
        .await;
        match result {
            Ok(report) => {
                batch.succeeded += 1;
                on_progress(CatalogImportProgress {
                    index,
                    total,
                    path: path_text.clone(),
                    label,
                    stage: ImportStage::Done,
                    status: CatalogImportStatus::Completed,
                    error: None,
                });
                batch.catalogs.push(CatalogImportResult {
                    path: path_text,
                    report: Some(report),
                    error: None,
                });
            }
            Err(error) => {
                let error = error.to_string();
                batch.failed += 1;
                on_progress(CatalogImportProgress {
                    index,
                    total,
                    path: path_text.clone(),
                    label,
                    stage: ImportStage::Done,
                    status: CatalogImportStatus::Failed,
                    error: Some(error.clone()),
                });
                batch.catalogs.push(CatalogImportResult {
                    path: path_text,
                    report: None,
                    error: Some(error),
                });
            }
        }
    }
    batch
}
