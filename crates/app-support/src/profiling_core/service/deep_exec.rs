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

//! Deep-execution engine of the profiling service: one worker body and one
//! bounded two-stage pipeline (RAW-prep producers → scene batcher →
//! finishing consumers) behind the pack's deep union. Every record carries a stable
//! content fingerprint, the evidence identity.

use crate::logging::{log_error, log_warn};
use redlnx_common::{DevelopSettings, ImageFeatures, StyleAdjustmentPreview};
use redlnx_core::{ExifExtractionDiagnostics, RawProcessor};
use redlnx_engine::adaptive_model::{feature_signature, feature_vector_with_context};
use redlnx_engine::auto_white_sequences::ProbeProgress;
use redlnx_engine::profiling::ProfilingAccumulator;
use redlnx_engine::profiling::deep_pass::*;
use redlnx_ml::{ONNX_INFERENCE_STACK_BYTES, SceneClassifier};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use super::super::feature_cache::{CachedPhotoFeatures, ProfilingFeatureCache};
use super::super::pack::MEASURE_LIGHT_STEP;
use super::super::{
    DeepProgressLifecycle, ProfileProgressEvent, deep_producer_cap,
    exif_diagnostics_from_cached_features, wait_if_profiling_paused,
};

/// One deep-pass work item, normalized across sources. Borrows the parsed
/// record's data; `plan_index` is the caller's stable index into its own
/// planning arrays (for the XMP path: the position in the prepared list).
pub(crate) struct DeepWorkItem<'a> {
    pub(crate) plan_index: usize,
    pub(crate) raw_path: &'a std::path::Path,
    pub(crate) adjustments: &'a DevelopSettings,
    pub(crate) touch_time_unix_seconds: Option<i64>,
}

/// One deep-pass record's results, carried out of the pipeline workers.
pub(crate) struct DeepResult {
    pub(crate) plan_index: usize,
    pub(crate) raw_path: String,
    /// Always present for a successful deep training record.
    pub(crate) content_fingerprint: Option<String>,
    pub(crate) feature_row: Vec<f32>,
    pub(crate) feature_sig: redlnx_common::FeatureSignature,
    pub(crate) wb_features: ImageFeatures,
    pub(crate) adjustments: DevelopSettings,
    pub(crate) exif_diagnostics: ExifExtractionDiagnostics,
    pub(crate) touch_time_unix_seconds: Option<i64>,
}

enum PreparedInferenceItem {
    Ready(PreparedDeepSample),
    Outcome(DeepSampleOutcome),
    Error(&'static str),
}

/// Shared context for one deep-pass run.
pub(crate) struct DeepWorkerCtx<'a> {
    /// Log label of the corpus.
    pub(crate) source_label: &'static str,
    pub(crate) raw_processor: &'a RawProcessor,
    pub(crate) scene_classifier: &'a Option<Arc<SceneClassifier>>,
    pub(crate) heartbeat: &'a ProfilingHeartbeatGuard,
    pub(crate) cancelled: &'a AtomicBool,
    pub(crate) paused: &'a AtomicBool,
    pub(crate) deep_done: &'a AtomicUsize,
    pub(crate) deep_ok_count: &'a AtomicUsize,
    pub(crate) deep_fail_count: &'a AtomicUsize,
    pub(crate) sample_cooldown: std::time::Duration,
    /// Per-photo feature cache (`None` when disabled): a hit skips decode +
    /// features + scene inference for this record.
    pub(crate) feature_cache: Option<&'a ProfilingFeatureCache>,
    /// Cache hits; live, read by the reporter during the run.
    pub(crate) deep_cache_hits: &'a AtomicUsize,
    pub(crate) deep_cache_misses: &'a AtomicUsize,
    /// What the completed records add up to; the reporter reads it.
    pub(crate) seen: &'a Mutex<DeepSeen>,
    /// The light probes planned and done after the last record; the reporter
    /// reads it.
    pub(crate) probes: &'a ProbeProgress,
}

impl DeepWorkerCtx<'_> {
    /// Fold one completed record into [`DeepSeen`], before it counts as done.
    fn see(&self, result: &DeepResult) {
        self.seen
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .add(result);
    }
}

/// The records the deep pass has completed so far, in completion order: the
/// look of their develops and how many photos the scene model gave each label.
#[derive(Default)]
pub(crate) struct DeepSeen {
    look: ProfilingAccumulator,
    scenes: HashMap<String, usize>,
}

impl DeepSeen {
    fn add(&mut self, result: &DeepResult) {
        self.look.add(&result.adjustments);
        // Scores exist only where the scene model ran; without them the label
        // is the decoder's guess.
        if !result.wb_features.scene_type_scores.is_empty()
            && let Some(label) = &result.wb_features.scene_type
        {
            *self.scenes.entry(label.as_str().to_string()).or_default() += 1;
        }
    }

    /// The running look and the scene counts, most frequent first.
    fn report(&self) -> (Option<StyleAdjustmentPreview>, Vec<(String, usize)>) {
        let mut scenes: Vec<(String, usize)> = self
            .scenes
            .iter()
            .map(|(label, count)| (label.clone(), *count))
            .collect();
        scenes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        (self.look.running_preview(), scenes)
    }
}

fn fingerprint_completed_deep_record(
    source_label: &str,
    raw_path: &std::path::Path,
    deep_ok_count: &AtomicUsize,
    deep_fail_count: &AtomicUsize,
) -> Option<String> {
    let _io_permit = redlnx_engine::feature_io::feature_io_gate().enter();
    match redlnx_core::content_identity::fingerprint_file_tagged(raw_path) {
        Ok(fingerprint) => {
            deep_ok_count.fetch_add(1, Ordering::Relaxed);
            Some(fingerprint)
        }
        Err(error) => {
            deep_fail_count.fetch_add(1, Ordering::Relaxed);
            log_warn(format!(
                "{source_label} deep sample fingerprint failed raw='{}' reason='{}'",
                raw_path.display(),
                error
            ));
            None
        }
    }
}

/// Turn a cache hit into this run's result.
///
/// The cached features are the model input and round-trip losslessly, so the
/// result equals a fresh compute; only the EXIF extraction-source provenance is
/// unknown, and coverage counts derive from the cached metadata.
fn cached_deep_result(item: &DeepWorkItem<'_>, cached: CachedPhotoFeatures) -> DeepResult {
    let feature_row = feature_vector_with_context(&cached.features, Some(item.adjustments));
    let feature_sig = feature_signature(&cached.features);
    let exif_diagnostics = exif_diagnostics_from_cached_features(&cached.features);
    DeepResult {
        plan_index: item.plan_index,
        raw_path: item.raw_path.to_string_lossy().to_string(),
        content_fingerprint: Some(cached.content_fingerprint),
        feature_row,
        feature_sig,
        wb_features: cached.features,
        adjustments: item.adjustments.clone(),
        exif_diagnostics,
        touch_time_unix_seconds: item.touch_time_unix_seconds,
    }
}

/// Ask the cache about an item, right where the pipeline reached it.
///
/// The key is the photo's content identity, so this opens the RAW: it takes an
/// I/O permit from the same gate the decode uses, and never runs outside a
/// bounded producer.
fn resolve_deferred_cache(
    ctx: &DeepWorkerCtx<'_>,
    item: &DeepWorkItem<'_>,
) -> Option<CachedPhotoFeatures> {
    let cache = ctx.feature_cache?;
    ctx.heartbeat.update_step(
        "deep",
        "checking_cache",
        item.raw_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        item.raw_path.to_string_lossy().into_owned(),
    );
    let _io_permit = redlnx_engine::feature_io::feature_io_gate().enter();
    cache.load(item.raw_path, ctx.raw_processor.max_dimension)
}

fn finalize_deep_outcome(
    ctx: &DeepWorkerCtx<'_>,
    item: &DeepWorkItem<'_>,
    result: Result<DeepSampleOutcome, &'static str>,
) -> Option<DeepResult> {
    let raw_path = item.raw_path;
    let label = ctx.source_label;
    match result {
        Ok(outcome) => {
            if should_log_exif_diagnostics(
                &outcome.exif_diagnostics,
                outcome.timings.extract_exif_ms,
            ) {
                log_exif_diagnostics(
                    label,
                    raw_path,
                    outcome.timings.extract_exif_ms,
                    &outcome.exif_diagnostics,
                );
            }

            if outcome.timings.total_ms() >= 1500
                || raw_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("dng"))
                    .unwrap_or(false)
            {
                log_deep_sample_diagnostics(
                    label,
                    raw_path,
                    if outcome.sample.is_some() {
                        "ok"
                    } else {
                        "failed"
                    },
                    outcome.timings,
                    if outcome.sample.is_some() {
                        None
                    } else {
                        outcome
                            .failure_reason
                            .as_deref()
                            .or(Some("decode_or_feature_extraction_failed"))
                    },
                );
            }

            if let Some(sample) = outcome.sample {
                let exif_diagnostics = outcome.exif_diagnostics;
                let feature_row =
                    feature_vector_with_context(&sample.features, Some(&sample.adjustments));
                let feature_sig = feature_signature(&sample.features);
                let fingerprint = fingerprint_completed_deep_record(
                    label,
                    raw_path,
                    ctx.deep_ok_count,
                    ctx.deep_fail_count,
                )?;
                if let Some(cache) = ctx.feature_cache {
                    cache.store(
                        raw_path,
                        &fingerprint,
                        ctx.raw_processor.max_dimension,
                        &sample.features,
                    );
                }
                let content_fingerprint = Some(fingerprint);
                Some(DeepResult {
                    plan_index: item.plan_index,
                    raw_path: raw_path.to_string_lossy().to_string(),
                    content_fingerprint,
                    feature_row,
                    feature_sig,
                    wb_features: sample.features,
                    adjustments: sample.adjustments,
                    exif_diagnostics,
                    touch_time_unix_seconds: item.touch_time_unix_seconds,
                })
            } else {
                if !ctx.cancelled.load(Ordering::Relaxed) {
                    ctx.deep_fail_count.fetch_add(1, Ordering::Relaxed);
                    log_warn(format!(
                        "{label} deep sample failed raw='{}' reason='{}'",
                        raw_path.display(),
                        outcome.failure_reason.as_deref().unwrap_or("unknown"),
                    ));
                }
                None
            }
        }
        Err(reason) => {
            if !ctx.cancelled.load(Ordering::Relaxed) {
                ctx.deep_fail_count.fetch_add(1, Ordering::Relaxed);
                log_deep_sample_diagnostics(
                    label,
                    raw_path,
                    "crashed",
                    DeepSampleStageTimings::default(),
                    Some(reason),
                );
                log_error(format!(
                    "{label} deep sample crashed raw='{}' reason='{}'",
                    raw_path.display(),
                    reason
                ));
            }
            None
        }
    }
}

/// Bounded two-stage deep pass: RAW-preparation producers feed the
/// already-loaded inference consumers without materializing the run.
///
/// Each item is asked of the cache **inside** its producer, immediately before
/// RAW preparation, so a hit costs one gated lookup and a miss starts decoding
/// at once. Output order matches input order.
pub(crate) fn run_bounded_deep_pipeline(
    ctx: &DeepWorkerCtx<'_>,
    items: &[DeepWorkItem<'_>],
    inference_parallelism: usize,
) -> Vec<Option<DeepResult>> {
    let mut outputs: Vec<Option<DeepResult>> =
        std::iter::repeat_with(|| None).take(items.len()).collect();
    let pending: Vec<usize> = (0..items.len()).collect();
    if pending.is_empty() {
        return outputs;
    }

    let producer_count = pending.len().min(deep_producer_cap(inference_parallelism));
    let consumer_count = pending.len().min(inference_parallelism.max(1));
    tracing::info!(
        producers = producer_count,
        consumers = consumer_count,
        budget = inference_parallelism,
        pending = pending.len(),
        "deep bounded pipeline: RAW-prep producers scaled to budget (RAW decode I/O gate stays HDD-safe)"
    );
    let next_job = AtomicUsize::new(0);
    let (ready_tx, ready_rx) = mpsc::sync_channel(consumer_count.saturating_mul(2).max(2));
    let (scene_tx, scene_rx) = mpsc::sync_channel(consumer_count.saturating_mul(2).max(2));
    let scene_rx = Mutex::new(scene_rx);
    let (result_tx, result_rx) = mpsc::channel();

    std::thread::scope(|scope| {
        for _ in 0..producer_count {
            let ready_tx = ready_tx.clone();
            let hit_tx = result_tx.clone();
            let pending = &pending;
            let next_job = &next_job;
            scope.spawn(move || {
                loop {
                    let job = next_job.fetch_add(1, Ordering::Relaxed);
                    let Some(&index) = pending.get(job) else {
                        break;
                    };
                    let item = &items[index];
                    if !ctx.sample_cooldown.is_zero() {
                        std::thread::sleep(ctx.sample_cooldown);
                    }
                    if wait_if_profiling_paused(ctx.paused, ctx.cancelled).is_err()
                        || ctx.cancelled.load(Ordering::Relaxed)
                    {
                        if ready_tx
                            .send((index, Err("cancelled during deep preparation")))
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    if let Some(cached) = resolve_deferred_cache(ctx, item) {
                        ctx.deep_cache_hits.fetch_add(1, Ordering::Relaxed);
                        let result = cached_deep_result(item, cached);
                        ctx.see(&result);
                        ctx.deep_ok_count.fetch_add(1, Ordering::Relaxed);
                        ctx.deep_done.fetch_add(1, Ordering::Relaxed);
                        if hit_tx.send((index, Some(result))).is_err() {
                            break;
                        }
                        continue;
                    }
                    ctx.deep_cache_misses.fetch_add(1, Ordering::Relaxed);
                    let preparation =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            prepare_deep_sample(
                                ctx.raw_processor,
                                ctx.heartbeat,
                                item.raw_path,
                                item.adjustments.clone(),
                            )
                        }))
                        .map_err(|_| "panic during deep sample preparation");
                    if ready_tx.send((index, preparation)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(ready_tx);

        // Measured on the canonical 384px model on CUDA: batch>1 is ~4.7x slower
        // and changes axis scores, so the classifier takes one frame a batch.
        let scene_batch_size = 1;
        std::thread::Builder::new()
            .name("redlnx-scene-batcher".to_string())
            .stack_size(ONNX_INFERENCE_STACK_BYTES)
            .spawn_scoped(scope, move || {
                while let Ok(first) = ready_rx.recv() {
                    let mut batch = vec![first];
                    while batch.len() < scene_batch_size {
                        match ready_rx.try_recv() {
                            Ok(next) => batch.push(next),
                            Err(_) => break,
                        }
                    }
                    let mut indices = Vec::new();
                    let mut samples = Vec::new();
                    for (index, preparation) in batch {
                        match preparation {
                            Ok(DeepSamplePreparation::Ready(sample)) => {
                                indices.push(index);
                                samples.push(sample);
                            }
                            Ok(DeepSamplePreparation::Failed(outcome)) => {
                                if scene_tx
                                    .send((index, PreparedInferenceItem::Outcome(outcome)))
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            Err(reason) => {
                                if scene_tx
                                    .send((index, PreparedInferenceItem::Error(reason)))
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                    }
                    if !samples.is_empty() {
                        let classified = classify_prepared_deep_samples(
                            samples,
                            ctx.scene_classifier,
                            ctx.heartbeat,
                        );
                        for (index, sample) in indices.into_iter().zip(classified) {
                            if scene_tx
                                .send((index, PreparedInferenceItem::Ready(sample)))
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
            })
            .expect("spawn bounded scene batcher");

        for _ in 0..consumer_count {
            let result_tx = result_tx.clone();
            let scene_rx = &scene_rx;
            std::thread::Builder::new()
                .name("redlnx-deep-consumer".to_string())
                .stack_size(ONNX_INFERENCE_STACK_BYTES)
                .spawn_scoped(scope, move || {
                    loop {
                        let message = {
                            let receiver =
                                scene_rx.lock().unwrap_or_else(|error| error.into_inner());
                            receiver.recv()
                        };
                        let Ok((index, item)) = message else {
                            break;
                        };
                        let outcome = match item {
                            PreparedInferenceItem::Ready(sample) => {
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    finish_prepared_deep_sample(sample)
                                }))
                                .map_err(|_| "panic finishing a deep sample")
                            }
                            PreparedInferenceItem::Outcome(outcome) => Ok(outcome),
                            PreparedInferenceItem::Error(reason) => Err(reason),
                        };
                        let result = finalize_deep_outcome(ctx, &items[index], outcome);
                        if let Some(result) = &result {
                            ctx.see(result);
                        }
                        ctx.deep_done.fetch_add(1, Ordering::Relaxed);
                        if result_tx.send((index, result)).is_err() {
                            break;
                        }
                    }
                })
                .expect("spawn bounded deep inference consumer");
        }
        drop(result_tx);

        // Exactly one message per pending item (a deferred hit from its
        // producer, the rest from a consumer), so the drain count is exact.
        for _ in 0..pending.len() {
            if let Ok((index, result)) = result_rx.recv() {
                outputs[index] = result;
            }
        }
    });

    outputs
}

/// The Develop's automatic white point of every record and the light
/// measured at it, per light sequence across the run
/// ([`redlnx_engine::auto_white_sequences`]), on as many threads as the
/// producers. Pausing holds the next probe, cancelling skips it.
pub(crate) fn record_white_points(
    ctx: &DeepWorkerCtx<'_>,
    results: &mut [Option<DeepResult>],
    inference_parallelism: usize,
) {
    let mut photos: Vec<(&std::path::Path, &mut ImageFeatures)> = results
        .iter_mut()
        .flatten()
        .map(|result| {
            (
                std::path::Path::new(&result.raw_path),
                &mut result.wb_features,
            )
        })
        .collect();
    let proceed = |path: &std::path::Path| {
        ctx.heartbeat.update_step(
            "deep",
            MEASURE_LIGHT_STEP,
            format!("deep:{}", path.display()),
            path.to_string_lossy().into_owned(),
        );
        wait_if_profiling_paused(ctx.paused, ctx.cancelled).is_ok()
            && !ctx.cancelled.load(Ordering::Relaxed)
    };
    redlnx_engine::auto_white_sequences::record_sequence_points(
        &mut photos,
        deep_producer_cap(inference_parallelism),
        None,
        true,
        &proceed,
        Some(ctx.probes),
    );
}

/// Reporter state that is unknown when it starts: the provider, the cache reuse
/// count, whether extraction has started or models are still loading, what
/// the completed records add up to, and the light probes read after them.
#[derive(Clone)]
pub(crate) struct DeepReporterLive {
    pub(crate) provider: Arc<Mutex<Option<String>>>,
    pub(crate) cache_hits: Arc<AtomicUsize>,
    pub(crate) extracting: Arc<AtomicBool>,
    pub(crate) seen: Arc<Mutex<DeepSeen>>,
    pub(crate) probes: Arc<ProbeProgress>,
}

impl DeepReporterLive {
    /// Warmup-aware: nothing known yet, the extraction has not started.
    pub(crate) fn warming_up(cache_hits: Arc<AtomicUsize>) -> Self {
        Self {
            provider: Arc::new(Mutex::new(None)),
            cache_hits,
            extracting: Arc::new(AtomicBool::new(false)),
            seen: Arc::default(),
            probes: Arc::default(),
        }
    }

    pub(crate) fn set_provider(&self, provider: Option<String>) {
        if let Ok(mut current) = self.provider.lock() {
            *current = provider;
        }
    }

    pub(crate) fn start_extracting(&self) {
        self.extracting.store(true, Ordering::Relaxed);
    }
}

/// Per-run inputs of the deep progress reporter thread.
pub(crate) struct DeepReporterParams {
    pub(crate) progress: Arc<dyn Fn(ProfileProgressEvent) + Send + Sync>,
    pub(crate) snapshot: Arc<Mutex<ProfilingHeartbeatSnapshot>>,
    pub(crate) cancelled: Arc<AtomicBool>,
    pub(crate) done: Arc<AtomicUsize>,
    pub(crate) ok: Arc<AtomicUsize>,
    pub(crate) fail: Arc<AtomicUsize>,
    pub(crate) parallelism: usize,
    /// Denominator of the deep stage and the count that ends the reporter.
    /// It is the number of items the pipeline will complete — planned
    /// identities where the verdicts are deferred, fresh records where the
    /// caller resolved them while planning.
    pub(crate) deep_stage_total: usize,
    pub(crate) total_fast: usize,
    pub(crate) successful: usize,
    pub(crate) failed: usize,
    pub(crate) deep_progress_total: usize,
    pub(crate) deep_selected: usize,
    pub(crate) deep_planned: usize,
    pub(crate) live: DeepReporterLive,
}

/// Spawn the 500ms deep progress reporter: reads the shared atomic counters
/// and the heartbeat snapshot, emits one `ProfileProgressEvent` per tick.
///
/// May start before the first model load (the heartbeat carries the step, this
/// thread the clock). Throughput and ETA count from extraction start, never from
/// warmup. Once the heartbeat is on [`MEASURE_LIGHT_STEP`] the stage counts the
/// light probes instead, with the same estimator. Exits on cancellation or when
/// every planned item and every planned probe has completed.
pub(crate) fn spawn_deep_progress_reporter(
    params: DeepReporterParams,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let DeepReporterParams {
            progress,
            snapshot,
            cancelled,
            done,
            ok,
            fail,
            parallelism,
            deep_stage_total,
            total_fast,
            successful,
            failed,
            deep_progress_total,
            deep_selected,
            deep_planned,
            live,
        } = params;
        let interval = std::time::Duration::from_millis(500);
        let mut extract_started: Option<std::time::Instant> = None;
        let mut lifecycle = DeepProgressLifecycle::new(parallelism, deep_stage_total);
        let mut measuring: Option<(std::time::Instant, DeepProgressLifecycle)> = None;
        loop {
            std::thread::sleep(interval);
            if cancelled.load(Ordering::Relaxed) {
                break;
            }
            let done_now = done.load(Ordering::Relaxed);
            let ok_now = ok.load(Ordering::Relaxed);
            let fail_now = fail.load(Ordering::Relaxed);
            let processed = total_fast + done_now;
            let percentage = if deep_progress_total == 0 {
                100.0
            } else {
                (processed as f32 / deep_progress_total as f32) * 100.0
            };
            let (step, current_file, current_raw_path, step_elapsed_seconds) =
                if let Ok(mut snap) = snapshot.lock() {
                    snap.processed = processed;
                    snap.total = deep_progress_total;
                    snap.successful = successful + ok_now;
                    snap.failed = failed + fail_now;
                    (
                        Some(snap.step.clone()),
                        snap.current_file.clone(),
                        snap.current_raw_path.clone(),
                        Some(snap.step_started_at.elapsed().as_secs()),
                    )
                } else {
                    (None, None, None, None)
                };
            if let Ok(provider) = live.provider.lock() {
                lifecycle.set_provider(provider.clone());
            }
            let extracting = live.extracting.load(Ordering::Relaxed);
            let probes_planned = live.probes.planned.get().copied();
            let probes_done = live.probes.done.load(Ordering::Relaxed);
            // Before the sequences are formed the probe count is unknown: no
            // status, so the stage shows no counter.
            let deep_status = if step.as_deref() == Some(MEASURE_LIGHT_STEP) {
                probes_planned.map(|planned| {
                    let (started, rate) = measuring.get_or_insert_with(|| {
                        (
                            std::time::Instant::now(),
                            DeepProgressLifecycle::new(parallelism, planned),
                        )
                    });
                    rate.processing(started.elapsed(), probes_done)
                })
            } else if extracting {
                let elapsed = extract_started
                    .get_or_insert_with(std::time::Instant::now)
                    .elapsed();
                Some(lifecycle.processing(elapsed, done_now))
            } else {
                Some(lifecycle.bootstrap())
            };
            let (adjustment_preview, deep_scenes) = live
                .seen
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .report();
            (progress)(ProfileProgressEvent {
                total: deep_progress_total,
                processed,
                successful: successful + ok_now,
                failed: failed + fail_now,
                phase: "deep".to_string(),
                step,
                current_file,
                current_raw_path,
                percentage,
                step_elapsed_seconds,
                adjustment_preview,
                deep_processed: done_now,
                deep_total: deep_stage_total,
                deep_cached: live.cache_hits.load(Ordering::Relaxed),
                deep_selected,
                deep_planned,
                deep_status,
                deep_scenes,
            });
            if extracting
                && done_now >= deep_stage_total
                && probes_planned.is_some_and(|planned| probes_done >= planned)
            {
                break;
            }
        }
    })
}
