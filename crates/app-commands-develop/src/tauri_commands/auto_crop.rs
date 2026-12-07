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

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use redlnx_app::auto_crop::{AutoCropModels, decode_auto_crop_input};
use redlnx_app::governor::{Activity, JobKind, governor};
use redlnx_catalog::{AUTO_CROP_STAGE, JobSchedule, Store};
use redlnx_engine::auto_crop::{AUTO_CROP_ALGORITHM_VERSION, AutoCropSuggestion};

static IDLE_RUNNING: AtomicBool = AtomicBool::new(false);

fn memory_cache() -> &'static Mutex<HashMap<String, AutoCropSuggestion>> {
    static CACHE: OnceLock<Mutex<HashMap<String, AutoCropSuggestion>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn working_set() -> &'static Mutex<Vec<String>> {
    static PATHS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    PATHS.get_or_init(|| Mutex::new(Vec::new()))
}

fn compute_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[tauri::command]
pub async fn auto_crop_suggest(photo_path: String) -> Result<AutoCropSuggestion, String> {
    let mut suggestions = ensure_auto_crops(std::slice::from_ref(&photo_path)).await?;
    suggestions
        .remove(&photo_path)
        .ok_or_else(|| "auto-crop suggestion was not produced".to_string())
}

#[tauri::command]
pub fn auto_crop_set_working_set(paths: Vec<String>) {
    let mut unique = paths
        .into_iter()
        .filter(|path| !path.trim().is_empty())
        .collect::<Vec<_>>();
    unique.sort();
    unique.dedup();
    if let Ok(mut current) = working_set().lock() {
        *current = unique;
    }
}

pub async fn maybe_start_idle() -> Result<(), String> {
    if IDLE_RUNNING.load(Ordering::Acquire) {
        return Ok(());
    }
    let paths = working_set()
        .lock()
        .map_err(|_| "auto-crop working-set lock poisoned".to_string())?
        .clone();
    if paths.is_empty() {
        return Ok(());
    }
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let policy = store
        .job_policy(AUTO_CROP_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !policy.enabled || policy.user_paused || policy.schedule != JobSchedule::Idle {
        return Ok(());
    }
    let progress = store
        .auto_crop_progress_scoped(&paths)
        .await
        .map_err(|error| error.to_string())?;
    if progress.pending == 0
        || IDLE_RUNNING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Ok(());
    }
    tauri::async_runtime::spawn(async move {
        let result = resolve_auto_crops(&paths, true).await;
        if let Err(error) = result {
            tracing::error!(target: "redlnx_app::auto_crop", %error, "idle auto-crop backfill failed");
        }
        IDLE_RUNNING.store(false, Ordering::Release);
    });
    Ok(())
}

pub(crate) async fn ensure_auto_crops(
    paths: &[String],
) -> Result<HashMap<String, AutoCropSuggestion>, String> {
    resolve_auto_crops(paths, false).await
}

async fn resolve_auto_crops(
    paths: &[String],
    idle: bool,
) -> Result<HashMap<String, AutoCropSuggestion>, String> {
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let _compute = compute_lock().lock().await;
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let mut suggestions = HashMap::new();

    if let Ok(cache) = memory_cache().lock() {
        for path in paths {
            if let Some(suggestion) = cache.get(path) {
                suggestions.insert(path.clone(), suggestion.clone());
            }
        }
    }

    let unresolved = paths
        .iter()
        .filter(|path| !suggestions.contains_key(*path))
        .cloned()
        .collect::<Vec<_>>();
    if !unresolved.is_empty() {
        let persisted = store
            .auto_crops_by_paths(&unresolved)
            .await
            .map_err(|error| error.to_string())?;
        for row in persisted {
            let Ok(suggestion) = serde_json::from_value::<AutoCropSuggestion>(row.suggestion)
            else {
                continue;
            };
            if suggestion.algorithm_version == AUTO_CROP_ALGORITHM_VERSION {
                suggestions.insert(row.path, suggestion);
            }
        }
    }

    let missing = paths
        .iter()
        .filter(|path| !suggestions.contains_key(*path))
        .cloned()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        let policy = store
            .job_policy(AUTO_CROP_STAGE)
            .await
            .map_err(|error| error.to_string())?;
        if !policy.enabled {
            return Err("auto-crop is disabled by job policy".to_string());
        }
        let compute_paths = missing.clone();
        let computed = tauri::async_runtime::spawn_blocking(move || {
            let batch = || -> Result<_, String> {
                let governor = governor();
                let models = governor
                    .acquire_blocking(JobKind::AutoCrop)?
                    .run(|quota| AutoCropModels::load_with_cpu_threads(quota.onnx_cpu_threads()))?;
                let mut rows = Vec::with_capacity(compute_paths.len());
                for path in compute_paths {
                    // The backfill hands the machine back when the user returns;
                    // the next idle tick resumes it.
                    if idle && governor.activity() != Activity::Idle {
                        break;
                    }
                    // The decode, from a NAS too, runs before the device token,
                    // which covers one photo's model work.
                    let image = decode_auto_crop_input(Path::new(&path))?;
                    let suggestion = governor
                        .acquire_blocking(JobKind::AutoCrop)?
                        .run(|_| models.suggest(&image, Path::new(&path)))?;
                    rows.push((path, suggestion));
                }
                Ok((models.execution_provider, models.model_hash, rows))
            };
            let result = batch();
            // BiRefNet draws one raster per photo: once the batch has its
            // crops the session goes, unless a mask pass still holds it.
            redlnx_app::auto_crop::release_idle_subject_model();
            result
        })
        .await
        .map_err(|error| format!("auto-crop worker failed: {error}"))??;
        let (provider, model_hash, rows) = computed;
        tracing::info!(
            target: "redlnx_app::auto_crop",
            count = rows.len(),
            %provider,
            "auto-crop inference batch completed"
        );
        for (path, suggestion) in rows {
            let json = serde_json::to_value(&suggestion)
                .map_err(|error| format!("serialize auto-crop: {error}"))?;
            let persisted = store
                .upsert_auto_crop_by_path(&path, &json, &model_hash)
                .await
                .map_err(|error| error.to_string())?;
            if !persisted {
                tracing::debug!(
                    target: "redlnx_app::auto_crop",
                    %path,
                    "auto-crop kept in session cache because the photo is outside the library"
                );
            }
            suggestions.insert(path, suggestion);
        }
    }

    if let Ok(mut cache) = memory_cache().lock() {
        cache.extend(
            suggestions
                .iter()
                .map(|(path, suggestion)| (path.clone(), suggestion.clone())),
        );
    }
    Ok(suggestions)
}
