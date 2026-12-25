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

//! Drain native work before Tauri allows process teardown.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

static STARTED: AtomicBool = AtomicBool::new(false);
static DRAINED: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_started() -> bool {
    STARTED.load(Ordering::Acquire)
}

pub(crate) fn request(app: &tauri::AppHandle, api: &tauri::ExitRequestApi, code: Option<i32>) {
    if DRAINED.load(Ordering::Acquire) {
        return;
    }
    api.prevent_exit();
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    tracing::info!("exit requested; draining render and collateral work");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            crate::second_window::close_for_shutdown(&handle);
        })
        .await;
        let state = app.state::<crate::state::AppState>();
        crate::tauri_commands::render_session::shutdown_render_session(&state).await;
        let _ = tauri::async_runtime::spawn_blocking(redlnx_app::collateral_jobs::shutdown).await;
        redlnx_ml::begin_ort_shutdown();
        crate::tauri_commands::library::shutdown_library();
        DRAINED.store(true, Ordering::Release);
        tracing::info!("native render work drained; exiting");
        app.exit(code.unwrap_or(0));
    });
}

/// SIGTERM (a session ending, `kill`), SIGINT (Ctrl+C) and SIGHUP (a closed
/// terminal) take the exit a closed window takes, so the catalog server stops
/// with the app instead of being crash-recovered at the next start. A second
/// signal while that exit drains ends the process at once.
#[cfg(unix)]
pub(crate) fn exit_on_signals(app: &tauri::AppHandle) {
    use tokio::signal::unix::{SignalKind, signal};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            tracing::warn!("termination signals not hooked; a kill skips the clean exit");
            return;
        };
        let mut exiting = false;
        loop {
            tokio::select! {
                _ = term.recv() => {}
                _ = int.recv() => {}
                _ = hup.recv() => {}
            }
            if exiting {
                std::process::exit(1);
            }
            exiting = true;
            tracing::info!("termination signal received; exiting");
            app.exit(0);
        }
    });
}
