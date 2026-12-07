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

// SPDX-License-Identifier: AGPL-3.0-only
//
// The export run as System status shows and drives it: the run this process is
// running, or else the last one in the ledger; pause, resume and stop; and the
// resume of the runs the app was closed under.

use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_catalog::{ExportRun, ExportRunState, Store};
use serde::Serialize;
use tauri::AppHandle;

use super::raster_export_multi::{
    CURRENT_RUN, MultiExportRequest, control, multi_export_cancel, run_request,
};

#[derive(Debug, Serialize)]
pub struct ExportRunProgress {
    total: usize,
    done: usize,
    failed: usize,
    pending: usize,
    /// `running`, `paused`, `interrupted` (the app was closed under it) or `done`.
    state: &'static str,
    /// The run can be resumed, paused or stopped.
    open: bool,
    /// The run is in this process.
    live: bool,
}

#[derive(Debug, Serialize)]
pub struct ExportRunStatus {
    progress: Option<ExportRunProgress>,
    error: Option<String>,
}

/// An export is rendering in this process (not paused).
pub fn is_running() -> bool {
    control().is_running() && !control().pause_requested()
}

fn current_run() -> Option<uuid::Uuid> {
    CURRENT_RUN.lock().ok().and_then(|run| *run)
}

async fn store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?))
}

/// The newest run still to finish.
async fn open_run(store: &Store) -> Result<Option<ExportRun>, String> {
    Ok(store
        .export_runs_open()
        .await
        .map_err(|error| error.to_string())?
        .pop())
}

#[tauri::command]
pub async fn export_run_status() -> Result<ExportRunStatus, String> {
    if control().is_running() {
        let last = control().last_cloned();
        let (total, done, failed) = last
            .map(|last| (last.total, last.completed, last.failed))
            .unwrap_or_default();
        return Ok(ExportRunStatus {
            progress: Some(ExportRunProgress {
                total,
                done,
                failed,
                pending: total.saturating_sub(done + failed),
                state: if control().pause_requested() {
                    "paused"
                } else {
                    "running"
                },
                open: true,
                live: true,
            }),
            error: None,
        });
    }
    let store = store().await?;
    let run = match open_run(&store).await? {
        Some(run) => Some(run),
        None => store
            .export_run_latest()
            .await
            .map_err(|error| error.to_string())?,
    };
    let Some(run) = run else {
        return Ok(ExportRunStatus {
            progress: None,
            error: None,
        });
    };
    let (total, done, failed) = (
        run.total as usize,
        run.written as usize,
        run.failed as usize,
    );
    Ok(ExportRunStatus {
        progress: Some(ExportRunProgress {
            total,
            done,
            failed,
            pending: total.saturating_sub(done + failed),
            state: match run.state {
                ExportRunState::Running => "interrupted",
                ExportRunState::Paused => "paused",
                ExportRunState::Stopped | ExportRunState::Done => "done",
            },
            open: matches!(run.state, ExportRunState::Running | ExportRunState::Paused),
            live: false,
        }),
        error: run.error,
    })
}

/// Pauses or resumes the run in this process; the pause is kept with the run,
/// so a run paused when the app closes waits for the user.
pub(super) async fn pause_running(paused: bool) {
    if paused {
        control().request_pause();
    } else {
        control().clear_pause();
    }
    let Some(run) = current_run() else {
        return;
    };
    let state = if paused {
        ExportRunState::Paused
    } else {
        ExportRunState::Running
    };
    let recorded: Result<(), String> = async {
        store()
            .await?
            .export_run_set_state(run, state, None)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    if let Err(error) = recorded {
        tracing::warn!(%run, %error, "export pause not recorded");
    }
}

#[tauri::command]
pub async fn export_run_pause() -> Result<(), String> {
    if control().is_running() {
        pause_running(true).await;
        return Ok(());
    }
    let store = store().await?;
    if let Some(run) = open_run(&store).await? {
        store
            .export_run_set_state(run.id, ExportRunState::Paused, run.error.as_deref())
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Resumes the paused run in this process, or else runs the newest open run
/// again for the files it has not written.
#[tauri::command]
pub async fn export_run_resume(app: AppHandle) -> Result<(), String> {
    if control().is_running() {
        pause_running(false).await;
        return Ok(());
    }
    let run = open_run(&store().await?)
        .await?
        .ok_or("no export to resume")?;
    let request = request_of(&run)?;
    tauri::async_runtime::spawn(resume(app, run.id, request));
    Ok(())
}

/// Stops the run in this process, or else closes the newest open run and
/// removes the partial files it left.
#[tauri::command]
pub async fn export_run_stop() -> Result<(), String> {
    if multi_export_cancel() {
        return Ok(());
    }
    let store = store().await?;
    let Some(run) = open_run(&store).await? else {
        return Ok(());
    };
    let items = store
        .export_run_items(run.id)
        .await
        .map_err(|error| error.to_string())?;
    for output in items
        .iter()
        .filter(|item| item.fingerprint.is_none())
        .filter_map(|item| item.output_path.as_deref())
    {
        let _ = std::fs::remove_file(redlnx_app::export_run::partial_path(output.as_ref()));
    }
    store
        .export_run_set_state(run.id, ExportRunState::Stopped, None)
        .await
        .map_err(|error| error.to_string())
}

/// The runs a closed app left running resume once per launch, oldest first, at
/// the first scheduler tick that finds the catalog open and no export running.
/// A run the user paused waits.
pub async fn resume_interrupted(app: &AppHandle) -> Result<(), String> {
    static CHECKED: AtomicBool = AtomicBool::new(false);
    if CHECKED.load(Ordering::SeqCst) || control().is_running() {
        return Ok(());
    }
    let Some(pool) = super::library::library_pool_if_open() else {
        return Ok(());
    };
    CHECKED.store(true, Ordering::SeqCst);
    let runs: Vec<_> = Store::new(pool)
        .export_runs_open()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|run| run.state == ExportRunState::Running)
        .filter_map(|run| request_of(&run).ok().map(|request| (run.id, request)))
        .collect();
    if runs.is_empty() {
        return Ok(());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for (run, request) in runs {
            resume(app.clone(), run, request).await;
        }
    });
    Ok(())
}

/// An export is in this process, paused or not.
pub fn busy() -> bool {
    control().is_running()
}

/// Runs an export from its wire form (the export dialog's arguments) as a new
/// ledger run.
pub async fn run_export(app: AppHandle, request: serde_json::Value) -> Result<(), String> {
    let request: MultiExportRequest =
        serde_json::from_value(request).map_err(|error| format!("export request: {error}"))?;
    run_request(app, request, None).await.map(|_| ())
}

fn request_of(run: &ExportRun) -> Result<MultiExportRequest, String> {
    serde_json::from_value(run.request.clone())
        .map_err(|error| format!("unreadable export run {}: {error}", run.id))
}

async fn resume(app: AppHandle, run: uuid::Uuid, request: MultiExportRequest) {
    tracing::info!(%run, photos = request.photos.len(), "export run resuming");
    if let Err(error) = run_request(app, request, Some(run)).await {
        tracing::warn!(%run, %error, "export run resume failed");
    }
}
