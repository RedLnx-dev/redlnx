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

//! Governor commands: the UI-activity heartbeat (in-app signals only), the
//! status snapshot for the footer badge and jobs panel, the `job_policy` CRUD,
//! and the idle scheduler that starts policy-enabled stages when the app goes
//! idle.

use redlnx_app::governor::{GovernorStatus, governor};
use redlnx_catalog::{JobPolicy, Store};
use serde::Serialize;
use tauri::Manager;

/// In-app input heartbeat (pointer, keyboard, scroll), debounced by the UI.
#[tauri::command]
pub fn ui_activity_heartbeat() {
    governor().touch_input();
}

/// Composite state for the compact badge + the unified jobs panel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernorPanelStatus {
    #[serde(flatten)]
    pub governor: GovernorStatus,
    pub embedding_running: bool,
    pub previews_running: bool,
    pub fingerprint_running: bool,
    pub import_running: bool,
    pub catalog_import_running: bool,
    pub semantic_running: bool,
    pub faces_embed_running: bool,
    pub missing_scan_running: bool,
    pub denoise_precompute_running: bool,
    pub photo_merge_running: bool,
    pub geotag_running: bool,
    pub export_running: bool,
    pub hot_folder_running: bool,
}

#[tauri::command]
pub fn governor_status() -> GovernorPanelStatus {
    GovernorPanelStatus {
        export_running: redlnx_app_commands_develop::tauri_commands::export_run::is_running(),
        hot_folder_running: super::hot_folder::is_running(),
        governor: governor().status(),
        embedding_running: super::library_ingest::is_running(),
        previews_running: super::library_previews::is_running(),
        fingerprint_running: super::library_fingerprint::is_running(),
        import_running: super::library_import::is_running(),
        catalog_import_running: super::library_catalog_import::is_running(),
        semantic_running: super::library_semantic::is_running(),
        faces_embed_running: super::library_faces::is_recognize_running(),
        missing_scan_running: super::library_file_ops::is_missing_scan_running(),
        denoise_precompute_running: redlnx_app::denoise_precompute::is_running(),
        photo_merge_running: redlnx_app::photo_merge::status().running,
        geotag_running: redlnx_app::gpx_geotag::is_running(),
    }
}

/// Effective policies for the three known stages (stored row or default).
#[tauri::command]
pub async fn job_policy_list() -> Result<Vec<JobPolicy>, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    let stages = [
        redlnx_catalog::PREVIEWS_STAGE.to_string(),
        redlnx_catalog::FINGERPRINT_STAGE.to_string(),
        redlnx_catalog::embedding_stage(redlnx_ml::clip::search_model()),
        redlnx_catalog::SEMANTIC_STAGE.to_string(),
        super::catalog_backup::CATALOG_BACKUP_STAGE.to_string(),
        super::library_trash::TRASH_PURGE_STAGE.to_string(),
    ];
    let mut policies = Vec::new();
    for stage in &stages {
        policies.push(
            store
                .job_policy(stage)
                .await
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(policies)
}

#[tauri::command]
pub async fn job_policy_set(policy: JobPolicy) -> Result<(), String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .job_policy_set(&policy)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn set_job_user_paused(stage: &str, user_paused: bool) -> Result<(), String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .job_policy_set_user_paused(stage, user_paused)
        .await
        .map_err(|error| error.to_string())
}

fn idle_policy_allows_start(activity: redlnx_app::governor::Activity, policy: &JobPolicy) -> bool {
    activity == redlnx_app::governor::Activity::Idle
        && policy.enabled
        && !policy.user_paused
        && policy.schedule == redlnx_catalog::JobSchedule::Idle
}

/// Idle scheduler: a background thread that wakes every 30 s; when the app
/// is Idle it starts the policy-enabled, idle-scheduled housekeeping stages
/// with pending work (previews, fingerprint), and the badge shows the resume.
/// Embedding is a consent stage: it auto-starts only if its policy is idle,
/// and its pass downloads the search model first when it is missing.
pub fn spawn_idle_scheduler(app: tauri::AppHandle) {
    let progress_app = app.clone();
    redlnx_app::engine_compile::set_progress_sink(move |progress| {
        let _ = tauri::Emitter::emit(&progress_app, "engine-compile-progress", progress);
    });
    std::thread::Builder::new()
        .name("governor-idle-scheduler".to_string())
        .spawn(move || {
            // Ticks run on the app runtime: sqlx binds a pooled connection to
            // the runtime that opened it, and one opened on a private runtime
            // driven only during ticks would stall later queries until the
            // next tick.
            let runtime = tauri::async_runtime::handle();
            let mut sidecars_resumed = false;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(30));
                // Geotag sidecars the app was closed under: the catalog already
                // holds their GPS, the first tick with a catalog open writes them.
                if !sidecars_resumed && let Some(pool) = super::library::library_pool_if_open() {
                    sidecars_resumed = true;
                    super::gpx_geotag::sync_sidecars(pool);
                }
                // A foreground training pass owns the machine: skip the tick.
                // `is_foreground` already forces `activity() == Active`; the
                // explicit check keeps this independent of that mapping.
                if governor().is_foreground() {
                    continue;
                }
                // Watched workspace folders: not idle-gated, a photo dropped
                // there shows up while the user works.
                if let Err(error) =
                    runtime.block_on(super::workspace_auto_import::auto_import_tick(&app))
                {
                    tracing::debug!(%error, "auto import tick skipped");
                }
                // An export the app was closed under resumes on its own.
                if let Err(error) = runtime.block_on(
                    redlnx_app_commands_develop::tauri_commands::export_run::resume_interrupted(
                        &app,
                    ),
                ) {
                    tracing::warn!(%error, "interrupted export not resumed");
                }
                if let Err(error) = runtime.block_on(super::hot_folder::hot_folder_tick(&app)) {
                    tracing::warn!(%error, "hot folder tick skipped");
                }
                // Not idle-gated: a style learns from the corrections while the
                // photographer makes them.
                if let Err(error) = runtime.block_on(super::style_learning::learning_tick(&app)) {
                    tracing::warn!(%error, "style learning tick skipped");
                }
                if governor().activity() != redlnx_app::governor::Activity::Idle {
                    continue;
                }
                if let Err(error) = runtime.block_on(idle_tick(&app)) {
                    tracing::debug!(%error, "idle scheduler tick skipped");
                }
            }
        })
        .map_err(|error| tracing::error!(%error, "idle scheduler thread failed"))
        .ok();
}

const TRASH_PURGE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
static LAST_TRASH_PURGE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// One idle tick: consult policy + queue coverage, start what qualifies.
/// Library not initialized yet → error → skipped quietly.
async fn idle_tick(app: &tauri::AppHandle) -> Result<(), String> {
    // Re-check foreground here, not only at the tick gate: a training pass may
    // have started in between, and every stage below must yield to it.
    if governor().is_foreground() {
        return Ok(());
    }
    redlnx_app::engine_compile::try_spawn();
    let database_url = super::library::library_database_url().await?;
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);

    // Previews: enabled + idle-scheduled + pending work + not running.
    let policy = store
        .job_policy(redlnx_catalog::PREVIEWS_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !governor().is_foreground()
        && idle_policy_allows_start(governor().activity(), &policy)
        && !super::library_previews::is_running()
    {
        let progress = store
            .previews_progress(policy.scope.as_deref())
            .await
            .map_err(|error| error.to_string())?;
        if progress.pending > 0 {
            tracing::info!(pending = progress.pending, "idle scheduler: previews start");
            let _ = super::library_previews::start_previews(
                app.clone(),
                database_url.clone(),
                policy.scope.clone(),
            );
        }
    }

    // Fingerprint backfill: same gate (it chains the relink sweep once it
    // exhausts cleanly).
    let policy = store
        .job_policy(redlnx_catalog::FINGERPRINT_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !governor().is_foreground()
        && idle_policy_allows_start(governor().activity(), &policy)
        && !super::library_fingerprint::is_running()
    {
        let progress = store
            .fingerprint_progress()
            .await
            .map_err(|error| error.to_string())?;
        if progress.pending > 0 {
            tracing::info!(
                pending = progress.pending,
                "idle scheduler: fingerprint backfill start"
            );
            let _ = super::library_fingerprint::start_backfill(app.clone(), database_url.clone());
        }
    }

    // The IPTC index, from the lrcat sources and the photos' XMP: enabled +
    // idle-scheduled + pending work + no import running + not already running.
    let policy = store
        .job_policy(redlnx_catalog::IPTC_BACKFILL_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !governor().is_foreground()
        && idle_policy_allows_start(governor().activity(), &policy)
        && !super::library_catalog_import::is_running()
        && !super::library_import::is_running()
        && !super::library_iptc::is_backfill_running()
        && super::library_iptc::has_pending(&store).await?
    {
        tracing::info!("idle scheduler: IPTC index start");
        let _ = super::library_iptc::start_backfill(app.clone(), database_url.clone());
    }

    let policy = store
        .job_policy(super::catalog_backup::CATALOG_BACKUP_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    if !governor().is_foreground() && idle_policy_allows_start(governor().activity(), &policy) {
        let state = app.state::<crate::state::AppState>();
        if super::catalog_backup::run_scheduled_backup(&state).await? {
            tracing::info!("idle scheduler: catalog backup completed");
        }
    }

    // Trash auto-purge of our own trashed files past the recovery window: an
    // unrequested pass, so idle only, under the housekeeping policy gate. A
    // pass lists the folders, the Recycle Bin and every journal, and the
    // window is days long: at most once per `TRASH_PURGE_INTERVAL`.
    let purge_due = LAST_TRASH_PURGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none_or(|last| last.elapsed() >= TRASH_PURGE_INTERVAL);
    if purge_due {
        let policy = store
            .job_policy(super::library_trash::TRASH_PURGE_STAGE)
            .await
            .map_err(|error| error.to_string())?;
        if !governor().is_foreground() && idle_policy_allows_start(governor().activity(), &policy) {
            // A trash that cannot be read (macOS has no API to list it) leaves
            // nothing to purge: the stages below still run.
            match super::library_trash::purge_expired(app).await {
                Ok(report) if report.purged > 0 => tracing::info!(
                    purged = report.purged,
                    bytes = report.bytes,
                    "idle scheduler: trash auto-purge"
                ),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "idle scheduler: trash auto-purge skipped"),
            }
            *LAST_TRASH_PURGE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(std::time::Instant::now());
        }
    }

    super::auto_crop::maybe_start_idle().await?;

    // Search index: the stage the content-search consent sets to idle,
    // started here over pending photos; a missing model downloads first, its
    // progress in the jobs panel. A pass that failed waits for the user's
    // start, not the next tick.
    let policy = store
        .job_policy(&redlnx_catalog::embedding_stage(
            redlnx_ml::clip::search_model(),
        ))
        .await
        .map_err(|error| error.to_string())?;
    if !governor().is_foreground()
        && idle_policy_allows_start(governor().activity(), &policy)
        && !super::library_ingest::is_running()
    {
        let status = super::library_ingest::library_ingest_progress().await?;
        if status.error.is_none() && status.progress.pending > 0 {
            tracing::info!(
                pending = status.progress.pending,
                "idle scheduler: search index start"
            );
            let state = app.state::<crate::state::AppState>();
            if let Err(error) =
                super::library_ingest::library_ingest_start(app.clone(), state).await
            {
                tracing::warn!(%error, "idle scheduler: search index not started");
            }
        }
    }
    Ok(())
}
