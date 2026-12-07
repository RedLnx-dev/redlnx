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

use std::path::{Path, PathBuf};

use redlnx_app::catalog_dir;
use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::{
    BACKUP_EXT, BackupEstimate, BackupManifest, BackupReport, BackupSources, RestoreMode,
    RestoreReport, create_backup, estimate_backup, inspect_backup, read_backup_manifest,
    restore_backup,
};
use redlnx_common::StyleLibrary;
use tauri::State;

use crate::state::AppState;

pub const CATALOG_BACKUP_STAGE: &str = "catalog_backup";
const SCHEDULE_INTERVAL_DAYS: i64 = 7;

fn sources(state: &AppState) -> BackupSources {
    BackupSources::new(
        super::library_collections::collections_dir(),
        state.style_library_path.clone(),
    )
    .named(catalog_dir::name_of(&catalog_dir::dir()))
}

/// A backup goes into the catalog's backups folder (`catalog_dir::backups_dir`)
/// unless the user picks another; the bundle is named after the catalog and
/// the day.
fn selected_path(destination: Option<String>) -> PathBuf {
    destination
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(catalog_dir::backups_dir)
}

#[tauri::command]
pub async fn catalog_backup_estimate(
    destination: Option<String>,
    state: State<'_, AppState>,
) -> Result<BackupEstimate, String> {
    let pool = super::library::library_pool().await?;
    estimate_backup(&pool, &selected_path(destination), &sources(&state))
        .await
        .map_err(|error| error.to_string())
}

/// `remember`: the chosen folder becomes the catalog's backups folder, the
/// scheduled backups' too.
#[tauri::command]
pub async fn catalog_backup_create(
    destination: Option<String>,
    remember: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BackupReport, String> {
    let _quota = governor().acquire(JobKind::CatalogBackup).await;
    let pool = super::library::library_pool().await?;
    let destination = selected_path(destination);
    let report = create_backup(&pool, &destination, &sources(&state))
        .await
        .map_err(|error| error.to_string())?;
    if remember.unwrap_or(false) {
        catalog_dir::set_backups_dir(&destination)?;
    }
    Ok(report)
}

/// Parses the whole bundle to validate it: on the blocking pool.
#[tauri::command]
pub async fn catalog_backup_inspect(path: String) -> Result<BackupManifest, String> {
    tauri::async_runtime::spawn_blocking(move || inspect_backup(Path::new(&path)))
        .await
        .map_err(|error| format!("backup inspect task: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn catalog_backup_restore(
    path: String,
    mode: RestoreMode,
    state: State<'_, AppState>,
) -> Result<RestoreReport, String> {
    let _quota = governor().acquire(JobKind::CatalogBackup).await;
    let pool = super::library::library_pool().await?;
    let report = restore_backup(&pool, Path::new(&path), &sources(&state), mode)
        .await
        .map_err(|error| error.to_string())?;
    if state.style_library_path.exists() {
        let restored = StyleLibrary::load(&state.style_library_path)
            .map_err(|error| format!("restored style library is invalid: {error}"))?;
        let mut library = state
            .style_library
            .lock()
            .map_err(|error| error.to_string())?;
        *library = restored;
    }
    Ok(report)
}

pub async fn run_scheduled_backup(state: &AppState) -> Result<bool, String> {
    let destination = catalog_dir::backups_dir();
    if !scheduled_backup_due(&destination) {
        return Ok(false);
    }
    let _quota = governor().acquire(JobKind::CatalogBackup).await;
    let pool = super::library::library_pool().await?;
    create_backup(&pool, &destination, &sources(state))
        .await
        .map_err(|error| error.to_string())?;
    Ok(true)
}

/// Due when the newest bundle in `dir` is a week old, or there is none.
fn scheduled_backup_due(dir: &Path) -> bool {
    let newest = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(BACKUP_EXT))
        })
        .filter_map(|path| read_backup_manifest(&path).ok())
        .map(|manifest| manifest.created_at)
        .max();
    newest.is_none_or(|created| {
        chrono::Utc::now() - created >= chrono::Duration::days(SCHEDULE_INTERVAL_DAYS)
    })
}
