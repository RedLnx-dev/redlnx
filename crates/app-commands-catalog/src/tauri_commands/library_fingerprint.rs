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

//! Fingerprint-backfill commands, the one-time catalog indexing behind the
//! library status bus. As in `library_ingest`, the queue and the pass live in
//! `redlnx_catalog::fingerprint`; this layer owns the worker thread, the pause
//! flag and the `library-fingerprint-progress` window events. The pass is
//! resumable per asset.

use redlnx_catalog::{FingerprintPassProgress, FingerprintProgress, PgPool, Store};
use serde::Serialize;
use tauri::{Emitter, Manager};

use super::job_control::JobControl;

const PROGRESS_EVENT: &str = "library-fingerprint-progress";

fn control() -> &'static JobControl<FingerprintPassProgress> {
    static CONTROL: JobControl<FingerprintPassProgress> = JobControl::new();
    &CONTROL
}

/// Whether the backfill is currently running (jobs panel / scheduler).
pub(crate) fn is_running() -> bool {
    control().is_running()
}

/// System park for foreground training: stop at the next file boundary without
/// recording a user stop, so the idle scheduler resumes the backfill after.
pub(crate) fn library_fingerprint_park() {
    control().request_pause();
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryFingerprintStatus {
    pub running: bool,
    pub progress: FingerprintProgress,
    /// Failure counters: in retry, permanent, retry cap exhausted.
    pub retry: redlnx_catalog::RetryCounters,
    pub last: Option<FingerprintPassProgress>,
}

/// Start or resume (the queue state lives in the DB) the fingerprint backfill.
/// The pass ends when the queue is exhausted; the scan also chains it for new
/// or drifted rows, so this command is the resume/retry button.
#[tauri::command]
pub async fn library_fingerprint_start(app: tauri::AppHandle) -> Result<(), String> {
    super::governor::set_job_user_paused(redlnx_catalog::FINGERPRINT_STAGE, false).await?;
    let database_url = super::library::library_database_url().await?;
    start_backfill(app, database_url)
}

/// Spawn the backfill worker thread (a second call while running is an error
/// for the command, a no-op for the post-scan chain). At clean exhaustion (not
/// paused, queue drained) the worker runs the `relink_sweep`, folding
/// moved-file duplicates back onto their assets: scan, backfill, sweep.
pub(crate) fn start_backfill(app: tauri::AppHandle, database_url: String) -> Result<(), String> {
    let control = control();
    if control.set_running(true) {
        return Err("fingerprint backfill already running".to_string());
    }
    control.clear_pause();

    std::thread::Builder::new()
        .name("library-fingerprint".to_string())
        .spawn(move || {
            let control = self::control();
            let result = run_pass_thread(&database_url, &app);
            match result {
                Ok(summary) => redlnx_common::trace_event!("fingerprint_pass", "hashed={} failed={} paused={} img_per_s={} collections_reemitted={} variant_carrier_events={} variant_carrier_deferred={}", summary.hashed, summary.failed, summary.paused, summary.img_per_s, summary.collections_reemitted, summary.variant_carrier_events, summary.variant_carrier_deferred),
                Err(message) => {
                    tracing::error!(error = %message, "library fingerprint backfill failed");
                    let _ = app.emit(
                        PROGRESS_EVENT,
                        serde_json::json!({ "phase": "error", "message": message }),
                    );
                }
            }
            control.set_running(false);
        })
        .map_err(|error| {
            control.set_running(false);
            format!("fingerprint thread: {error}")
        })?;
    Ok(())
}

/// Body of the worker thread: the pass runs on the JobRunner
/// (`redlnx_app::library_fingerprint`), hashing in parallel with the Governor
/// quota's workers.
fn run_pass_thread(
    database_url: &str,
    app: &tauri::AppHandle,
) -> Result<redlnx_catalog::FingerprintPassSummary, String> {
    let control = self::control();
    let summary = redlnx_app::library_fingerprint::run_fingerprint_pass(
        database_url,
        Some(super::library_collections::collections_dir()),
        app.state::<crate::state::AppState>()
            .collateral_placement()?,
        &redlnx_app::library_fingerprint::FingerprintPassOptions::default(),
        control.pause_flag(),
        |progress| {
            control.set_last(progress.clone());
            let _ = app.emit(PROGRESS_EVENT, &progress);
        },
    )?;
    // Own pool/runtime for the sweep leg only (sqlx 0.9 worker-pinning).
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("fingerprint runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("fingerprint pool: {error}"))?;
    let store = Store::new(pool.clone());
    // At clean exhaustion (never on pause) the source-aware reconciliation runs
    // first, so catalog provenance, variants and every live/dead file row
    // survive; the narrower relink sweep then folds the remaining moved-file
    // duplicates that have no external source.
    if !summary.paused {
        let source_reconcile = runtime
            .block_on(store.reconcile_catalog_source_assets())
            .map_err(|error| format!("catalog source reconcile: {error}"))?;
        let sweep = runtime
            .block_on(store.relink_sweep())
            .map_err(|error| format!("relink sweep: {error}"))?;
        tracing::info!(
            merged = sweep.merged,
            inspected = sweep.inspected,
            "post-backfill relink sweep finished"
        );
        runtime
            .block_on(
                store.emit_all_catalog_source_files(&super::library_collections::collections_dir()),
            )
            .map_err(|error| format!("emit catalog source files: {error}"))?;
        let _ = app.emit(
            PROGRESS_EVENT,
            serde_json::json!({
                "phase": "sweep",
                "merged": sweep.merged,
                "inspected": sweep.inspected,
                "sourceMerged": source_reconcile.merged_assets,
                "sourceConflicts": source_reconcile.conflicts,
            }),
        );
    }
    runtime.block_on(pool.close());
    Ok(summary)
}

/// Cooperative pause: the file being hashed finishes, everything hashed is in
/// the DB. A user stop is sticky: the idle scheduler does not restart the
/// backfill until the user does (`library_fingerprint_start`).
#[tauri::command]
pub async fn library_fingerprint_pause() -> Result<(), String> {
    super::governor::set_job_user_paused(redlnx_catalog::FINGERPRINT_STAGE, true).await?;
    control().request_pause();
    Ok(())
}

/// Queue coverage + the last live snapshot, for the status bus.
#[tauri::command]
pub async fn library_fingerprint_progress() -> Result<LibraryFingerprintStatus, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let progress = store
        .fingerprint_progress()
        .await
        .map_err(|error| error.to_string())?;
    let retry = store
        .stage_retry_counters(redlnx_catalog::FINGERPRINT_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    Ok(LibraryFingerprintStatus {
        running: control.is_running(),
        progress,
        retry,
        last: control.last_cloned(),
    })
}
