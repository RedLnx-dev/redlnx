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

//! The pack training command: one intent in, one family out.
//!
//! Takes the run exclusivity, the Governor foreground and the quota once for
//! the whole run, drives `profiling_core::pack`, and commits the family. The
//! surfaces read one training snapshot, pushed as an event and returned by the
//! read-only query.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use redlnx_engine::profiling::deep_pass::begin_profiling_run;
use tauri::{Emitter, Manager, State};

use redlnx_app::governor::{JobKind, governor};
use redlnx_app::profiling_core::{self, ProfileProgressEvent, evidence_store, pack, snapshot};

use crate::logging::{log_error, log_info};
use crate::state::AppState;
use crate::tauri_commands::train_sources::{
    LibraryCorpus, LibrarySourceRef, resolve_library_corpus,
};
use crate::types::{PackTrainingResult, TrainingSnapshot};

use super::{acquire_training_foreground, current_runtime_settings};

pub const TRAINING_SNAPSHOT_EVENT: &str = "training-snapshot";

/// Emitted when the backend changed the style library on its own: the window
/// reads its styles again.
pub const STYLE_LIBRARY_CHANGED_EVENT: &str = "style-library-changed";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainStylePackCollection {
    /// The Library source id the collection trains: its membership is read
    /// from the Store by this id.
    pub source_id: String,
    pub name: String,
    #[serde(default)]
    pub genre: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainStylePackRequest {
    /// The flagged sources a Library run declares. Stable refs only — the
    /// corpus behind them is read from the Store here.
    pub library_sources: Vec<LibrarySourceRef>,
    pub pack_name: String,
    #[serde(default)]
    pub pack_id: Option<String>,
    #[serde(default)]
    pub join_existing: bool,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub creator: Option<String>,
    #[serde(default)]
    pub deep_profile: Option<bool>,
    /// The Train page's box: the pack learns from the photos the photographer
    /// corrects; off, its learning is locked (`StyleProfile::learning_locked`).
    /// `None` leaves the pack's as it is.
    #[serde(default)]
    pub self_improve: Option<bool>,
    pub collections: Vec<TrainStylePackCollection>,
}

#[tauri::command]
pub fn get_training_snapshot() -> TrainingSnapshot {
    snapshot::current()
}

#[tauri::command]
pub async fn train_style_pack(
    request: TrainStylePackRequest,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<PackTrainingResult, String> {
    let _profiling_guard = begin_profiling_run(&state.profiling_in_progress)?;
    state.profiling_cancelled.store(false, Ordering::Relaxed);
    state.profiling_paused.store(false, Ordering::Relaxed);
    let mut runtime_settings = current_runtime_settings(&state)?;
    let _foreground =
        acquire_training_foreground(&runtime_settings, &state.profiling_cancelled).await?;
    runtime_settings.workers = _foreground.decode_workers();

    let run_id = snapshot::begin_run();
    push(&app, snapshot::current());

    let progress_app = app.clone();
    let hooks = profiling_core::LrcatTrainHooks {
        cancelled: &state.profiling_cancelled,
        paused: &state.profiling_paused,
        progress: Arc::new(move |event: ProfileProgressEvent| {
            if let Some(updated) = apply_progress(run_id, &event) {
                push(&progress_app, updated);
            }
        }),
    };
    let stage_app = app.clone();
    let stage: Arc<dyn Fn(pack::PackStage) + Send + Sync> =
        Arc::new(move |stage: pack::PackStage| {
            if let Some(updated) = apply_stage(run_id, stage) {
                push(&stage_app, updated);
            }
        });

    let (evidence_path, existing_evidence) = read_evidence(&state)?;

    let pack_id = request
        .pack_id
        .clone()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let join_existing = request.join_existing && request.pack_id.is_some();
    let pack_name = request.pack_name.clone();
    // The Library corpus is a catalog fact: membership, develops and
    // fingerprints are read once, here, instead of travelling through the UI.
    let library_corpus = resolve_library_corpus(&request.library_sources).await?;

    let self_improve = request.self_improve;
    let pack_request = build_request(request, pack_id.clone(), join_existing, library_corpus)?;
    let workers = runtime_settings.workers;
    let outcome = train_in_pool(
        pack_request,
        pack::PackTrainContext {
            settings: runtime_settings,
            hooks: &hooks,
            existing_evidence,
            stage: Arc::clone(&stage),
        },
    );

    let mut family = match outcome {
        Ok(family) => family,
        Err(error) => {
            let cancelled = state.profiling_cancelled.load(Ordering::Relaxed)
                || error.to_lowercase().contains("cancel");
            let status = if cancelled {
                snapshot::STATUS_CANCELLED
            } else {
                snapshot::STATUS_FAILED
            };
            log_error(format!("pack training failed: {error}"));
            if let Some(updated) = snapshot::finish(run_id, status, Some(error.clone())) {
                push(&app, updated);
            }
            return Err(error);
        }
    };

    if let Some(on) = self_improve {
        family.signature.profile.learning_locked = !on;
    }
    stage(pack::PackStage::Persisting);
    let persist_started = std::time::Instant::now();
    let commit = match commit_family(&state, &evidence_path, &mut family) {
        Ok(commit) => commit,
        Err(error) => {
            if let Some(updated) =
                snapshot::finish(run_id, snapshot::STATUS_FAILED, Some(error.clone()))
            {
                push(&app, updated);
            }
            return Err(error);
        }
    };

    refresh_personal(&state, workers);
    let persist_seconds = persist_started.elapsed().as_secs_f64();

    // The run summary, emitted once: the counters come from the pipeline,
    // the persist outcome from here.
    let counters = &family.counters;
    log_info(format!(
        "library pack summary unique_fast={} unique_deep_planned={} unique_deep_executed={} \
         cache_hits={} cache_misses={} fits={} workers={} provider={} membership=[{}] \
         materialize_s={:.1} extract_s={:.1} fit_s={:.1} persist_s={:.1}",
        counters.unique_fast,
        counters.unique_deep_planned,
        counters.unique_deep_executed,
        counters.deep_cache_hits,
        counters.deep_cache_misses,
        counters.fits,
        counters.workers,
        counters.provider.as_deref().unwrap_or("none"),
        counters
            .membership
            .iter()
            .map(|(name, count)| format!("{name}:{count}"))
            .collect::<Vec<_>>()
            .join(","),
        counters.materialize_seconds,
        counters.extract_seconds,
        counters.fit_seconds,
        persist_seconds,
    ));

    let mut result = PackTrainingResult {
        pack_id,
        pack_name,
        signature: family.signature.outcome(),
        substyles: family
            .substyles
            .iter()
            .map(|member| member.outcome())
            .collect(),
        unique_fast: family.counters.unique_fast,
        unique_deep_planned: family.counters.unique_deep_planned,
        unique_deep_executed: family.counters.unique_deep_executed,
        deep_cache_hits: family.counters.deep_cache_hits,
        deep_cache_misses: family.counters.deep_cache_misses,
        joined_existing_pack: join_existing,
        reused_evidence_samples: family.counters.reused_evidence_samples,
        materialize_seconds: family.counters.materialize_seconds,
        extract_seconds: family.counters.extract_seconds,
        fit_seconds: family.counters.fit_seconds,
        persist_seconds,
    };
    result.signature.result.model_exists = false;
    log_info(format!(
        "pack training complete pack_id={} signature={} substyles={} evidence_records={}",
        result.pack_id,
        commit.activated,
        result.substyles.len(),
        commit.evidence_records,
    ));
    if let Some(updated) = snapshot::complete(run_id, result.clone()) {
        push(&app, updated);
    }
    Ok(result)
}

/// The evidence archive beside the style library, with the records it holds.
fn read_evidence(
    state: &AppState,
) -> Result<(std::path::PathBuf, Vec<evidence_store::EvidenceRecord>), String> {
    let alter_ego_dir = state
        .style_library_path
        .parent()
        .ok_or_else(|| "style library has no parent".to_string())?;
    let evidence_path = evidence_store::evidence_path(alter_ego_dir);
    let records = tokio::task::block_in_place(|| {
        evidence_store::evidence_records_if_present(&evidence_path)
    })?;
    Ok((evidence_path, records))
}

/// The run's parallel stages, in a pool of its quota's workers
/// (`ctx.settings.workers`): rayon's global pool is where the open photo's
/// render operators run. `block_in_place` hands this async worker's tasks to
/// the others.
fn train_in_pool(
    request: pack::PackTrainRequest,
    ctx: pack::PackTrainContext<'_>,
) -> Result<pack::PackFamily, String> {
    let workers = ctx.settings.workers;
    tokio::task::block_in_place(|| {
        redlnx_app::job_runner::build_worker_pool("training", workers)
            .and_then(|pool| pool.install(|| pack::train_style_pack(request, ctx)))
    })
}

/// The family committed. The evidence archive is rewritten whole before the
/// library lock is taken: every style command waits on that lock.
fn commit_family(
    state: &AppState,
    evidence_path: &std::path::Path,
    family: &mut pack::PackFamily,
) -> Result<pack::commit::PackCommitOutcome, String> {
    tokio::task::block_in_place(|| {
        evidence_store::update_evidence_file(evidence_path, std::mem::take(&mut family.evidence))
            .and_then(|evidence_records| {
                let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
                pack::commit_pack_family(
                    family,
                    &mut library,
                    pack::PackCommitPaths {
                        style_library_path: &state.style_library_path,
                    },
                    evidence_records,
                )
            })
    })
}

/// The invisible style is fitted over every pack's samples, those of the pack
/// just committed included. The pack stands whether or not its refit succeeds.
fn refresh_personal(state: &AppState, workers: usize) {
    let personal = tokio::task::block_in_place(|| {
        redlnx_app::job_runner::build_worker_pool("training", workers).and_then(|pool| {
            pool.install(|| {
                pack::personal::refresh(&state.style_library, &state.style_library_path)
            })
        })
    });
    if let Err(error) = personal {
        log_error(format!("invisible style not refreshed: {error}"));
    }
}

/// Refit the styles an older fit made from their stored samples and refresh
/// the invisible style (`pack::refit`). Started once by the warmup and never
/// awaited, on the blocking pool. It holds the run exclusivity of a training:
/// with one running it does not start, and one started meanwhile is refused
/// until it ends.
pub(crate) fn refit_stale_styles(app: tauri::AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = refit_stale(&app) {
            log_error(format!("stale styles not refitted: {error}"));
        }
    });
}

fn refit_stale(app: &tauri::AppHandle) -> Result<(), String> {
    // Without a catalog the style library is not on disk.
    if redlnx_app::catalog_dir::root().is_none() {
        return Ok(());
    }
    let state = app.state::<AppState>();
    let _run = begin_profiling_run(&state.profiling_in_progress)?;
    if !pack::refit::due(&state.style_library, &state.style_library_path)? {
        return Ok(());
    }
    // A CPU fit on the Governor's background share, off rayon's global pool
    // where the open photo's render operators run.
    let quota = governor().acquire_blocking(JobKind::StyleRefit)?;
    let pool = redlnx_app::job_runner::build_worker_pool("style-refit", quota.decode_workers)?;
    let refitted =
        pool.install(|| pack::refit::refit_stale(&state.style_library, &state.style_library_path))?;
    log_info(format!(
        "styles refitted from their stored samples: {refitted} packs"
    ));
    if refitted > 0 {
        app.emit(STYLE_LIBRARY_CHANGED_EVENT, ()).ok();
    }
    Ok(())
}

/// Refresh the invisible style once a pack left the library: on the blocking
/// pool, never awaited, on the Governor's background share and in a pool of
/// its own, off rayon's global pool where the open photo's render operators
/// run. A training's refresh meanwhile waits for it or it for that one
/// (`pack::personal::refresh`), so the later one reads the archive last.
pub fn refresh_personal_in_background(app: tauri::AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let refreshed = governor()
            .acquire_blocking(JobKind::StyleRefit)
            .and_then(|quota| {
                redlnx_app::job_runner::build_worker_pool("style-refit", quota.decode_workers)?
                    .install(|| {
                        pack::personal::refresh(&state.style_library, &state.style_library_path)
                    })
            });
        if let Err(error) = refreshed {
            log_error(format!("invisible style not refreshed: {error}"));
        }
    });
}

fn build_request(
    request: TrainStylePackRequest,
    pack_id: String,
    join_existing: bool,
    corpus: LibraryCorpus,
) -> Result<pack::PackTrainRequest, String> {
    let collections = request
        .collections
        .into_iter()
        .map(|collection| {
            // A collection's membership comes from the Store by stable id,
            // never from the frontend. An unresolved id is an error: an empty
            // member list would train the substyle on nothing.
            let member_paths = corpus
                .sources
                .iter()
                .find(|source| source.id == collection.source_id)
                .map(|source| source.paths.clone())
                .filter(|paths| !paths.is_empty())
                .ok_or_else(|| {
                    format!(
                        "Library source '{}' resolved no eligible photo for collection '{}'",
                        collection.source_id, collection.name
                    )
                })?;
            Ok(pack::PackCollectionRequest {
                source_id: collection.source_id,
                name: collection.name,
                genre: collection.genre,
                member_paths,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(pack::PackTrainRequest {
        source: pack::PackSource {
            xmp_files: corpus.xmp_files,
            catalog_develops: corpus.catalog_develops,
            pre_excluded_bridge_applied: corpus.excluded_bridge_applied,
        },
        pack_id,
        pack_name: request.pack_name,
        join_existing,
        genre: request.genre,
        description: request.description,
        creator: request.creator,
        deep_profile: request.deep_profile,
        collections,
    })
}

fn push(app: &tauri::AppHandle, snapshot: TrainingSnapshot) {
    app.emit(TRAINING_SNAPSHOT_EVENT, snapshot).ok();
}

/// Mirror a pause/resume into the observable state. Without this the backend
/// keeps reporting `running` while the pipeline is parked on the flag.
pub(super) fn publish_pause(app: &tauri::AppHandle, paused: bool) {
    if let Some(updated) = snapshot::set_paused(paused) {
        push(app, updated);
    }
}

/// Per-record progress folded into the snapshot. While the deep pass runs the
/// stage denominator is its own, so panel and footer show the same number.
fn apply_progress(run_id: u64, event: &ProfileProgressEvent) -> Option<TrainingSnapshot> {
    snapshot::update(run_id, |state| {
        state.phase = event.phase.clone();
        state.step = event.step.clone();
        state.current_file = event.current_file.clone();
        state.current_raw_path = event.current_raw_path.clone();
        state.deep_processed = event.deep_processed;
        state.deep_total = event.deep_total;
        state.deep_cached = event.deep_cached;
        state.deep_selected = event.deep_selected;
        state.deep_planned = event.deep_planned;
        if event.adjustment_preview.is_some() {
            state.adjustment_preview = event.adjustment_preview.clone();
        }
        if !event.deep_scenes.is_empty() {
            state.deep_scenes = event.deep_scenes.clone();
        }
        match event.deep_status.as_ref() {
            Some(status) => {
                state.provider = status.provider.clone();
                state.workers = status.workers;
                state.throughput_per_second = status.throughput_per_second;
                state.eta_seconds = status.eta_seconds;
                state.stage_processed = status.processed;
                state.stage_total = status.total;
                state.stage_percentage = (status.total > 0)
                    .then(|| (status.processed as f32 / status.total as f32) * 100.0);
            }
            None if event.phase == "fast" && event.total > 0 => {
                state.stage_processed = event.processed;
                state.stage_total = event.total;
                state.stage_percentage = Some(event.percentage);
            }
            None => {
                state.stage_processed = 0;
                state.stage_total = 0;
                state.stage_percentage = None;
                state.throughput_per_second = None;
                state.eta_seconds = None;
            }
        }
    })
}

fn apply_stage(run_id: u64, stage: pack::PackStage) -> Option<TrainingSnapshot> {
    match stage {
        pack::PackStage::Materializing => {
            snapshot::enter_indeterminate_stage(run_id, "fast", "materialize_corpus")
        }
        pack::PackStage::DeepUnion { planned } => snapshot::update(run_id, |state| {
            state.phase = "deep".to_string();
            state.step = Some("deep_union".to_string());
            state.deep_planned = planned;
            state.deep_total = planned;
            state.deep_processed = 0;
            state.deep_cached = 0;
            state.stage_processed = 0;
            state.stage_total = 0;
            state.stage_percentage = None;
        }),
        pack::PackStage::MeasuringLight => {
            snapshot::enter_indeterminate_stage(run_id, "deep", pack::MEASURE_LIGHT_STEP)
        }
        pack::PackStage::Fitting { index, total, name } => snapshot::update(run_id, |state| {
            state.phase = "fit".to_string();
            state.step = Some("fit_view".to_string());
            state.current_substyle = Some(name);
            state.fit_index = index;
            state.fit_total = total;
            state.stage_processed = 0;
            state.stage_total = 0;
            state.stage_percentage = None;
            state.throughput_per_second = None;
            state.eta_seconds = None;
        }),
        pack::PackStage::Fitted {
            role,
            photos,
            light,
            white,
        } => snapshot::update(run_id, |state| match role {
            pack::PackMemberRole::Signature => {
                state.learned_photos = photos;
                state.learned_light = light;
                state.learned_white = white;
            }
            pack::PackMemberRole::BlackWhite => state.learned_black_white = photos,
            pack::PackMemberRole::Collection => {}
        }),
        pack::PackStage::Persisting => {
            snapshot::enter_indeterminate_stage(run_id, "persist", "commit_family")
        }
    }
}
