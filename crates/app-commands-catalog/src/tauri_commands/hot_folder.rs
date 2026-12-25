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

//! Hot folder: one folder chosen by the user whose new photos are imported in
//! place, developed with a style and exported with the export dialog's
//! settings, on the scheduler tick that runs the auto import. A photo is taken
//! once settled (the auto import's rule) and known by its content (migration
//! 0051), so a repeated tick, a rename or a restart never takes it twice. The
//! export is an export ledger run: an app closed under it resumes it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_app_commands_develop::tauri_commands::export_run;
use redlnx_catalog::fileops_journal::inflight_paths;
use redlnx_catalog::{HotFolder, Store, canonical_path_of, is_ingress_photo, register_paths};
use serde::Serialize;
use tauri::AppHandle;

use super::library_mutations::{LibraryMutationPayload, emit_library_mutation};

/// Watching and not paused, as the last tick or command found it.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// Serializes scheduled ticks and post-fileops rescans.
static TICK_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn is_running() -> bool {
    WATCHING.load(Ordering::Relaxed)
}

#[derive(Debug, Serialize)]
pub struct HotFolderProgress {
    total: i64,
    done: i64,
    /// `running` or `paused`.
    state: &'static str,
    open: bool,
    input_dir: String,
}

#[derive(Debug, Serialize)]
pub struct HotFolderStatus {
    progress: Option<HotFolderProgress>,
}

async fn store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?))
}

#[tauri::command]
pub async fn hot_folder_status() -> Result<HotFolderStatus, String> {
    let store = store().await?;
    let folder = store
        .hot_folder()
        .await
        .map_err(|error| error.to_string())?;
    WATCHING.store(
        folder.as_ref().is_some_and(|folder| !folder.paused),
        Ordering::Relaxed,
    );
    let Some(folder) = folder else {
        return Ok(HotFolderStatus { progress: None });
    };
    let taken = store
        .hot_folder_taken()
        .await
        .map_err(|error| error.to_string())?;
    Ok(HotFolderStatus {
        progress: Some(HotFolderProgress {
            total: taken,
            done: taken,
            state: if folder.paused { "paused" } else { "running" },
            open: true,
            input_dir: folder.input_dir,
        }),
    })
}

/// Watches `input_dir`: its new photos are developed with `style_id` (none
/// keeps their develop) and exported with `request`, the export dialog's
/// arguments without photos. The export folder may not lie in the input
/// folder, where its files would be taken again.
#[tauri::command]
pub async fn hot_folder_start(
    input_dir: String,
    request: serde_json::Value,
    style_id: Option<String>,
    style_strength: Option<f32>,
) -> Result<(), String> {
    let input = std::fs::canonicalize(&input_dir)
        .map_err(|error| format!("hot folder {input_dir}: {error}"))?;
    let output_dir = request
        .get("outputDirectory")
        .and_then(serde_json::Value::as_str)
        .ok_or("hot folder: no export folder")?;
    std::fs::create_dir_all(output_dir).map_err(|error| format!("create {output_dir}: {error}"))?;
    let output = std::fs::canonicalize(output_dir)
        .map_err(|error| format!("export folder {output_dir}: {error}"))?;
    if output.starts_with(&input) {
        return Err("the export folder cannot be inside the hot folder".to_string());
    }
    let store = store().await?;
    // A watched folder above the export folder leaves it out.
    store
        .record_export_destination(output_dir)
        .await
        .map_err(|error| error.to_string())?;
    store
        .hot_folder_set(&HotFolder {
            input_dir: canonical_path_of(Path::new(&input_dir)),
            style_id: style_id.filter(|id| !id.is_empty()),
            style_strength: style_strength.unwrap_or(100.0),
            request,
            paused: false,
        })
        .await
        .map_err(|error| error.to_string())?;
    WATCHING.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn hot_folder_pause() -> Result<(), String> {
    set_paused(true).await
}

#[tauri::command]
pub async fn hot_folder_resume() -> Result<(), String> {
    set_paused(false).await
}

async fn set_paused(paused: bool) -> Result<(), String> {
    store()
        .await?
        .hot_folder_set_paused(paused)
        .await
        .map_err(|error| error.to_string())?;
    WATCHING.store(!paused, Ordering::Relaxed);
    Ok(())
}

/// Stops watching. An export already started runs to its end.
#[tauri::command]
pub async fn hot_folder_stop() -> Result<(), String> {
    store()
        .await?
        .hot_folder_delete()
        .await
        .map_err(|error| error.to_string())?;
    WATCHING.store(false, Ordering::Relaxed);
    Ok(())
}

/// One pass: the settled photos not taken yet are imported, developed and
/// handed to one export. While an export runs they wait for the next tick.
pub async fn hot_folder_tick(app: &AppHandle) -> Result<(), String> {
    let _guard = TICK_LOCK.lock().await;
    let Some(pool) = super::library::library_pool_if_open() else {
        return Ok(());
    };
    let store = Store::new(pool.clone());
    let folder = store
        .hot_folder()
        .await
        .map_err(|error| error.to_string())?;
    WATCHING.store(
        folder.as_ref().is_some_and(|folder| !folder.paused),
        Ordering::Relaxed,
    );
    let Some(folder) = folder.filter(|folder| !folder.paused) else {
        return Ok(());
    };
    if export_run::busy() {
        return Ok(());
    }
    let input_dir = Path::new(&folder.input_dir);
    let inflight = inflight_paths(&super::library_fileops_apply::journal_dir());
    if inflight.contains_dir(input_dir) {
        return Ok(());
    }
    let Some(files) = super::workspace_auto_import::settled_files(input_dir) else {
        return Ok(());
    };
    let seen = store
        .hot_folder_paths()
        .await
        .map_err(|error| error.to_string())?;
    let mut fresh: Vec<(PathBuf, String, String)> = Vec::new();
    for file in files.into_iter().filter(|file| is_ingress_photo(file)) {
        if inflight.contains(&file) {
            continue;
        }
        let path = canonical_path_of(&file);
        if seen.contains(&path) {
            continue;
        }
        let hash = content_hash(&file)?;
        let known = store
            .hot_folder_known(&hash)
            .await
            .map_err(|error| error.to_string())?;
        if known {
            store
                .hot_folder_take(&hash, &path)
                .await
                .map_err(|error| error.to_string())?;
            continue;
        }
        fresh.push((file, path, hash));
    }
    // Re-check active file-operation journals right before registration.
    let inflight_now = inflight_paths(&super::library_fileops_apply::journal_dir());
    fresh.retain(|(file, _, _)| !inflight_now.contains(file));
    if fresh.is_empty() {
        return Ok(());
    }
    let files: Vec<PathBuf> = fresh.iter().map(|(file, _, _)| file.clone()).collect();
    let photos: Vec<String> = fresh.iter().map(|(_, path, _)| path.clone()).collect();
    register_paths(&pool, &files, super::library::exif_probe, |_, _| {})
        .await
        .map_err(|error| format!("hot folder import: {error}"))?;
    let mut payload = LibraryMutationPayload::new("hot-folder");
    payload.folder_paths.push(folder.input_dir.clone());
    payload.timeline = true;
    payload.browse = true;
    emit_library_mutation(app, payload);
    if let Some(style_id) = folder.style_id {
        let plan = super::import_apply::build_plan(
            app,
            style_id,
            photos.clone(),
            Some(folder.style_strength),
            HashMap::new(),
            false,
            false,
        )
        .await?;
        super::import_apply::commit_import_apply(app.clone(), plan.plan).await?;
    }
    // Taken only now: a crash before this point takes them again next launch.
    for (_, path, hash) in &fresh {
        store
            .hot_folder_take(hash, path)
            .await
            .map_err(|error| error.to_string())?;
    }
    tracing::info!(dir = %folder.input_dir, photos = photos.len(), "hot folder export");
    let mut request = folder.request;
    request["photos"] = serde_json::json!(photos);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = export_run::run_export(app, request).await {
            tracing::warn!(%error, "hot folder export failed");
        }
    });
    Ok(())
}

fn content_hash(file: &Path) -> Result<String, String> {
    let mut hasher = blake3::Hasher::new();
    std::fs::File::open(file)
        .and_then(|mut source| std::io::copy(&mut source, &mut hasher))
        .map_err(|error| format!("read {}: {error}", file.display()))?;
    Ok(hasher.finalize().to_hex().to_string())
}
