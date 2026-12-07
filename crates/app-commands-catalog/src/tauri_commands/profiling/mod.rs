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

use crate::logging::log_info;
use crate::state::AppState;
use crate::types::RuntimeSettings;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::State;

pub(crate) mod pack;

pub use pack::{get_training_snapshot, refresh_personal_in_background, train_style_pack};

use redlnx_app::governor::{ForegroundLease, GovernorSettings, JobKind, Quota, governor};

/// RAII guard for the one foreground training pass of a training command: the
/// Governor foreground lease (idle scheduler parked) and the
/// Training quota (GPU token for the whole pass plus the resource budget).
/// Dropping it releases both on every exit path, panic unwind included.
pub struct TrainingForeground {
    _lease: ForegroundLease,
    quota: Quota,
}

impl TrainingForeground {
    /// The deep-pass worker budget the profiling ladder sizes its sessions and
    /// consumers from, via the `RuntimeSettings` handed to it.
    pub fn decode_workers(&self) -> usize {
        self.quota.decode_workers
    }
}

/// Foreground-training entry of a training command: (1) mark the
/// Governor foreground first, so the idle scheduler opens no new background
/// work; (2) ask running background jobs to pause at their next batch/file
/// boundary; (3) wait, bounded, for the in-flight batch to drain; (4) take the
/// Training quota (GPU token and full core budget; `acquire` also waits out a
/// GPU batch a background job still holds). Dropping the guard does not
/// restart the parked jobs: the idle policy resumes them.
pub async fn acquire_training_foreground(
    settings: &RuntimeSettings,
    cancelled: &AtomicBool,
) -> Result<TrainingForeground, String> {
    let lease = governor()
        .try_enter_foreground()
        .ok_or_else(|| "a foreground training pass is already active".to_string())?;

    // System park, not the user pause: the idle scheduler resumes these stages
    // after training, and the sticky user-stop flag stays as the user set it.
    super::library_ingest::library_ingest_park();
    super::library_previews::library_previews_park();
    super::library_fingerprint::library_fingerprint_park();
    super::library_semantic::library_semantic_park();
    super::library_faces::library_faces_park();
    let parked = wait_for_background_drain(cancelled).await?;

    // Push the current tuning so the quota reflects the user's worker/batch
    // choice, then take the Training quota. `acquire` blocks on the single GPU
    // token, so any in-flight GPU batch a background job holds drains here.
    governor().configure(GovernorSettings::from_runtime(settings));
    let quota = governor().acquire(JobKind::Training).await;
    let contract_limit = redlnx_engine::feature_io::training_feature_io_limit(
        quota.decode_workers,
        settings.hdd_safe,
    );
    let io_limit = redlnx_engine::feature_io::configure_feature_io_gate(contract_limit);
    log_info(format!(
        "training foreground acquired: budget={} io_limit={} gpu_batch={} hdd_safe={} background_parked=[{}]",
        quota.decode_workers, io_limit, quota.gpu_batch, settings.hdd_safe, parked
    ));

    Ok(TrainingForeground {
        _lease: lease,
        quota,
    })
}

/// Wait up to ~5 s, polling, for each parked background job to reach its
/// batch/file boundary. Returns what was running, for the run diagnostics.
pub(crate) async fn wait_for_background_drain(cancelled: &AtomicBool) -> Result<String, String> {
    let running_now = || {
        let mut names: Vec<&'static str> = Vec::new();
        if super::library_ingest::is_running() {
            names.push("ingest");
        }
        if super::library_previews::is_running() {
            names.push("previews");
        }
        if super::library_fingerprint::is_running() {
            names.push("fingerprint");
        }
        if super::library_faces::is_recognize_running() {
            names.push("faces");
        }
        names
    };
    let parked = running_now().join(",");
    for _ in 0..50 {
        let running = running_now();
        if running.is_empty() {
            return Ok(if parked.is_empty() {
                "none".to_string()
            } else {
                parked
            });
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err(format!(
                "cancelled while waiting for background drain: {}",
                running.join(",")
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(format!(
        "background jobs failed to drain: {}",
        running_now().join(",")
    ))
}

#[tauri::command]
pub fn cancel_xmp_profiling(state: State<'_, AppState>) {
    state.profiling_cancelled.store(true, Ordering::Relaxed);
    state.profiling_paused.store(false, Ordering::Relaxed);
}

#[tauri::command]
pub fn pause_xmp_profiling(state: State<'_, AppState>, app: tauri::AppHandle) {
    state.profiling_paused.store(true, Ordering::Relaxed);
    pack::publish_pause(&app, true);
}

#[tauri::command]
pub fn resume_xmp_profiling(state: State<'_, AppState>, app: tauri::AppHandle) {
    state.profiling_paused.store(false, Ordering::Relaxed);
    pack::publish_pause(&app, false);
}

pub fn current_runtime_settings(state: &State<'_, AppState>) -> Result<RuntimeSettings, String> {
    state
        .runtime_settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|e| e.to_string())
}
