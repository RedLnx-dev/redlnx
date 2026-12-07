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

use std::sync::Mutex;
use std::time::{Duration, Instant};

use redlnx_catalog::FolderTreeTotals;
use tauri::Emitter;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferState {
    source: String,
    destination: String,
    phase: &'static str,
    bytes_transferred: u64,
    total_bytes: u64,
    bytes_per_second: u64,
    files_transferred: usize,
    total_files: usize,
}

pub(super) struct TransferProgress {
    app: tauri::AppHandle,
    /// The state, its last emission, and when the current phase started.
    state: Mutex<(TransferState, Instant, Instant)>,
}

impl TransferProgress {
    pub(super) fn new(
        app: tauri::AppHandle,
        source: String,
        destination: String,
        totals: FolderTreeTotals,
    ) -> Self {
        let progress = Self {
            app,
            state: Mutex::new((
                TransferState {
                    source,
                    destination,
                    phase: "copying",
                    bytes_transferred: 0,
                    total_bytes: totals.bytes,
                    bytes_per_second: 0,
                    files_transferred: 0,
                    total_files: totals.files,
                },
                Instant::now(),
                Instant::now(),
            )),
        };
        progress.phase("copying");
        progress
    }

    pub(super) fn advance(&self, bytes: u64, files: usize) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.0.bytes_transferred += bytes;
        state.0.files_transferred += files;
        if state.1.elapsed() < Duration::from_millis(100)
            && state.0.files_transferred < state.0.total_files
        {
            return;
        }
        state.0.bytes_per_second =
            (state.0.bytes_transferred as f64 / state.2.elapsed().as_secs_f64().max(0.001)) as u64;
        state.1 = Instant::now();
        let _ = self.app.emit("library-folder-move-progress", &state.0);
    }

    pub(super) fn phase(&self, phase: &'static str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.0.phase = phase;
        state.0.bytes_per_second = 0;
        let _ = self.app.emit("library-folder-move-progress", &state.0);
    }

    /// Start a phase that counts the same files again from zero, such as the
    /// removal of the originals after their copies.
    pub(super) fn restart(&self, phase: &'static str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.0.phase = phase;
        state.0.bytes_transferred = 0;
        state.0.files_transferred = 0;
        state.0.bytes_per_second = 0;
        state.2 = Instant::now();
        let _ = self.app.emit("library-folder-move-progress", &state.0);
    }
}
