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

//! The catalog folder from the UI: where it is, open another, make a new one,
//! move it. Each change takes effect on a restart (`redlnx_app::catalog_dir`).

use std::path::Path;

use redlnx_app::catalog_dir;
use tauri::Emitter;

const MOVE_PROGRESS_EVENT: &str = "catalog-move-progress";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStatus {
    /// The catalog of this run, when one is open.
    pub path: Option<String>,
    pub name: Option<String>,
    /// Where the last catalog was, when it was not found there.
    pub missing: Option<String>,
    /// Where a new catalog goes unless the user picks another place.
    pub default_parent: String,
    /// What `candidate`, a folder the user is about to use, risks as the
    /// home of a catalog (cloud sync, disk format).
    pub candidate: Option<catalog_dir::Placement>,
    /// Where backups of the open catalog go, and whether that is its own disk.
    pub backups_dir: Option<String>,
    pub backups_beside_catalog: bool,
}

/// `candidate`: a folder a catalog may be created in, moved into or opened
/// from, told about before the gesture restarts the app. The placements read
/// the mounted volumes: off the main thread.
#[tauri::command]
pub async fn catalog_status(candidate: Option<String>) -> Result<CatalogStatus, String> {
    tauri::async_runtime::spawn_blocking(move || status(candidate))
        .await
        .map_err(|error| format!("catalog status task: {error}"))
}

fn status(candidate: Option<String>) -> CatalogStatus {
    let root = catalog_dir::root();
    CatalogStatus {
        candidate: candidate
            .filter(|path| !path.trim().is_empty())
            .map(|path| catalog_dir::placement(Path::new(path.trim()))),
        backups_dir: root
            .is_some()
            .then(|| catalog_dir::backups_dir().to_string_lossy().into_owned()),
        backups_beside_catalog: catalog_dir::backups_beside_catalog(),
        name: root.as_deref().map(catalog_dir::name_of),
        path: root
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned()),
        missing: root
            .is_none()
            .then(catalog_dir::pointed)
            .flatten()
            .map(|path| path.to_string_lossy().into_owned()),
        default_parent: catalog_dir::default_parent().to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub fn catalog_open(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let path = Path::new(path.trim());
    if catalog_dir::root().as_deref() == Some(path) {
        return Ok(());
    }
    catalog_dir::open(path)?;
    super::app_control::restart_app(app);
    Ok(())
}

/// A new catalog copies the user's assets (style library, camera profiles):
/// gigabytes, off the main thread.
#[tauri::command]
pub async fn catalog_create(
    app: tauri::AppHandle,
    parent: String,
    name: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        catalog_dir::create(Path::new(parent.trim()), &name)
    })
    .await
    .map_err(|error| format!("catalog create task: {error}"))??;
    super::app_control::restart_app(app);
    Ok(())
}

/// The workspace this catalog was made from, still to be imported.
#[tauri::command]
pub fn catalog_pending_workspace() -> Option<String> {
    catalog_dir::root()?;
    let path = catalog_dir::pending_workspace_path();
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn catalog_pending_workspace_done() -> Result<(), String> {
    match std::fs::remove_file(catalog_dir::pending_workspace_path()) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// The store stops first, so its files are copied closed; from then on this
/// run has no catalog, whether the move lands or not, and ends in a restart.
#[tauri::command]
pub async fn catalog_move(app: tauri::AppHandle, parent: String) -> Result<(), String> {
    super::library::shutdown_library();
    let events = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // A catalog holds a file per preview: one event per percent, not per file.
        let mut shown = u64::MAX;
        catalog_dir::move_into(Path::new(parent.trim()), &mut |progress| {
            let percent = progress.done * 100 / progress.total.max(1);
            if percent != shown {
                shown = percent;
                let _ = events.emit(MOVE_PROGRESS_EVENT, progress);
            }
        })
    })
    .await
    .map_err(|error| format!("catalog move task: {error}"))??;
    super::app_control::restart_app(app);
    Ok(())
}
