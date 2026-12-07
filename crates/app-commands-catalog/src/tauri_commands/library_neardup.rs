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

//! Near-duplicate review commands. The offline sweep (Governor
//! `JobKind::Dedup`, resumable stage queue) only persists candidate pairs; the
//! only action is the explicit per-group merge, validated against those pairs
//! and run through `library_dedup::merge_one_group`. No batch merge: the user
//! decides group by group.

use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::dedup::DuplicateGroup;
use redlnx_catalog::{NearDupOptions, NearDupPassProgress, NearDupReport, PgPool, Store};
use redlnx_ml::clip::DEFAULT_CLIP_MODEL;
use serde::Serialize;
use tauri::Emitter;
use uuid::Uuid;

use super::job_control::JobControl;
use super::library_dedup::DedupMergeRecap;

const PROGRESS_EVENT: &str = "library-neardup-progress";

fn control() -> &'static JobControl<NearDupPassProgress> {
    static CONTROL: JobControl<NearDupPassProgress> = JobControl::new();
    &CONTROL
}

#[derive(Debug, Clone, Serialize)]
pub struct NearDupScanStatus {
    pub running: bool,
    pub progress: redlnx_catalog::NearDupProgress,
    pub last: Option<NearDupPassProgress>,
}

/// Start or resume (the stage queue lives in the DB) the offline near-dup
/// sweep, on a dedicated worker thread under the Governor quota.
#[tauri::command]
pub async fn library_neardup_scan_start(app: tauri::AppHandle) -> Result<(), String> {
    let control = control();
    if control.set_running(true) {
        return Err("near-duplicate scan already running".to_string());
    }
    control.clear_pause();
    let database_url = match super::library::library_database_url().await {
        Ok(url) => url,
        Err(error) => {
            control.set_running(false);
            return Err(error);
        }
    };
    std::thread::Builder::new()
        .name("library-neardup".to_string())
        .spawn(move || {
            let control = self::control();
            if let Err(message) = run_sweep_thread(&database_url, &app) {
                tracing::error!(error = %message, "library near-dup sweep failed");
                let _ = app.emit(
                    PROGRESS_EVENT,
                    serde_json::json!({ "phase": "error", "message": message }),
                );
            }
            control.set_running(false);
        })
        .map_err(|error| {
            control.set_running(false);
            format!("neardup thread: {error}")
        })?;
    Ok(())
}

fn run_sweep_thread(database_url: &str, app: &tauri::AppHandle) -> Result<(), String> {
    let _quota = governor().acquire_blocking(JobKind::Dedup)?;
    let control = self::control();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("neardup runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("neardup pool: {error}"))?;
    let store = Store::new(pool.clone());
    let summary = runtime
        .block_on(store.run_neardup_sweep(
            DEFAULT_CLIP_MODEL,
            &NearDupOptions::default(),
            control.pause_flag(),
            |progress| {
                control.set_last(progress.clone());
                let _ = app.emit(PROGRESS_EVENT, &progress);
            },
        ))
        .map_err(|error| error.to_string())?;
    redlnx_common::trace_event!(
        "neardup_sweep",
        "scanned={} pairs={} paused={} elapsed_s={}",
        summary.scanned,
        summary.pairs_found,
        summary.paused,
        summary.elapsed_s
    );
    runtime.block_on(pool.close());
    Ok(())
}

/// Cooperative pause at the next asset boundary (pairs already found are in
/// the DB; the stage queue resumes where it stopped).
#[tauri::command]
pub fn library_neardup_scan_pause() {
    control().request_pause();
}

#[tauri::command]
pub async fn library_neardup_progress() -> Result<NearDupScanStatus, String> {
    let pool = super::library::library_pool().await?;
    let progress = Store::new(pool)
        .neardup_progress(DEFAULT_CLIP_MODEL)
        .await
        .map_err(|error| error.to_string())?;
    let control = control();
    Ok(NearDupScanStatus {
        running: control.is_running(),
        progress,
        last: control.last_cloned(),
    })
}

/// The review groups (connected components over the persisted pairs).
#[tauri::command]
pub async fn library_neardup_groups() -> Result<NearDupReport, String> {
    let pool = super::library::library_pool().await?;
    Store::new(pool)
        .neardup_groups(DEFAULT_CLIP_MODEL)
        .await
        .map_err(|error| error.to_string())
}

/// Explicit per-group merge: every requested duplicate must be a persisted
/// near-dup partner of the keeper, so a stale or forged payload cannot trash an
/// unrelated photo. Runs the exact-dedup merge flow.
#[tauri::command]
pub async fn library_neardup_merge(
    keeper_asset_id: String,
    duplicate_asset_ids: Vec<String>,
) -> Result<DedupMergeRecap, String> {
    if super::library_dedup::batch_running() || control().is_running() {
        return Err("another dedup pass is running".to_string());
    }
    let keeper: Uuid = keeper_asset_id
        .parse()
        .map_err(|error| format!("keeper asset id: {error}"))?;
    let duplicates: Vec<Uuid> = duplicate_asset_ids
        .iter()
        .map(|id| id.parse())
        .collect::<Result<_, _>>()
        .map_err(|error| format!("duplicate asset id: {error}"))?;
    if duplicates.is_empty() {
        return Err("no duplicates selected".to_string());
    }
    let database_url = super::library::library_database_url().await?;
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("neardup runtime: {error}"))?;
        let pool = runtime
            .block_on(PgPool::connect(&database_url))
            .map_err(|error| format!("neardup pool: {error}"))?;
        let store = Store::new(pool.clone())
            .with_collateral_placement(redlnx_app::collateral::saved_placement());

        let partners = runtime
            .block_on(store.neardup_partners(DEFAULT_CLIP_MODEL, keeper))
            .map_err(|error| error.to_string())?;
        for duplicate in &duplicates {
            if !partners.contains(duplicate) {
                return Err("selection is not a detected near-duplicate of the keeper".to_string());
            }
        }
        let report = runtime
            .block_on(store.neardup_groups(DEFAULT_CLIP_MODEL))
            .map_err(|error| error.to_string())?;
        let group = report
            .groups
            .into_iter()
            .find(|group| group.copies.iter().any(|copy| copy.asset_id == keeper))
            .ok_or_else(|| "near-duplicate group no longer exists".to_string())?;
        let copies: Vec<_> = group
            .copies
            .into_iter()
            .filter(|copy| copy.asset_id == keeper || duplicates.contains(&copy.asset_id))
            .collect();
        let reclaimable_bytes = copies
            .iter()
            .filter(|copy| copy.asset_id != keeper)
            .map(|copy| copy.bytes.unwrap_or(0))
            .sum();
        let synthetic = DuplicateGroup {
            fingerprint: "neardup".to_string(),
            cross_volume: group.cross_volume,
            default_keeper_asset_id: group.default_keeper_asset_id,
            reclaimable_bytes,
            copies,
        };
        let recap = super::library_dedup::merge_one_group(&runtime, &store, &synthetic, keeper);
        runtime.block_on(pool.close());
        recap
    })
    .await
    .map_err(|error| format!("neardup merge task failed: {error}"))?
}
