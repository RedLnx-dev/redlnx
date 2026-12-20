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

//! Previews-pass commands: the persistent `t360` WebP grid tier for every
//! asset. The pipeline lives in `redlnx_app::library_previews`; this layer owns
//! the worker thread, the pause flag and the `library-previews-progress` window
//! events.

use redlnx_app::library_previews::{PreviewsOptions, PreviewsProgress, run_previews_pass};
use redlnx_catalog::{EmbeddingProgress, Store};
use redlnx_core::preview_store::{self, Tier};
use redlnx_core::previews::DEFAULT_WEBP_QUALITY;
use serde::Serialize;
use tauri::Emitter;

use super::job_control::JobControl;

const PROGRESS_EVENT: &str = "library-previews-progress";

pub use redlnx_app::command_support::library_previews::{
    PreviewsConfig, configured_cap_bytes, configured_large_target,
};
use redlnx_app::command_support::library_previews::{
    config_snapshot, normalize_config, persist_config,
};

fn control() -> &'static JobControl<PreviewsProgress> {
    static CONTROL: JobControl<PreviewsProgress> = JobControl::new();
    &CONTROL
}

/// Whether the previews pass is currently running (jobs panel / scheduler).
pub(crate) fn is_running() -> bool {
    control().is_running()
}

/// System park for foreground training: stop at the next batch boundary
/// without recording a user stop, so the idle scheduler resumes the stage after.
pub(crate) fn library_previews_park() {
    control().request_pause();
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryPreviewsStatus {
    pub running: bool,
    pub progress: EmbeddingProgress,
    /// Failure counters: in retry, permanent, retry cap exhausted.
    pub retry: redlnx_catalog::RetryCounters,
    pub last: Option<PreviewsProgress>,
}

/// Start or resume (the queue state lives in the DB) the previews pass, with
/// workers from the Governor quota (`JobKind::Previews`).
#[tauri::command]
pub async fn library_previews_start(
    app: tauri::AppHandle,
    scope: Option<String>,
) -> Result<(), String> {
    super::governor::set_job_user_paused(redlnx_catalog::PREVIEWS_STAGE, false).await?;
    let database_url = super::library::library_database_url().await?;
    start_previews(app, database_url, scope)
}

/// Spawn the previews worker thread (idempotent signal for the idle
/// scheduler: already-running is an error for the command, a no-op there).
pub(crate) fn start_previews(
    app: tauri::AppHandle,
    database_url: String,
    scope: Option<String>,
) -> Result<(), String> {
    let control = control();
    if control.set_running(true) {
        return Err("previews pass already running".to_string());
    }
    control.clear_pause();

    let options = PreviewsOptions {
        db_batch: 256,
        root: redlnx_app::catalog_dir::previews_dir(),
        quality: DEFAULT_WEBP_QUALITY,
        max_assets: None,
        scope: scope.filter(|folder| !folder.trim().is_empty()),
    };

    std::thread::Builder::new()
        .name("library-previews".to_string())
        .spawn(move || {
            let control = self::control();
            let result =
                run_previews_pass(&database_url, &options, control.pause_flag(), |progress| {
                    control.set_last(progress.clone());
                    let _ = app.emit(PROGRESS_EVENT, &progress);
                });
            match result {
                Ok(summary) => redlnx_common::trace_event!(
                    "previews_pass",
                    "generated={} failed={} paused={} img_per_s={}",
                    summary.generated,
                    summary.failed,
                    summary.paused,
                    summary.img_per_s
                ),
                Err(message) => {
                    tracing::error!(error = %message, "library previews failed");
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
            format!("previews thread: {error}")
        })?;
    Ok(())
}

/// Cooperative pause: the pass stops at the next batch boundary; everything
/// generated is already marked in the DB. A user stop is persisted: the idle
/// scheduler does not restart previews until the user does
/// (`library_previews_start`).
#[tauri::command]
pub async fn library_previews_pause() -> Result<(), String> {
    super::governor::set_job_user_paused(redlnx_catalog::PREVIEWS_STAGE, true).await?;
    control().request_pause();
    Ok(())
}

/// Queue coverage + the last live snapshot, for restoring inline progress.
#[tauri::command]
pub async fn library_previews_progress(
    scope: Option<String>,
) -> Result<LibraryPreviewsStatus, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let progress = store
        .previews_progress(scope.as_deref())
        .await
        .map_err(|error| error.to_string())?;
    let retry = store
        .stage_retry_counters(redlnx_catalog::PREVIEWS_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    Ok(LibraryPreviewsStatus {
        running: control.is_running(),
        progress,
        retry,
        last: control.last_cloned(),
    })
}

#[tauri::command]
pub fn library_previews_config_get() -> PreviewsConfig {
    config_snapshot()
}

#[tauri::command]
pub fn library_previews_config_set(config: PreviewsConfig) -> Result<PreviewsConfig, String> {
    let previous = config_snapshot().large_target;
    let normalized = normalize_config(config);
    persist_config(&normalized)?;
    // A stored Large is served as found, whatever size it was written at: a new
    // size empties the tier, so each file comes back at the new size on its
    // next request (developed ones on the next leave of an edited photo, whose
    // open finds the Large missing).
    if normalized.large_target != previous {
        let root = redlnx_app::catalog_dir::previews_dir();
        std::thread::spawn(move || {
            let removed = preview_store::purge(&root, Some(Tier::Large));
            tracing::info!(removed, "large previews purged after a size change");
        });
    }
    Ok(normalized)
}

/// Clear the previews stage's terminal failures so the next pass retries them.
/// Returns how many were cleared; the caller starts the pass.
#[tauri::command]
pub async fn library_previews_retry_failed() -> Result<u64, String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .clear_previews_failures()
        .await
        .map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewsStats {
    pub root: String,
    pub thumb_bytes: u64,
    pub large_bytes: u64,
    /// The people's face crops (`faces/`), made again when a card shows.
    pub faces_bytes: u64,
}

#[tauri::command]
pub async fn library_previews_stats() -> Result<PreviewsStats, String> {
    let root = redlnx_app::catalog_dir::previews_dir();
    tauri::async_runtime::spawn_blocking(move || {
        // The face crops' store lies under the previews root: the one walk
        // weighs it too.
        let (thumb_bytes, large_bytes, faces_bytes) = preview_store::tier_sizes(&root);
        PreviewsStats {
            faces_bytes,
            root: root.to_string_lossy().to_string(),
            thumb_bytes,
            large_bytes,
        }
    })
    .await
    .map_err(|error| format!("previews stats task: {error}"))
}

#[tauri::command]
pub async fn library_previews_purge(tier: Option<String>) -> Result<u64, String> {
    let root = redlnx_app::catalog_dir::previews_dir();
    if tier.as_deref() == Some("faces") {
        return tauri::async_runtime::spawn_blocking(move || {
            Ok(preview_store::purge(
                &redlnx_app::command_support::library::face_crops_root(),
                Some(Tier::Face),
            ))
        })
        .await
        .map_err(|error| format!("previews purge task: {error}"))?;
    }
    let tier = match tier.as_deref() {
        Some("thumb") => Some(Tier::Thumb),
        Some("large") => Some(Tier::Large),
        None => None,
        Some(other) => return Err(format!("unknown preview tier {other:?}")),
    };
    let clears_thumbs = !matches!(tier, Some(Tier::Large));
    let store = Store::new(super::library::library_pool().await?);
    // Developed previews are the photographer's edit, not camera cache: the
    // rebuild leaves them, and the pass then finds their files in place.
    let mut keep: std::collections::HashSet<String> = store
        .develop_preview_asset_ids()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    if let Ok(copy_ids) = store.live_virtual_copy_ids().await {
        keep.extend(copy_ids.into_iter().map(|id| id.to_string()));
    }
    let removed = tauri::async_runtime::spawn_blocking(move || {
        // A purge of every tier takes the face crops too: they are cut from
        // the same previews and come back when a card shows.
        if tier.is_none() {
            preview_store::purge(
                &redlnx_app::command_support::library::face_crops_root(),
                Some(Tier::Face),
            );
        }
        preview_store::purge_except(&root, tier, &keep)
    })
    .await
    .map_err(|error| format!("previews purge task: {error}"))?;
    if clears_thumbs {
        store
            .clear_previews_marks()
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(removed)
}
