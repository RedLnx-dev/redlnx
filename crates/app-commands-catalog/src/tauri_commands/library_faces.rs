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

//! Commands of the people index's pass, on the model of `library_ingest`:
//! recognition over an optional scope of folders and collections, detecting
//! the photos not scanned yet. Starting it turns its policy on; nothing starts
//! it by itself. The pass lives in `redlnx_app::library_faces`; this layer
//! owns the worker thread, the pause flag and the last snapshot.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_app::command_support::face_index_models;
use redlnx_app::governor::{JobKind, governor, is_accelerated_provider};
use redlnx_app::library_faces::{
    FacesModels, FacesOptions, FacesPassSummary, FacesProgress, run_faces_pass,
};
use redlnx_catalog::{EmbeddingProgress, FacesScope, Store, faces_embed_stage};
use serde::Serialize;
use uuid::Uuid;

use super::job_control::JobControl;

/// The pass's worker: its control and the error that ended its last pass.
struct StageJob {
    control: JobControl<FacesProgress>,
    error: Mutex<Option<String>>,
}

impl StageJob {
    const fn new() -> Self {
        Self {
            control: JobControl::new(),
            error: Mutex::new(None),
        }
    }

    fn set_error(&self, error: Option<String>) {
        *self
            .error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = error;
    }
}

fn job() -> &'static StageJob {
    static JOB: StageJob = StageJob::new();
    &JOB
}

/// One faces pass at a time.
static PASS: AtomicBool = AtomicBool::new(false);

fn finish() {
    job().control.set_running(false);
    PASS.store(false, Ordering::SeqCst);
}

pub(crate) fn is_recognize_running() -> bool {
    job().control.is_running()
}

/// A pass or a regroup holds the faces index.
pub(crate) fn is_pass_held() -> bool {
    PASS.load(Ordering::SeqCst)
}

/// Group the whole catalog again from the saved vectors, holding the pass so
/// no recognition writes meanwhile.
pub(crate) async fn regroup() -> Result<(), String> {
    if PASS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("a faces pass is already running".to_string());
    }
    let result = async {
        let database_url = super::library::library_database_url().await?;
        tauri::async_runtime::spawn_blocking(move || {
            let detector_id = face_index_models::detector_id()?;
            let model_id = face_index_models::recognizer_id()?;
            let kind = face_index_models::recognizer_kind()?;
            redlnx_app::face_grouping::regroup_catalog(&database_url, &model_id, &detector_id, kind)
        })
        .await
        .map_err(|error| format!("faces grouping task: {error}"))?
    }
    .await;
    PASS.store(false, Ordering::SeqCst);
    let summary = result?;
    tracing::info!(?summary, "faces regrouped");
    Ok(())
}

/// System park for foreground work: transient, never the sticky user stop.
pub(crate) fn library_faces_park() {
    job().control.request_pause();
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryFacesStatus {
    pub running: bool,
    /// The recognizer a pass runs with now, and whether the settings ask for
    /// ArcFace R50: a pass falls back to the bundled SFace while R50 is not
    /// downloaded.
    pub recognizer: Option<String>,
    pub prefers_r50: bool,
    pub progress: EmbeddingProgress,
    /// Failure counters: in retry, permanent, retry cap exhausted.
    pub retry: redlnx_catalog::RetryCounters,
    pub last: Option<FacesProgress>,
    pub error: Option<String>,
}

fn scope(folders: Option<Vec<String>>, collections: Option<Vec<Uuid>>) -> FacesScope {
    FacesScope {
        folders: folders.unwrap_or_default(),
        collections: collections.unwrap_or_default(),
    }
}

/// The pass's stage key and the detector's id for the installed models.
/// Naming a model hashes its file the first time: blocking work.
async fn stage_key() -> Result<(String, String), String> {
    tauri::async_runtime::spawn_blocking(|| {
        let detector_id = face_index_models::detector_id()?;
        let key = faces_embed_stage(&face_index_models::recognizer_id()?);
        Ok((key, detector_id))
    })
    .await
    .map_err(|error| format!("faces models: {error}"))?
}

/// Recognize the faces of the photos in the scope (none: every photo),
/// detecting those not scanned yet.
#[tauri::command]
pub async fn library_faces_embed_start(
    folders: Option<Vec<String>>,
    collections: Option<Vec<Uuid>>,
) -> Result<(), String> {
    start(scope(folders, collections)).await
}

/// Cooperative pause, the sticky user stop: everything consumed is already
/// in the catalog. Resume = start.
#[tauri::command]
pub async fn library_faces_embed_pause() -> Result<(), String> {
    pause().await
}

/// Coverage of the scope (none: every photo) and the last live snapshot.
#[tauri::command]
pub async fn library_faces_embed_progress(
    folders: Option<Vec<String>>,
    collections: Option<Vec<Uuid>>,
) -> Result<LibraryFacesStatus, String> {
    progress(scope(folders, collections)).await
}

async fn start(scope: FacesScope) -> Result<(), String> {
    if PASS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("a faces pass is already running".to_string());
    }
    let job = job();
    job.control.set_running(true);
    job.control.clear_pause();
    job.set_error(None);
    let prepared = async {
        let (key, _) = stage_key().await?;
        let store = Store::new(super::library::library_pool().await?);
        let mut policy = store
            .job_policy(&key)
            .await
            .map_err(|error| error.to_string())?;
        policy.enabled = true;
        policy.user_paused = false;
        store
            .job_policy_set(&policy)
            .await
            .map_err(|error| error.to_string())?;
        super::library::library_database_url().await
    }
    .await;
    let database_url = match prepared {
        Ok(url) => url,
        Err(error) => {
            finish();
            return Err(error);
        }
    };
    tracing::info!(?scope, "faces pass requested");
    redlnx_ml::spawn_onnx_inference_thread("library-faces", move || {
        match run_pass(&database_url, scope) {
            Ok(Some(summary)) => redlnx_common::trace_event!(
                "faces_pass",
                "done={} failed={} faces={} paused={} img_per_s={} ep={}",
                summary.done,
                summary.failed,
                summary.faces,
                summary.paused,
                summary.img_per_s,
                summary.ep
            ),
            Ok(None) => tracing::info!("faces pass stopped before the model load"),
            Err(message) => {
                tracing::error!(error = %message, "faces pass failed");
                self::job().set_error(Some(message));
            }
        }
        finish();
    })
    .map_err(|error| {
        finish();
        format!("faces thread: {error}")
    })?;
    Ok(())
}

fn run_pass(database_url: &str, scope: FacesScope) -> Result<Option<FacesPassSummary>, String> {
    let control = &job().control;
    // A pause set while waiting for the device aborts the wait, so the models
    // are never loaded for a stopped pass.
    let Some(mut quota) =
        governor().acquire_blocking_until(JobKind::Faces, control.pause_flag())?
    else {
        return Ok(None);
    };
    if control.pause_requested() {
        return Ok(None);
    }
    let detector = quota.run(|_| face_index_models::load_detector())?;
    let recognizer = quota.run(|_| face_index_models::load_recognizer())?;
    // A CPU fallback must not hold the accelerated permit for the pass.
    if !is_accelerated_provider(detector.model.execution_provider()) {
        quota.release_gpu();
        tracing::warn!(
            ep = detector.model.execution_provider(),
            "faces pass resolved on CPU — GPU permit released"
        );
    }
    let models = FacesModels {
        detector: &detector.model,
        detector_id: &detector.id,
        recognizer: Some((&*recognizer.model, recognizer.id.as_str())),
    };
    run_faces_pass(
        quota,
        database_url,
        &models,
        &FacesOptions {
            scope,
            db_batch: 1000,
            max_assets: None,
        },
        control.pause_flag(),
        |progress| control.set_last(progress),
    )
    .map(Some)
}

async fn pause() -> Result<(), String> {
    job().control.request_pause();
    let (key, _) = stage_key().await?;
    super::governor::set_job_user_paused(&key, true).await
}

/// The recognizer installed now (`arcface-r50` or `sface`) and whether
/// the settings ask for R50.
async fn recognizer_choice() -> Result<(Option<String>, bool), String> {
    tauri::async_runtime::spawn_blocking(|| {
        let recognizer = face_index_models::recognizer_kind().ok().map(|kind| {
            match kind {
                redlnx_ml::RecognizerKind::ArcFaceR50 => "arcface-r50",
                redlnx_ml::RecognizerKind::SFace => "sface",
            }
            .to_string()
        });
        (recognizer, redlnx_app::runtime_setup::face_model_is_r50())
    })
    .await
    .map_err(|error| format!("faces models: {error}"))
}

/// The latest faces of the running pass, as the people view draws them.
#[tauri::command]
pub fn library_faces_recent() -> tauri::ipc::Response {
    tauri::ipc::Response::new(redlnx_app::library_faces::recent_faces())
}

/// The settings ask for ArcFace R50 and a pass would run on SFace: R50's
/// vectors are then the ones to keep, whichever recognizer is installed.
pub(super) async fn recognizer_fell_back() -> Result<bool, String> {
    let (recognizer, prefers_r50) = recognizer_choice().await?;
    Ok(prefers_r50 && recognizer.as_deref() != Some("arcface-r50"))
}

async fn progress(scope: FacesScope) -> Result<LibraryFacesStatus, String> {
    let (recognizer, prefers_r50) = recognizer_choice().await?;
    // A running pass answers from its last snapshot: counting the catalog's
    // coverage at every poll keeps the database busy under the pass and the
    // grid.
    let job = job();
    if scope == FacesScope::default()
        && job.control.is_running()
        && let Some(last) = job.control.last_cloned()
    {
        return Ok(LibraryFacesStatus {
            running: true,
            recognizer,
            prefers_r50,
            progress: EmbeddingProgress {
                done: last.done,
                failed: last.failed,
                pending: (last.total - last.done - last.failed).max(0),
                total: last.total,
                failure_reasons: Vec::new(),
            },
            retry: redlnx_catalog::RetryCounters::default(),
            last: Some(last),
            error: None,
        });
    }
    let (key, detector_id) = stage_key().await?;
    let store = Store::new(super::library::library_pool().await?);
    let progress = store
        .faces_progress(&key, &detector_id, &scope)
        .await
        .map_err(|error| error.to_string())?;
    let retry = store
        .stage_retry_counters(&key)
        .await
        .map_err(|error| error.to_string())?;
    Ok(LibraryFacesStatus {
        running: job.control.is_running(),
        recognizer,
        prefers_r50,
        progress,
        retry,
        last: job.control.last_cloned(),
        error: job
            .error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone(),
    })
}
