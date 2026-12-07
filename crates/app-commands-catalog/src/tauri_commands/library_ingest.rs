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

//! Ingest commands for the embedding stage, the consent switch behind "Index
//! photos for search". The pipeline lives in `redlnx_app::library_ingest`; this
//! layer owns the worker thread, the pause flag and the
//! `library-ingest-progress` window events.

use redlnx_app::governor::{GovernorSettings, governor};
use redlnx_app::library_ingest::{IngestOptions, IngestProgress, run_embedding_pass};
use redlnx_catalog::{EmbeddingProgress, Store};
use redlnx_ml::clip::{ClipVisual, ensure_model_cached, model_embed_dim, search_model};
use redlnx_ml::download::InstallProgress;
use serde::Serialize;
use tauri::Emitter;

use super::job_control::JobControl;

const PROGRESS_EVENT: &str = "library-ingest-progress";
/// The search model's byte progress while the pass downloads it, then `null`.
pub(super) const MODEL_DOWNLOAD_EVENT: &str = "search-model-download";

fn control() -> &'static JobControl<IngestProgress> {
    static CONTROL: JobControl<IngestProgress> = JobControl::new();
    &CONTROL
}

fn last_error() -> &'static std::sync::Mutex<Option<String>> {
    static ERROR: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    ERROR.get_or_init(|| std::sync::Mutex::new(None))
}

/// Whether the embedding pass is currently running (jobs panel / scheduler).
pub(crate) fn is_running() -> bool {
    control().is_running()
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryIngestStatus {
    pub running: bool,
    pub progress: EmbeddingProgress,
    /// Failure counters: in retry, permanent, retry cap exhausted.
    pub retry: redlnx_catalog::RetryCounters,
    pub last: Option<IngestProgress>,
    pub index_state: redlnx_catalog::store::SimilarIndexState,
    pub error: Option<String>,
}

/// Start (or resume — the queue state lives in the DB) the embedding pass:
/// from the Collection button, or from the idle scheduler once the
/// content-search consent set the stage to idle. A missing search model
/// downloads first.
#[tauri::command]
pub async fn library_ingest_start(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::state::AppState>,
) -> Result<(), String> {
    let stage = redlnx_catalog::embedding_stage(search_model());
    super::governor::set_job_user_paused(&stage, false).await?;
    let control = control();
    if control.set_running(true) {
        return Err("indexing already running".to_string());
    }
    control.clear_pause();
    *last_error()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;

    let settings = state
        .runtime_settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|error| {
            control.set_running(false);
            error.to_string()
        })?;
    let database_url = match super::library::library_database_url().await {
        Ok(url) => url,
        Err(error) => {
            control.set_running(false);
            return Err(error);
        }
    };

    // Build the initially empty index before the GPU quota is acquired: a
    // paused pass never finalizes, but its first successful batch must already
    // be searchable. Existing valid indexes are reused on resume; a pause
    // abandons a build over an already populated table.
    let model = search_model();
    let index_result = async {
        let dims = model_embed_dim(model).ok_or_else(|| format!("{model} has no pinned width"))?;
        let pool = super::library::library_pool().await?;
        Store::new(pool)
            .ensure_hnsw_index_until(model, dims, &|| control.pause_requested())
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    if matches!(index_result, Ok(None)) {
        control.set_running(false);
        return Ok(());
    }
    if let Err(error) = index_result {
        let message = format!("prepare search index: {error}");
        *last_error()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.clone());
        control.set_running(false);
        return Err(message);
    }

    // The settings flow into the Governor; the pass draws its quota (workers,
    // GPU batch, GPU token) from there.
    governor().configure(GovernorSettings::from_runtime(&settings));
    let options = IngestOptions {
        model_id: search_model().to_string(),
        db_batch: 1000,
        max_assets: None,
    };

    redlnx_ml::spawn_onnx_inference_thread("library-ingest", move || {
        let control = self::control();
        let emit_error = |message: String| {
            *last_error()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.clone());
            tracing::error!(error = %message, "library ingest failed");
            let _ = app.emit(
                PROGRESS_EVENT,
                serde_json::json!({ "phase": "error", "message": message }),
            );
        };
        let result = (|| -> Result<Option<redlnx_app::library_ingest::PassSummary>, String> {
            // The weights download before the device permit, so masks and
            // search never wait on the network, and Pause stops the transfer
            // (its partial file resumes on the next start).
            let downloading = std::cell::Cell::new(false);
            let model = ensure_model_cached(
                search_model(),
                &|progress| {
                    downloading.set(true);
                    let _ = app.emit(MODEL_DOWNLOAD_EVENT, Some(progress));
                },
                Some(control.pause_flag()),
            );
            if downloading.get() {
                let _ = app.emit(MODEL_DOWNLOAD_EVENT, None::<InstallProgress>);
            }
            if control.pause_requested() {
                return Ok(None);
            }
            let model_dir = model.map_err(|error| error.to_string())?;
            // A pause set while waiting for the device aborts the wait, so the
            // models are never loaded for a stopped job.
            let Some(mut quota) = governor().acquire_blocking_until(
                redlnx_app::governor::JobKind::Embedding,
                control.pause_flag(),
            )?
            else {
                return Ok(None);
            };
            if control.pause_requested() {
                return Ok(None);
            }
            let visual = quota.run(|_| {
                ClipVisual::load_accelerated(&model_dir).map_err(|error| error.to_string())
            })?;
            // A CPU fallback must not hold the accelerated permit for the pass.
            if !redlnx_app::governor::is_accelerated_provider(&visual.ep()) {
                quota.release_gpu();
                tracing::warn!(
                    ep = %visual.ep(),
                    "embedding pass resolved on CPU — GPU permit released"
                );
            }
            tracing::info!(ep = visual.ep(), "library ingest pass starting");
            run_embedding_pass(
                quota,
                &database_url,
                &visual,
                &options,
                control.pause_flag(),
                |progress| {
                    control.set_last(progress.clone());
                    let _ = app.emit(PROGRESS_EVENT, &progress);
                },
            )
            .map(Some)
        })();
        match result {
            Ok(Some(summary)) => redlnx_common::trace_event!(
                "ingest_pass",
                "embedded={} failed={} paused={} img_per_s={} ep={} hnsw_build_s={:?}",
                summary.embedded,
                summary.failed,
                summary.paused,
                summary.img_per_s,
                summary.ep,
                summary.hnsw_build_s
            ),
            Ok(None) => tracing::info!("library ingest stopped before the model load"),
            Err(message) => emit_error(message),
        }
        control.set_running(false);
    })
    .map_err(|error| {
        control.set_running(false);
        format!("ingest thread: {error}")
    })?;
    Ok(())
}

/// Cooperative pause: the current GPU batch finishes, everything processed is
/// already marked in the DB. Resume = `library_ingest_start`.
#[tauri::command]
pub async fn library_ingest_pause() -> Result<(), String> {
    let stage = redlnx_catalog::embedding_stage(search_model());
    super::governor::set_job_user_paused(&stage, true).await?;
    control().request_pause();
    Ok(())
}

/// System park for foreground training: stop at the next GPU batch boundary
/// without changing the persisted user-pause policy.
pub(crate) fn library_ingest_park() {
    control().request_pause();
}

/// Queue coverage + the last live snapshot (rate/ETA/EP), for restoring the
/// inline progress when the Collection view remounts.
#[tauri::command]
pub async fn library_ingest_progress() -> Result<LibraryIngestStatus, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let progress = store
        .embedding_progress(search_model())
        .await
        .map_err(|error| error.to_string())?;
    let retry = store
        .stage_retry_counters(&redlnx_catalog::embedding_stage(search_model()))
        .await
        .map_err(|error| error.to_string())?;
    let index_state = store
        .similar_index_state(search_model())
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    Ok(LibraryIngestStatus {
        running: control.is_running(),
        progress,
        retry,
        last: control.last_cloned(),
        index_state,
        error: last_error()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone(),
    })
}
