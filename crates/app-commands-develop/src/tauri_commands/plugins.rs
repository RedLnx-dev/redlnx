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

use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn plugin_list() -> Result<Vec<redlnx_app::plugins::PluginInfo>, String> {
    tauri::async_runtime::spawn_blocking(redlnx_app::plugins::list)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn plugin_browser_index() -> Result<redlnx_app::plugins::PluginIndex, String> {
    tauri::async_runtime::spawn_blocking(redlnx_app::plugins::index)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn plugin_install(
    app: AppHandle,
    plugin_id: Option<String>,
    folder: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || match (plugin_id, folder) {
        (Some(id), None) => redlnx_app::plugins::install_curated(&id, &|progress| {
            let _ = app.emit("plugin-install-progress", progress);
        }),
        (None, Some(folder)) => redlnx_app::plugins::install_folder(std::path::Path::new(&folder)),
        _ => Err("choose a curated plugin or an installation folder".into()),
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn plugin_consent(plugin_id: String, manifest_hash: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        redlnx_app::plugins::consent(&plugin_id, &manifest_hash)
    })
    .await
    .map_err(|error| error.to_string())?
}
