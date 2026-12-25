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

use rayon::prelude::*;
use redlnx_app::governor::{JobKind, governor};
use redlnx_app::iptc_authoring::{IptcReport, load_iptc, unread_fields, update_iptc};
use redlnx_app::job_runner::build_worker_pool;
use redlnx_catalog::{IPTC_BACKFILL_STAGE, IptcBackfillProgress, PgPool, Store};
use redlnx_interop::lrcat::{
    is_catalog_locked, is_open_in_lightroom_error, load_additional_xmp_blobs,
    load_image_iptc_batch, parse_lrcat_xmp_iptc,
};
use redlnx_xmp::IptcFields;
use serde::Serialize;
use tauri::Emitter;
use uuid::Uuid;

use super::job_control::JobControl;

const BACKFILL_PROGRESS_EVENT: &str = "library-iptc-backfill-progress";
const BACKFILL_BATCH_SIZE: usize = 2_000;

/// Every photo whose XMP the index had not read was looked at in this run of
/// the app: those out of reach wait for the next one.
static XMP_LOOKED_AT: AtomicBool = AtomicBool::new(false);

/// Whether the pass has work: an lrcat to read, or photos registered before the
/// index, whose XMP it has not read.
pub(crate) async fn has_pending(store: &Store) -> Result<bool, String> {
    let lrcat = store
        .has_pending_lrcat_iptc()
        .await
        .map_err(|error| error.to_string())?;
    if lrcat || XMP_LOOKED_AT.load(Ordering::Relaxed) {
        return Ok(lrcat);
    }
    store
        .has_unread_iptc()
        .await
        .map_err(|error| error.to_string())
}

fn backfill_control() -> &'static JobControl<IptcBackfillProgress> {
    static CONTROL: JobControl<IptcBackfillProgress> = JobControl::new();
    &CONTROL
}

pub(crate) fn is_backfill_running() -> bool {
    backfill_control().is_running()
}

/// System park for imports and foreground work: stops at the next batch
/// boundary without marking the stage user-paused.
pub(crate) fn park_backfill() {
    backfill_control().request_pause();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryIptcBackfillStatus {
    pub running: bool,
    pub pending: bool,
    pub last: Option<IptcBackfillProgress>,
}

/// The IPTC fields of each photo of `paths`, in the same order.
#[tauri::command]
pub async fn library_iptc(paths: Vec<String>) -> Result<Vec<IptcFields>, String> {
    load_iptc(super::library::library_pool().await?, paths).await
}

/// Write the fields `change` names, an empty one to take it out, to the
/// sidecar of each photo of `paths`.
#[tauri::command]
pub async fn library_iptc_update(
    paths: Vec<String>,
    change: IptcFields,
) -> Result<IptcReport, String> {
    update_iptc(super::library::library_pool().await?, paths, change).await
}

/// Start or resume the background `.lrcat` IPTC & compressed-XMP pass.
#[tauri::command]
pub async fn library_iptc_backfill_start(app: tauri::AppHandle) -> Result<(), String> {
    super::governor::set_job_user_paused(IPTC_BACKFILL_STAGE, false).await?;
    let database_url = super::library::library_database_url().await?;
    start_backfill(app, database_url)
}

/// Cooperative pause of the background `.lrcat` IPTC pass. Sticky until
/// resumed via `library_iptc_backfill_start`.
#[tauri::command]
pub async fn library_iptc_backfill_pause() -> Result<(), String> {
    super::governor::set_job_user_paused(IPTC_BACKFILL_STAGE, true).await?;
    backfill_control().request_pause();
    Ok(())
}

/// Pending status and last live snapshot of the background `.lrcat` IPTC pass.
#[tauri::command]
pub async fn library_iptc_backfill_progress() -> Result<LibraryIptcBackfillStatus, String> {
    let pool = super::library::library_pool().await?;
    let pending = has_pending(&Store::new(pool)).await?;
    let control = backfill_control();
    Ok(LibraryIptcBackfillStatus {
        running: control.is_running(),
        pending,
        last: control.last_cloned(),
    })
}

/// Chain the background `.lrcat` IPTC pass after an import finishes, only when
/// enabled, not user-paused, not already running, and at least one imported
/// catalog has pending rows.
pub(crate) fn maybe_start_backfill(app: tauri::AppHandle) {
    if is_backfill_running()
        || governor().is_foreground()
        || super::library_catalog_import::is_running()
        || super::library_import::is_running()
    {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Ok(pool) = super::library::library_pool().await else {
            return;
        };
        let store = Store::new(pool);
        let Ok(policy) = store.job_policy(IPTC_BACKFILL_STAGE).await else {
            return;
        };
        if !policy.enabled || policy.user_paused {
            return;
        }
        // The import can have brought in photos nobody read the XMP of.
        XMP_LOOKED_AT.store(false, Ordering::Relaxed);
        if !has_pending(&store).await.unwrap_or(false) {
            return;
        }
        if governor().is_foreground()
            || super::library_catalog_import::is_running()
            || super::library_import::is_running()
        {
            return;
        }
        if let Ok(database_url) = super::library::library_database_url().await {
            let _ = start_backfill(app, database_url);
        }
    });
}

/// Spawn the background `.lrcat` IPTC / compressed-XMP worker thread.
pub(crate) fn start_backfill(app: tauri::AppHandle, database_url: String) -> Result<(), String> {
    if super::library_catalog_import::is_running() || super::library_import::is_running() {
        return Err("import in progress".to_string());
    }
    let control = backfill_control();
    if control.set_running(true) {
        return Err("IPTC backfill already running".to_string());
    }
    control.clear_pause();

    std::thread::Builder::new()
        .name("library-iptc-backfill".to_string())
        .spawn(move || {
            let control = backfill_control();
            if let Err(error) = run_backfill_thread(&database_url, &app) {
                tracing::warn!(%error, "background lrcat IPTC backfill stopped");
            }
            control.set_running(false);
        })
        .map_err(|error| {
            control.set_running(false);
            format!("IPTC backfill thread: {error}")
        })?;
    Ok(())
}

fn publish_progress(app: &tauri::AppHandle, progress: &IptcBackfillProgress) {
    backfill_control().set_last(progress.clone());
    let _ = app.emit(BACKFILL_PROGRESS_EVENT, progress);
}

fn run_backfill_thread(database_url: &str, app: &tauri::AppHandle) -> Result<(), String> {
    let control = backfill_control();
    let should_stop = || {
        control.pause_requested()
            || governor().is_foreground()
            || super::library_catalog_import::is_running()
            || super::library_import::is_running()
    };
    if should_stop() {
        return Ok(());
    }

    let mut quota = governor().acquire_blocking(JobKind::Import)?;
    let mut pool_threads = quota.decode_workers.max(1);
    let mut worker_pool = build_worker_pool("iptc-xmp", pool_threads)?;

    // Own runtime & pool for this dedicated thread (sqlx worker-pinning).
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("IPTC backfill runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("IPTC backfill pool: {error}"))?;
    let store = Store::new(pool.clone());

    let outcome = (|| -> Result<(), String> {
        let sources = runtime
            .block_on(store.pending_lrcat_iptc_sources())
            .map_err(|error| format!("list pending IPTC sources: {error}"))?;

        let mut progress = IptcBackfillProgress {
            phase: "running".to_string(),
            sources_done: 0,
            sources_total: sources.len(),
            scanned: 0,
            updated: 0,
            deferred: 0,
        };
        publish_progress(app, &progress);

        for source in sources {
            if should_stop() {
                break;
            }
            let lrcat_path = Path::new(&source.path);
            if !lrcat_path.is_file() || is_catalog_locked(lrcat_path) {
                tracing::info!(
                    source = %source.label,
                    path = %source.path,
                    "deferring background IPTC pass: catalog unavailable or locked"
                );
                progress.deferred += 1;
                publish_progress(app, &progress);
                continue;
            }

            let mut cursor = source.cursor;
            loop {
                if should_stop() || !governor().yield_to_render(should_stop) {
                    break;
                }
                if is_catalog_locked(lrcat_path) {
                    tracing::info!(
                        source = %source.label,
                        path = %source.path,
                        "deferring background IPTC pass: catalog locked during batch"
                    );
                    progress.deferred += 1;
                    break;
                }
                quota.refresh();
                let desired_threads = quota.decode_workers.max(1);
                if desired_threads != pool_threads {
                    worker_pool = build_worker_pool("iptc-xmp", desired_threads)?;
                    pool_threads = desired_threads;
                }

                let batch = runtime
                    .block_on(store.next_lrcat_iptc_batch(
                        source.id,
                        cursor,
                        BACKFILL_BATCH_SIZE as i64,
                    ))
                    .map_err(|error| format!("next IPTC batch: {error}"))?;
                if batch.is_empty() {
                    runtime
                        .block_on(store.apply_lrcat_iptc_batch(source.id, &[], cursor, true))
                        .map_err(|error| format!("finalize IPTC source: {error}"))?;
                    progress.sources_done += 1;
                    publish_progress(app, &progress);
                    break;
                }

                let last_id = batch.last().expect("non-empty batch").0;
                let done = batch.len() < BACKFILL_BATCH_SIZE;
                let image_ids: Vec<i64> = batch.iter().map(|(id, _)| *id).collect();
                let asset_by_image: HashMap<i64, Uuid> = batch.iter().copied().collect();

                let structured = match load_image_iptc_batch(lrcat_path, &image_ids) {
                    Ok(fields) => fields,
                    Err(error) => {
                        if is_open_in_lightroom_error(&error) {
                            tracing::info!(
                                source = %source.label,
                                "deferring background IPTC pass: catalog opened in Lightroom"
                            );
                        } else {
                            tracing::warn!(
                                source = %source.label,
                                %error,
                                "deferring background IPTC pass: structured read failed"
                            );
                        }
                        progress.deferred += 1;
                        break;
                    }
                };
                let xmp_blobs = match load_additional_xmp_blobs(lrcat_path, &image_ids) {
                    Ok(blobs) => blobs,
                    Err(error) => {
                        if is_open_in_lightroom_error(&error) {
                            tracing::info!(
                                source = %source.label,
                                "deferring background IPTC pass: catalog opened in Lightroom"
                            );
                        } else {
                            tracing::warn!(
                                source = %source.label,
                                %error,
                                "deferring background IPTC pass: XMP packet read failed"
                            );
                        }
                        progress.deferred += 1;
                        break;
                    }
                };

                // SQLite handles are closed above; inflate + prefilter + XML parse in parallel.
                let xmp_parsed: Vec<(i64, IptcFields)> = worker_pool.install(|| {
                    xmp_blobs
                        .par_iter()
                        .filter_map(|(image_id, payload)| {
                            parse_lrcat_xmp_iptc(payload).map(|fields| (*image_id, fields))
                        })
                        .collect()
                });

                let mut merged_by_image: HashMap<i64, IptcFields> =
                    HashMap::with_capacity(structured.len() + xmp_parsed.len());
                for (image_id, fields) in xmp_parsed {
                    merged_by_image.insert(image_id, fields);
                }
                for (image_id, fields) in structured {
                    merged_by_image
                        .entry(image_id)
                        .and_modify(|existing| existing.extend(fields.clone()))
                        .or_insert(fields);
                }
                let rows: Vec<(Uuid, IptcFields)> = merged_by_image
                    .into_iter()
                    .filter_map(|(image_id, fields)| {
                        asset_by_image
                            .get(&image_id)
                            .copied()
                            .map(|asset_id| (asset_id, fields))
                    })
                    .collect();

                let updated = runtime
                    .block_on(store.apply_lrcat_iptc_batch(source.id, &rows, last_id, done))
                    .map_err(|error| format!("apply IPTC batch: {error}"))?;
                cursor = last_id;
                progress.scanned += batch.len();
                progress.updated += updated;
                if done {
                    progress.sources_done += 1;
                }
                publish_progress(app, &progress);
                if done {
                    break;
                }
            }
        }

        let mut after = Uuid::nil();
        while !should_stop() && governor().yield_to_render(should_stop) {
            let batch = runtime
                .block_on(store.unread_iptc(after, BACKFILL_BATCH_SIZE as i64))
                .map_err(|error| format!("next photos without IPTC: {error}"))?;
            let Some((last, _)) = batch.last() else {
                XMP_LOOKED_AT.store(true, Ordering::Relaxed);
                break;
            };
            after = *last;
            let read: Vec<(Uuid, IptcFields)> = worker_pool.install(|| {
                batch
                    .par_iter()
                    .filter_map(|(asset, path)| Some((*asset, unread_fields(Path::new(path))?)))
                    .collect()
            });
            runtime
                .block_on(store.index_unread_iptc(&read))
                .map_err(|error| format!("index IPTC: {error}"))?;
            progress.scanned += batch.len();
            progress.updated += read.iter().filter(|(_, fields)| !fields.is_empty()).count();
            publish_progress(app, &progress);
        }

        progress.phase = if should_stop() {
            "paused".to_string()
        } else {
            "done".to_string()
        };
        publish_progress(app, &progress);
        Ok(())
    })();

    runtime.block_on(pool.close());
    outcome
}
