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

//! One pack, one transaction.
//!
//! A pack is a signature, N declared collections and — when the corpus shows
//! one — a black-and-white look. This module owns the contract and the single
//! extraction; [`driver`] owns the pipeline; `xmp` materializes the Library
//! corpus, plans each view and turns deep results into fit inputs.
//!
//! The corpus is scanned once and the whole family commits together, so a crash
//! cannot leave a signature without its substyles. The deduplicated deep union
//! extracts each photographic identity once, even when a photo belongs to two
//! collections.
//!
//! Each view plans exactly as it would alone (same model math, deep cap, seed,
//! provenance policy); only the extraction is shared.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use redlnx_engine::profiling::deep_pass::{DEFAULT_MAX_DEEP_SAMPLES, ProfilingHeartbeatGuard};

use crate::logging::log_info;
use crate::types::{PackStyleOutcome, RuntimeSettings, StyleProfilingResult};

use super::{
    LrcatTrainHooks, deep_exec_config_for_training, deep_provider_label, evidence_store,
    load_profiling_feature_cache, load_scene_classifier_model, service,
};

pub mod commit;
pub(crate) mod driver;
pub mod learned;
pub mod personal;
pub mod refit;
pub mod versions;
pub(crate) mod views;
mod xmp;

pub use commit::{PackCommitPaths, commit_pack_family};
pub use views::LEGACY_PACK_REFUSAL;

/// Where the corpus comes from: the flagged Library sources. The curation is a
/// catalog fact, so membership, develops and fingerprints are resolved from
/// the Store before the run and arrive here already decided. A sidecar
/// appears only as the carrier of a row the catalog holds no develop for.
pub struct PackSource {
    pub xmp_files: Vec<String>,
    pub catalog_develops: Vec<super::CatalogDevelopInput>,
    pub pre_excluded_bridge_applied: u32,
}

/// One declared collection. `source_id` is stable across runs: a join
/// addresses a collection by it, never by display name.
pub struct PackCollectionRequest {
    pub source_id: String,
    pub name: String,
    pub genre: Option<String>,
    /// Membership by source path: a group is a set of files. Paths arrive
    /// verbatim: a sidecar is resolved to its RAW by the same resolver the
    /// ingest used, never by stripping an extension here.
    pub member_paths: Vec<String>,
}

pub struct PackTrainRequest {
    pub source: PackSource,
    pub pack_id: String,
    pub pack_name: String,
    /// Set when joining: the signature is refitted over the pack's stored
    /// samples plus this run's.
    pub join_existing: bool,
    pub genre: Option<String>,
    pub description: Option<String>,
    pub creator: Option<String>,
    pub deep_profile: Option<bool>,
    pub collections: Vec<PackCollectionRequest>,
}

/// What a member of the family IS. The frontend and a later join both address
/// members by role; `source_id` alone cannot tell the signature from the B&W
/// look, since neither carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackMemberRole {
    Signature,
    Collection,
    BlackWhite,
}

/// A fitted family, still entirely in memory.
pub struct PackFamily {
    /// Fitted again from the stored samples alone ([`refit`]): the commit
    /// replaces what the pack's styles learned and nothing else of them.
    pub refit: bool,
    pub signature: PackMember,
    pub substyles: Vec<PackMember>,
    pub evidence: Vec<evidence_store::EvidenceRecord>,
    pub provenance_summary: redlnx_common::ProvenanceSummary,
    pub counters: PackCounters,
}

pub struct PackMember {
    pub role: PackMemberRole,
    pub source_id: Option<String>,
    pub member_count: usize,
    pub profile: redlnx_common::StyleProfile,
    pub result: StyleProfilingResult,
}

impl PackMember {
    pub fn outcome(&self) -> PackStyleOutcome {
        PackStyleOutcome {
            role: self.role,
            source_id: self.source_id.clone(),
            member_count: self.member_count,
            result: self.result.clone(),
        }
    }
}

#[derive(Default, Clone)]
pub struct PackCounters {
    pub unique_fast: usize,
    pub unique_deep_planned: usize,
    pub unique_deep_executed: usize,
    pub deep_cache_hits: usize,
    pub deep_cache_misses: usize,
    pub reused_evidence_samples: usize,
    pub fits: usize,
    pub workers: usize,
    pub provider: Option<String>,
    pub membership: Vec<(String, usize)>,
    pub materialize_seconds: f64,
    pub extract_seconds: f64,
    pub fit_seconds: f64,
}

pub struct PackTrainContext<'a> {
    pub settings: RuntimeSettings,
    pub hooks: &'a LrcatTrainHooks<'a>,
    /// Existing evidence archive, read once by the caller. Empty is a valid
    /// state; a join over an empty archive is refused, never guessed.
    pub existing_evidence: Vec<evidence_store::EvidenceRecord>,
    pub stage: Arc<dyn Fn(PackStage) + Send + Sync>,
}

/// Coarse stage of the transaction. Separate from the per-record progress hook
/// because these stages have no denominator.
pub enum PackStage {
    Materializing,
    /// The deep union owns the run; carries the planned identity count. Models
    /// may still be loading: the finer step comes from the heartbeat.
    DeepUnion {
        planned: usize,
    },
    /// Every record is done; the light is read on one RAW per sequence. The
    /// deep reporter counts the probes under [`MEASURE_LIGHT_STEP`].
    MeasuringLight,
    Fitting {
        index: usize,
        total: usize,
        name: String,
    },
    /// A view's fit ended: the photos its model learned from and whether it
    /// fitted the light and the white-balance offsets.
    Fitted {
        role: PackMemberRole,
        photos: usize,
        light: bool,
        white: bool,
    },
    Persisting,
}

/// Step of the light measuring after the deep union's last record.
pub const MEASURE_LIGHT_STEP: &str = "measure_light";

pub fn train_style_pack(
    request: PackTrainRequest,
    ctx: PackTrainContext<'_>,
) -> Result<PackFamily, String> {
    if request.collections.is_empty() {
        return Err("A pack needs at least one declared collection".to_string());
    }
    if request.pack_name.trim().is_empty() {
        return Err("Pack name cannot be empty".to_string());
    }
    xmp::train(request, ctx)
}

/// The stable identity of a photographic subject: its file.
///
/// Case folding follows the target platform's filesystem: on Windows two
/// spellings of a path are one photo, on Linux two files. Union dedup and
/// explicit Library membership both compare through here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PhotoIdentity {
    path: String,
}

pub(crate) fn photo_identity(raw_path: &std::path::Path) -> PhotoIdentity {
    let path = raw_path.to_string_lossy().replace('\\', "/");
    PhotoIdentity {
        path: if cfg!(windows) {
            path.to_lowercase()
        } else {
            path
        },
    }
}

/// Deep budget of one view. Held here so a pack view can never be handed a
/// smaller budget than it would get alone.
pub(crate) fn view_deep_cap() -> usize {
    DEFAULT_MAX_DEEP_SAMPLES
}

/// One entry of the deduplicated extraction union.
pub(crate) struct DeepUnionEntry<'a> {
    pub(crate) raw_path: &'a std::path::Path,
    pub(crate) adjustments: &'a redlnx_common::DevelopSettings,
    pub(crate) touch_time_unix_seconds: Option<i64>,
}

pub(crate) struct DeepUnionOutcome {
    /// `plan_index` is the position in the union, not in any view.
    pub(crate) results: Vec<service::DeepResult>,
    pub(crate) cache_hits: usize,
    pub(crate) cache_misses: usize,
    pub(crate) to_extract: usize,
    pub(crate) successful: usize,
    pub(crate) failed: usize,
    pub(crate) workers: usize,
    pub(crate) provider: Option<String>,
}

pub(crate) struct DeepUnionCtx<'a> {
    pub(crate) source_label: &'static str,
    pub(crate) stage: &'a (dyn Fn(PackStage) + Send + Sync),
    pub(crate) settings: &'a RuntimeSettings,
    pub(crate) hooks: &'a LrcatTrainHooks<'a>,
    pub(crate) heartbeat: &'a ProfilingHeartbeatGuard,
    pub(crate) profile_raw_dimension: u32,
    pub(crate) total_fast: usize,
    pub(crate) fast_successful: usize,
    pub(crate) fast_failed: usize,
    pub(crate) selected: usize,
}

/// The single extraction of a pack run. Models, cache and worker budget are
/// taken once for the whole union; the per-view fits consume its results.
///
/// The reporter starts before the models load. Cache verdicts are resolved
/// inside the pipeline per item: each costs a RAW head+tail read, too slow to
/// take serially up front.
pub(crate) fn run_deep_union(
    entries: &[DeepUnionEntry<'_>],
    ctx: DeepUnionCtx<'_>,
) -> DeepUnionOutcome {
    let exec_config = deep_exec_config_for_training(ctx.settings);
    let planned = entries.len();
    let raw_processor = Arc::new(redlnx_core::RawProcessor::with_max_dimension(
        ctx.profile_raw_dimension,
    ));
    let deep_done = Arc::new(AtomicUsize::new(0));
    let deep_ok_count = Arc::new(AtomicUsize::new(0));
    let deep_fail_count = Arc::new(AtomicUsize::new(0));
    let cache_hits = Arc::new(AtomicUsize::new(0));
    let cache_misses = Arc::new(AtomicUsize::new(0));
    let cancelled_snapshot = Arc::new(AtomicBool::new(ctx.hooks.cancelled.load(Ordering::Relaxed)));
    let live = service::DeepReporterLive::warming_up(Arc::clone(&cache_hits));
    let deep_progress_total = ctx.total_fast + planned;

    let progress_handle = (planned > 0).then(|| {
        service::spawn_deep_progress_reporter(service::DeepReporterParams {
            progress: Arc::clone(&ctx.hooks.progress),
            snapshot: Arc::clone(&ctx.heartbeat.snapshot),
            cancelled: Arc::clone(&cancelled_snapshot),
            done: Arc::clone(&deep_done),
            ok: Arc::clone(&deep_ok_count),
            fail: Arc::clone(&deep_fail_count),
            parallelism: exec_config.parallelism,
            deep_stage_total: planned,
            total_fast: ctx.total_fast,
            successful: ctx.fast_successful,
            failed: ctx.fast_failed,
            deep_progress_total,
            deep_selected: ctx.selected,
            deep_planned: planned,
            live: live.clone(),
        })
    });

    let warmup_step = |step: &str| {
        ctx.heartbeat.update(
            "deep",
            step,
            ctx.total_fast,
            deep_progress_total,
            ctx.fast_successful,
            ctx.fast_failed,
            None,
            None,
        );
    };

    warmup_step("loading_scene_model");
    let scene_started = std::time::Instant::now();
    let scene = (planned > 0)
        .then(|| load_scene_classifier_model(exec_config.parallelism))
        .flatten();
    let scene_model_ms = scene_started.elapsed().as_millis();
    let scene_classifier = scene.as_ref().map(|loaded| Arc::clone(&loaded.model));

    warmup_step("preparing_feature_cache");
    let cache_started = std::time::Instant::now();
    let feature_cache = (planned > 0)
        .then(|| load_profiling_feature_cache(&scene_classifier))
        .flatten();
    let feature_cache_init_ms = cache_started.elapsed().as_millis();

    let provider = deep_provider_label(&scene_classifier);
    live.set_provider(provider.clone());

    let work_items: Vec<service::DeepWorkItem<'_>> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| service::DeepWorkItem {
            plan_index: index,
            raw_path: entry.raw_path,
            adjustments: entry.adjustments,
            touch_time_unix_seconds: entry.touch_time_unix_seconds,
        })
        .collect();

    let worker_ctx = service::DeepWorkerCtx {
        source_label: ctx.source_label,
        raw_processor: &raw_processor,
        scene_classifier: &scene_classifier,
        heartbeat: ctx.heartbeat,
        cancelled: ctx.hooks.cancelled,
        paused: ctx.hooks.paused,
        deep_done: &deep_done,
        deep_ok_count: &deep_ok_count,
        deep_fail_count: &deep_fail_count,
        sample_cooldown: exec_config.sample_cooldown,
        feature_cache: feature_cache.as_ref(),
        deep_cache_hits: &cache_hits,
        deep_cache_misses: &cache_misses,
        seen: &live.seen,
        probes: &live.probes,
    };
    live.start_extracting();
    let pipeline_started = std::time::Instant::now();
    let mut parallel_results =
        service::run_bounded_deep_pipeline(&worker_ctx, &work_items, exec_config.parallelism);
    // The reporter, there with a planned record, follows the heartbeat onto
    // the new step.
    if planned > 0 {
        ctx.heartbeat
            .update_step("deep", MEASURE_LIGHT_STEP, String::new(), String::new());
        (ctx.stage)(PackStage::MeasuringLight);
    }
    service::record_white_points(&worker_ctx, &mut parallel_results, exec_config.parallelism);
    let pipeline_ms = pipeline_started.elapsed().as_millis();
    if let Some(handle) = progress_handle {
        let _ = handle.join();
    }

    let scene_sessions = scene_classifier
        .as_ref()
        .map(|classifier| classifier.session_count())
        .unwrap_or(0);
    let hits = cache_hits.load(Ordering::Relaxed);
    let misses = cache_misses.load(Ordering::Relaxed);
    let scene_model_cache = model_cache_label(scene.as_ref().map(|loaded| loaded.cached));
    let provider_label = provider.as_deref().unwrap_or("none");
    log_info(format!(
        "{source} pack deep warmup: scene_model_ms={scene_model_ms} \
         scene_model_cache={scene_model_cache} feature_cache_init_ms={feature_cache_init_ms} \
         pipeline_ms={pipeline_ms} provider={provider_label} \
         scene_sessions={scene_sessions}",
        source = ctx.source_label,
    ));
    log_info(format!(
        "{source} pack deep union: budget={budget} unique_planned={planned} \
         to_extract={misses} cache hits={hits} misses={misses} provider={provider_label} \
         scene_sessions={scene_sessions}",
        source = ctx.source_label,
        budget = exec_config.parallelism,
    ));

    DeepUnionOutcome {
        results: parallel_results.into_iter().flatten().collect(),
        cache_hits: hits,
        // A miss is an extraction this run performed: the same number.
        cache_misses: misses,
        to_extract: misses,
        successful: deep_ok_count.load(Ordering::Relaxed),
        failed: deep_fail_count.load(Ordering::Relaxed),
        workers: exec_config.parallelism,
        provider,
    }
}

fn model_cache_label(cached: Option<bool>) -> &'static str {
    match cached {
        Some(true) => "hit",
        Some(false) => "cold",
        None => "absent",
    }
}

/// Where one corpus record sits in the extraction union.
pub(crate) type UnionPositions = HashMap<usize, usize>;

/// Re-index the shared extraction back into one view, in that view's own
/// selection order.
///
/// Burst collapse and event grouping read the sample sequence,
/// so union order would train a different model than the view trained alone.
pub(crate) fn results_for_view(
    union_results: &[service::DeepResult],
    selection: &[driver::ViewSelection],
    positions: &UnionPositions,
) -> Vec<service::DeepResult> {
    let by_position: HashMap<usize, &service::DeepResult> = union_results
        .iter()
        .map(|result| (result.plan_index, result))
        .collect();
    selection
        .iter()
        .filter_map(|item| {
            let position = positions.get(&item.corpus_index)?;
            let source = by_position.get(position)?;
            Some(service::DeepResult {
                plan_index: item.plan_index,
                raw_path: source.raw_path.clone(),
                content_fingerprint: source.content_fingerprint.clone(),
                feature_row: source.feature_row.clone(),
                feature_sig: source.feature_sig.clone(),
                wb_features: source.wb_features.clone(),
                adjustments: source.adjustments.clone(),
                exif_diagnostics: source.exif_diagnostics.clone(),
                touch_time_unix_seconds: source.touch_time_unix_seconds,
            })
        })
        .collect()
}
