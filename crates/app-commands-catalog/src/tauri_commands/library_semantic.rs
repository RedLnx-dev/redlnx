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

//! Semantic-pass commands, as `library_fingerprint`: the queue and the pass
//! live in `redlnx_catalog::semantic` and `redlnx_app::library_semantic`; this
//! layer owns the worker thread, the pause flag and the progress snapshot.

use redlnx_app::library_semantic::{SemanticOptions, SemanticProgress, run_semantic_pass};
use redlnx_catalog::Store;
use serde::Serialize;

use super::job_control::JobControl;

fn control() -> &'static JobControl<SemanticProgress> {
    static CONTROL: JobControl<SemanticProgress> = JobControl::new();
    &CONTROL
}

pub(crate) fn is_running() -> bool {
    control().is_running()
}

/// System park for foreground training: transient, never the sticky user stop.
pub(crate) fn library_semantic_park() {
    control().request_pause();
}

#[derive(Debug, Clone, Serialize)]
pub struct LibrarySemanticStatus {
    pub running: bool,
    /// Coverage of the last pass's photos, not of the catalog.
    pub progress: redlnx_catalog::EmbeddingProgress,
    /// Failure counters: in retry, permanent, retry cap exhausted.
    pub retry: redlnx_catalog::RetryCounters,
    pub last: Option<SemanticProgress>,
}

/// Start or resume (the queue lives in the DB) the semantic pass on the photos
/// a gesture names, gated by the `semantic:v1` stage row in job_policy. No
/// whole-catalog pass: cull evidence matters only for photos being culled.
#[tauri::command]
pub async fn library_semantic_start(paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("no photos to analyze".to_string());
    }
    let database_url = super::library::library_database_url().await?;
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let policy = store
        .job_policy(redlnx_catalog::SEMANTIC_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !policy.enabled {
        // The marker the cull dialog reads to point at Settings > Background jobs.
        return Err("SEMANTIC_DISABLED: semantic stage disabled by job policy".to_string());
    }
    store
        .job_policy_set_user_paused(redlnx_catalog::SEMANTIC_STAGE, false)
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    if control.set_running(true) {
        return Err("semantic pass already running".to_string());
    }
    control.clear_pause();
    tracing::info!(scope = paths.len(), "semantic pass scoped to gesture");

    redlnx_ml::spawn_onnx_inference_thread("library-semantic", move || {
        let control = self::control();
        match run_pass_thread(&database_url, paths) {
            Ok(Some(summary)) => redlnx_common::trace_event!(
                "semantic_pass",
                "scored={} failed={} paused={} img_per_s={}",
                summary.scored,
                summary.failed,
                summary.paused,
                summary.img_per_s
            ),
            Ok(None) => tracing::info!("library semantic stopped before the model load"),
            Err(message) => tracing::error!(error = %message, "library semantic pass failed"),
        }
        control.set_running(false);
    })
    .map_err(|error| {
        control.set_running(false);
        format!("semantic thread: {error}")
    })?;
    Ok(())
}

fn run_pass_thread(
    database_url: &str,
    scope_paths: Vec<String>,
) -> Result<Option<redlnx_app::library_semantic::SemanticPassSummary>, String> {
    let control = control();
    // A pause set while waiting for resources aborts the wait, so the models
    // are never loaded for a stopped job.
    let Some(quota) = redlnx_app::governor::governor().acquire_blocking_until(
        redlnx_app::governor::JobKind::Semantic,
        control.pause_flag(),
    )?
    else {
        return Ok(None);
    };
    if control.pause_requested() {
        return Ok(None);
    }
    // A missing model is not fatal: the rows record which models ran.
    let face_models = super::processing::cull_models::CullFaceModels::load();
    if face_models.detector.is_none() || face_models.eye.is_none() {
        tracing::warn!(status = %face_models.status, "semantic pass runs without a cull face model");
    }
    run_semantic_pass(
        quota,
        database_url,
        face_models.models(),
        &face_models.ids(),
        &SemanticOptions {
            db_batch: 1000,
            max_assets: None,
            scope_paths,
        },
        control.pause_flag(),
        |progress| control.set_last(progress),
    )
    .map(Some)
}

/// Cooperative pause — sticky user stop (idle scheduler never auto-restarts).
#[tauri::command]
pub async fn library_semantic_pause() -> Result<(), String> {
    super::governor::set_job_user_paused(redlnx_catalog::SEMANTIC_STAGE, true).await?;
    control().request_pause();
    Ok(())
}

/// The last pass's coverage + its live snapshot.
#[tauri::command]
pub async fn library_semantic_progress() -> Result<LibrarySemanticStatus, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let retry = store
        .stage_retry_counters(redlnx_catalog::SEMANTIC_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    let last = control.last_cloned();
    let progress = last
        .as_ref()
        .map(|last| redlnx_catalog::EmbeddingProgress {
            done: last.done,
            failed: last.failed,
            pending: (last.total - last.done - last.failed).max(0),
            total: last.total,
            failure_reasons: Default::default(),
        })
        .unwrap_or_default();
    Ok(LibrarySemanticStatus {
        running: control.is_running(),
        progress,
        retry,
        last,
    })
}
