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

use crate::logging::{log_error, log_info};
use crate::state::AppState;
use redlnx_catalog::system_media_watcher;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub fn spawn_media_watcher(app: AppHandle) {
    if let Err(error) = std::thread::Builder::new()
        .name("media-watcher".to_string())
        .spawn(move || {
            let mut watcher = system_media_watcher();
            loop {
                match watcher.poll() {
                    Ok(events) => {
                        for event in events {
                            let (enabled, suppressed) = {
                                let state = app.state::<AppState>();
                                match state.runtime_settings.lock() {
                                    Ok(settings) => (
                                        settings.media_watcher_enabled,
                                        settings
                                            .suppressed_media_devices
                                            .contains(&event.device_id),
                                    ),
                                    Err(error) => {
                                        log_error(format!(
                                            "media watcher settings lock failed: {error}"
                                        ));
                                        continue;
                                    }
                                }
                            };
                            if !enabled || suppressed {
                                continue;
                            }
                            log_info(format!(
                                "media inserted mount='{}' label='{}' capacity={} device_id='{}'",
                                event.mount_path.display(),
                                event.label,
                                event.capacity,
                                event.device_id
                            ));
                            if let Err(error) = app.emit("media-inserted", &event) {
                                log_error(format!("media-inserted emit failed: {error}"));
                            }
                        }
                    }
                    Err(error) => log_error(format!("media watcher poll failed: {error}")),
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        })
    {
        log_error(format!("media watcher spawn failed: {error}"));
    }
}
