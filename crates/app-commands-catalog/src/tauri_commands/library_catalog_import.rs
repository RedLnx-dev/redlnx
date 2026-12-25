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

//! Multi-lrcat import surface. The catalog crate owns parsing,
//! transactions and provenance; this thin layer owns Governor admission,
//! progress snapshots/events and canonical carrier emission.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::Store;
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};
use uuid::Uuid;

const PROGRESS_EVENT: &str = "library-catalog-import-progress";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogImportJobProgress {
    pub phase: String,
    pub done: usize,
    pub pending: usize,
    pub total: usize,
    pub failed: usize,
    pub current_source: Option<String>,
    pub current_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogImportJobStatus {
    pub running: bool,
    pub progress: CatalogImportJobProgress,
}

struct CatalogImportControl {
    running: AtomicBool,
    progress: Mutex<CatalogImportJobProgress>,
}

fn control() -> &'static CatalogImportControl {
    static CONTROL: OnceLock<CatalogImportControl> = OnceLock::new();
    CONTROL.get_or_init(|| CatalogImportControl {
        running: AtomicBool::new(false),
        progress: Mutex::new(CatalogImportJobProgress::default()),
    })
}

pub(crate) fn is_running() -> bool {
    control().running.load(Ordering::SeqCst)
}

fn publish(app: &tauri::AppHandle, progress: CatalogImportJobProgress) {
    if let Ok(mut current) = control().progress.lock() {
        *current = progress.clone();
    }
    let _ = app.emit(PROGRESS_EVENT, progress);
}

#[tauri::command]
pub async fn library_import_lrcats(
    app: tauri::AppHandle,
    paths: Vec<String>,
) -> Result<redlnx_catalog::import::BatchImportReport, String> {
    if paths.is_empty() {
        return Err("select at least one Lightroom catalog".to_string());
    }
    if control().running.swap(true, Ordering::SeqCst) {
        return Err("a Lightroom catalog import is already running".to_string());
    }
    super::library_iptc::park_backfill();
    publish(
        &app,
        CatalogImportJobProgress {
            phase: "queued".to_string(),
            pending: paths.len(),
            total: paths.len(),
            ..Default::default()
        },
    );

    let placement = match app.state::<crate::state::AppState>().collateral_placement() {
        Ok(placement) => placement,
        Err(error) => {
            control().running.store(false, Ordering::SeqCst);
            return Err(error);
        }
    };
    let outcome = async {
        let quota = governor().acquire(JobKind::Import).await;
        let pool = super::library::library_pool().await?;
        let input: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let progress_app = app.clone();
        let batch = redlnx_catalog::import::import_lrcats_with_progress(
            &pool,
            &input,
            &placement,
            quota.decode_workers,
            move |item| {
                let completed_before = item.index.saturating_sub(1);
                let failed_now =
                    usize::from(item.status == redlnx_catalog::import::CatalogImportStatus::Failed);
                let previous_failed = control()
                    .progress
                    .lock()
                    .map(|progress| progress.failed)
                    .unwrap_or_default();
                let failed = previous_failed + failed_now;
                let done = completed_before.saturating_sub(previous_failed)
                    + usize::from(
                        item.status == redlnx_catalog::import::CatalogImportStatus::Completed,
                    );
                publish(
                    &progress_app,
                    CatalogImportJobProgress {
                        phase: format!("{:?}", item.stage).to_lowercase(),
                        done,
                        pending: item.total.saturating_sub(done + failed),
                        total: item.total,
                        failed,
                        current_source: Some(item.path),
                        current_label: Some(item.label),
                    },
                );
            },
        )
        .await;
        let store = Store::new(pool);
        let dir = super::library_collections::collections_dir();
        store
            .emit_all_collection_files(&dir)
            .await
            .map_err(|error| format!("emit collection files: {error}"))?;
        store
            .emit_all_catalog_source_files(&dir)
            .await
            .map_err(|error| format!("emit catalog source files: {error}"))?;
        super::library::invalidate_facet_vocab();
        publish(
            &app,
            CatalogImportJobProgress {
                phase: "done".to_string(),
                done: batch.succeeded,
                pending: 0,
                total: batch.catalogs.len(),
                failed: batch.failed,
                current_source: None,
                current_label: None,
            },
        );
        Ok(batch)
    }
    .await;
    control().running.store(false, Ordering::SeqCst);
    if let Err(error) = &outcome {
        let mut progress = control()
            .progress
            .lock()
            .map(|progress| progress.clone())
            .unwrap_or_default();
        progress.phase = "error".to_string();
        progress.failed = progress.failed.max(1);
        publish(&app, progress);
        tracing::error!(%error, "Lightroom catalog batch import failed");
    } else {
        super::library_iptc::maybe_start_backfill(app.clone());
    }
    outcome
}

#[tauri::command]
pub fn library_catalog_import_progress() -> CatalogImportJobStatus {
    CatalogImportJobStatus {
        running: is_running(),
        progress: control()
            .progress
            .lock()
            .map(|progress| progress.clone())
            .unwrap_or_default(),
    }
}

#[tauri::command]
pub async fn library_catalog_sources()
-> Result<Vec<redlnx_catalog::import::CatalogSourceSummary>, String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .catalog_sources()
        .await
        .map_err(|error| error.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopedCatalogImportRequest {
    path: String,
    #[serde(default)]
    scope: redlnx_catalog::LrcatImportScope,
    #[serde(default)]
    include_history: bool,
    #[serde(default)]
    confirm_large_history: bool,
}

#[tauri::command]
pub async fn library_inspect_lrcat(
    path: String,
) -> Result<redlnx_catalog::LrcatImportManifest, String> {
    let _quota = governor().acquire(JobKind::Import).await;
    tokio::task::spawn_blocking(move || {
        redlnx_catalog::inspect_lrcat(PathBuf::from(path).as_path())
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_import_lrcat_scoped(
    app: tauri::AppHandle,
    request: ScopedCatalogImportRequest,
) -> Result<redlnx_catalog::ImportReport, String> {
    super::library_iptc::park_backfill();
    let quota = governor().acquire(JobKind::Import).await;
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let pool = super::library::library_pool().await?;
    let path = PathBuf::from(&request.path);
    let label = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("Lightroom catalog")
        .to_string();
    let progress_app = app.clone();
    let progress_path = request.path.clone();
    let report = redlnx_catalog::import::import_lrcat_scoped_with_options_and_progress(
        &pool,
        &path,
        &request.scope,
        redlnx_catalog::LrcatImportOptions {
            include_history: request.include_history,
            confirm_large_history: request.confirm_large_history,
        },
        &placement,
        quota.decode_workers,
        move |stage| {
            publish(
                &progress_app,
                CatalogImportJobProgress {
                    phase: format!("{stage:?}").to_lowercase(),
                    total: 1,
                    pending: usize::from(stage != redlnx_catalog::ImportStage::Done),
                    done: usize::from(stage == redlnx_catalog::ImportStage::Done),
                    current_source: Some(progress_path.clone()),
                    current_label: Some(label.clone()),
                    ..Default::default()
                },
            );
        },
    )
    .await
    .map_err(|error| error.to_string())?;
    emit_import_carriers(&pool).await?;
    super::library::invalidate_facet_vocab();
    super::library_iptc::maybe_start_backfill(app.clone());
    Ok(report)
}

#[tauri::command]
pub async fn library_prepare_lrcat_sync(
    source_id: String,
) -> Result<redlnx_catalog::LrcatSyncPlanSummary, String> {
    let source_id = source_id
        .parse()
        .map_err(|error| format!("bad source id: {error}"))?;
    let quota = governor().acquire(JobKind::Import).await;
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .with_parse_threads(quota.decode_workers)
        .prepare_lrcat_sync(source_id)
        .await
        .map_err(|error| error.to_string())
}

/// Cancel flags of the sync applies in flight, by run. Registered before the
/// Governor queue, so a cancel while queued stops the apply before it starts.
fn sync_cancels() -> &'static Mutex<HashMap<Uuid, Arc<AtomicBool>>> {
    static CANCELS: OnceLock<Mutex<HashMap<Uuid, Arc<AtomicBool>>>> = OnceLock::new();
    CANCELS.get_or_init(Default::default)
}

#[tauri::command]
pub async fn library_apply_lrcat_sync(
    run_id: String,
    selection: redlnx_catalog::LrcatSyncSelection,
) -> Result<redlnx_catalog::LrcatSyncApplyReport, String> {
    let run_id: Uuid = run_id
        .parse()
        .map_err(|error| format!("bad sync run id: {error}"))?;
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut cancels) = sync_cancels().lock() {
        cancels.insert(run_id, cancel.clone());
    }
    let applied = async {
        let quota = governor().acquire(JobKind::Import).await;
        let pool = super::library::library_pool().await?;
        let report = Store::new(pool.clone())
            .with_collections_dir(Some(super::library_collections::collections_dir()))
            .with_parse_threads(quota.decode_workers)
            .apply_lrcat_sync(run_id, &selection, &cancel)
            .await
            .map_err(|error| error.to_string())?;
        emit_source_carriers(&pool).await?;
        super::library::invalidate_facet_vocab();
        Ok::<_, String>(report)
    }
    .await;
    if let Ok(mut cancels) = sync_cancels().lock() {
        cancels.remove(&run_id);
    }
    applied
}

#[tauri::command]
pub fn library_cancel_lrcat_sync(run_id: String) -> Result<(), String> {
    let run_id: Uuid = run_id
        .parse()
        .map_err(|error| format!("bad sync run id: {error}"))?;
    if let Some(cancel) = sync_cancels()
        .lock()
        .map_err(|error| error.to_string())?
        .get(&run_id)
    {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub async fn library_undo_last_lrcat_sync(
    source_id: String,
) -> Result<redlnx_catalog::LrcatSyncUndoReport, String> {
    let source_id = source_id
        .parse()
        .map_err(|error| format!("bad source id: {error}"))?;
    let pool = super::library::library_pool().await?;
    let report = Store::new(pool.clone())
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .undo_last_lrcat_sync(source_id)
        .await
        .map_err(|error| error.to_string())?;
    emit_source_carriers(&pool).await?;
    super::library::invalidate_facet_vocab();
    Ok(report)
}

async fn emit_import_carriers(pool: &redlnx_catalog::PgPool) -> Result<(), String> {
    let store = Store::new(pool.clone());
    let dir = super::library_collections::collections_dir();
    store
        .emit_all_collection_files(&dir)
        .await
        .map_err(|error| format!("emit collection files: {error}"))?;
    store
        .emit_all_catalog_source_files(&dir)
        .await
        .map_err(|error| format!("emit catalog source files: {error}"))?;
    Ok(())
}

async fn emit_source_carriers(pool: &redlnx_catalog::PgPool) -> Result<(), String> {
    Store::new(pool.clone())
        .emit_all_catalog_source_files(&super::library_collections::collections_dir())
        .await
        .map_err(|error| format!("emit catalog source files: {error}"))?;
    Ok(())
}
