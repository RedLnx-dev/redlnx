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

//! UI-agnostic style training behind the pack transaction ([`pack`]): corpus
//! materialization, deep pass (scene classifier), fit (WLS, signature
//! modes). Hooks are a progress callback, cancel/pause flags and
//! `RuntimeSettings` by value; no Tauri types. Persisting the family is the
//! caller's job.

use crate::logging::{log_info, log_warn};
use crate::runtime_setup::resolve_scene_classifier_model_path;
use crate::types::{DeepProgressStatus, PreviewCandidate, RuntimeSettings};
use redlnx_common::ImageFeatures;
use redlnx_core::{ExifExtractionDiagnostics, ExifExtractionSource};
use redlnx_engine::profiling::deep_pass::*;
use redlnx_ml::SceneClassifier;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod equivalence_harness;
pub mod evidence_store;
pub mod feature_cache;
pub mod pack;
pub mod preflight;
pub mod sample_dump;
pub(crate) mod service;
pub mod snapshot;
pub mod xmp_training;
pub(crate) mod xmp_view;

pub use xmp_training::{CatalogDevelopInput, SidecarExclusion, sidecar_exclusion};

use feature_cache::ProfilingFeatureCache;

/// Current wall-clock as unix seconds, for the provenance recency weight.
/// Clamps a pre-epoch clock to 0 rather than panicking.
pub fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// One progress tick of a training run, UI-agnostic. The Tauri adapter maps
/// it onto the `profiling-progress` event; the headless bin prints it.
#[derive(Clone, Debug, Default)]
pub struct ProfileProgressEvent {
    pub total: usize,
    pub processed: usize,
    pub successful: usize,
    pub failed: usize,
    pub phase: String,
    pub step: Option<String>,
    pub current_file: Option<String>,
    pub current_raw_path: Option<String>,
    pub percentage: f32,
    pub step_elapsed_seconds: Option<u64>,
    pub adjustment_preview: Option<redlnx_common::StyleAdjustmentPreview>,
    pub deep_processed: usize,
    pub deep_total: usize,
    pub deep_cached: usize,
    pub deep_selected: usize,
    pub deep_planned: usize,
    pub deep_status: Option<DeepProgressStatus>,
    /// Scene labels of the records the deep pass has completed, with their
    /// photo counts, most frequent first; empty outside the deep phase.
    pub deep_scenes: Vec<(String, usize)>,
}

pub struct RollingDeepRate {
    samples: VecDeque<(Duration, usize)>,
    window: Duration,
}

impl RollingDeepRate {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::from([(Duration::ZERO, 0)]),
            window: Duration::from_secs(5),
        }
    }

    pub fn update(
        &mut self,
        elapsed: Duration,
        processed: usize,
        total: usize,
    ) -> (Option<f64>, Option<u64>) {
        self.samples.push_back((elapsed, processed));
        let cutoff = elapsed.saturating_sub(self.window);
        while self.samples.len() > 2 && self.samples.get(1).is_some_and(|sample| sample.0 < cutoff)
        {
            self.samples.pop_front();
        }
        let Some((first_time, first_processed)) = self.samples.front().copied() else {
            return (None, None);
        };
        let seconds = elapsed.saturating_sub(first_time).as_secs_f64();
        let completed = processed.saturating_sub(first_processed);
        if seconds <= f64::EPSILON || completed == 0 {
            return (None, None);
        }
        let throughput = completed as f64 / seconds;
        let eta = ((total.saturating_sub(processed) as f64) / throughput).ceil() as u64;
        (Some(throughput), Some(eta))
    }
}

impl Default for RollingDeepRate {
    fn default() -> Self {
        Self::new()
    }
}

pub struct DeepProgressLifecycle {
    provider: Option<String>,
    workers: usize,
    total: usize,
    rate: RollingDeepRate,
}

impl DeepProgressLifecycle {
    pub fn new(workers: usize, total: usize) -> Self {
        Self {
            provider: None,
            workers,
            total,
            rate: RollingDeepRate::new(),
        }
    }

    pub fn set_provider(&mut self, provider: Option<String>) {
        self.provider = provider;
    }

    pub fn bootstrap(&self) -> DeepProgressStatus {
        self.status("bootstrap", 0, None, None)
    }

    pub fn processing(&mut self, elapsed: Duration, processed: usize) -> DeepProgressStatus {
        let (throughput, eta) = self.rate.update(elapsed, processed, self.total);
        self.status("processing", processed, throughput, eta)
    }

    pub fn finalizing(&self) -> DeepProgressStatus {
        self.status("finalizing", self.total, None, Some(0))
    }

    fn status(
        &self,
        stage: &str,
        processed: usize,
        throughput_per_second: Option<f64>,
        eta_seconds: Option<u64>,
    ) -> DeepProgressStatus {
        DeepProgressStatus {
            stage: stage.to_string(),
            provider: self.provider.clone(),
            workers: self.workers,
            processed,
            total: self.total,
            throughput_per_second,
            eta_seconds,
        }
    }
}

pub fn deep_provider_label(scene_classifier: &Option<Arc<SceneClassifier>>) -> Option<String> {
    scene_classifier
        .as_ref()
        .map(|classifier| classifier.execution_provider().to_string())
}

/// Host hooks for a training run. `progress` is an `Arc` because the deep
/// pass hands it to a reporter thread; the flags are plain borrows the
/// caller keeps owning (Tauri: `AppState` atomics; bin: locals).
pub struct LrcatTrainHooks<'a> {
    pub cancelled: &'a AtomicBool,
    pub paused: &'a AtomicBool,
    pub progress: Arc<dyn Fn(ProfileProgressEvent) + Send + Sync>,
}

pub fn load_scene_classifier(deep_parallelism: usize) -> Option<Arc<SceneClassifier>> {
    load_scene_classifier_model(deep_parallelism).map(|loaded| loaded.model)
}

/// The same load, keeping whether the process already held this model: a cold
/// ORT load and a cache hit differ by seconds, and the log must tell them
/// apart.
pub fn load_scene_classifier_model(
    deep_parallelism: usize,
) -> Option<redlnx_ml::CachedModel<SceneClassifier>> {
    let model_path = resolve_scene_classifier_model_path()?;
    // One session per deep-pass worker so the rayon workers do not queue on a
    // single `Mutex<Session>`; the count is the deep-pass budget, uncapped
    // here. The loader still reduces the GPU session count.
    let session_count = deep_parallelism.max(1);
    // Require the multi-axis model: a flat 20-class model would condition the
    // style on the wrong scene. Rejected, the pass runs scene-agnostic.
    match redlnx_ml::with_cpu_thread_limit(deep_parallelism, || {
        SceneClassifier::load_preferred_cached_multiaxis_with_sessions(&model_path, session_count)
    }) {
        Ok(loaded) => {
            let sessions = loaded.model.session_count();
            let provider = loaded.model.execution_provider();
            // Each CPU session is a full model copy (~81 MB); log the cost.
            let replica_cost = if provider.eq_ignore_ascii_case("CPU") {
                format!(" (~{sessions}x81MB of CPU model replicas)")
            } else {
                String::new()
            };
            log_info(format!(
                "scene classifier loaded provider={provider} sessions={sessions}{replica_cost} model='{}'",
                model_path.display()
            ));
            Some(loaded)
        }
        Err(error) => {
            log_warn(format!(
                "alter-ego deep-pass scene classifier REJECTED — style will NOT be \
                 scene-conditioned this run. model='{}' error='{}'",
                model_path.display(),
                error
            ));
            None
        }
    }
}

/// The feature cache of a training run: keyed on the scene model only when it
/// loaded.
pub fn load_profiling_feature_cache(
    scene_classifier: &Option<Arc<SceneClassifier>>,
) -> Option<ProfilingFeatureCache> {
    let scene_model_path = resolve_scene_classifier_model_path();
    ProfilingFeatureCache::new(scene_classifier.as_ref().and(scene_model_path.as_deref()))
}

/// The feature cache of style application, keyed on the bundled scene model.
pub fn load_processing_feature_cache() -> Option<Arc<dyn redlnx_engine::pipeline::ImageFeatureCache>>
{
    ProfilingFeatureCache::new(resolve_scene_classifier_model_path().as_deref())
        .map(|cache| Arc::new(cache) as Arc<dyn redlnx_engine::pipeline::ImageFeatureCache>)
}

pub fn build_preview_candidates(paths: &[String]) -> Vec<PreviewCandidate> {
    let mut seen = HashSet::new();
    paths
        .iter()
        .filter(|path| seen.insert((*path).clone()))
        .take(5)
        .enumerate()
        .map(|(index, raw_path)| PreviewCandidate {
            raw_path: raw_path.clone(),
            score: (95.0 - (index as f32 * 5.0)).max(75.0),
            reason: if index == 0 {
                "First successful deep-pass sample".to_string()
            } else {
                "Successful deep-pass sample".to_string()
            },
        })
        .collect()
}

pub fn wait_if_profiling_paused(paused: &AtomicBool, cancelled: &AtomicBool) -> Result<(), String> {
    while paused.load(Ordering::Relaxed) {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Profiling cancelled by user".to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }

    Ok(())
}

/// Resource contract of the deep pass. The worker budget is the Governor
/// Training quota, which the caller writes into `settings.workers` before the
/// ladder runs; it is never re-derived from the core count. Producer/consumer
/// and ONNX session counts derive from it; only the batch=1 resident scene
/// inference is fixed. `hdd_safe` is enforced by the bounded container I/O
/// gate alone.
pub fn deep_exec_config_for_training(settings: &RuntimeSettings) -> DeepPassExecutionConfig {
    // 0 only if a caller forgot the quota; `max(1)` covers it without reading
    // the core count.
    DeepPassExecutionConfig {
        parallelism: settings.workers.max(1),
        sample_cooldown: std::time::Duration::ZERO,
        throttled: false,
    }
}

/// RAW-prep producer count: scales with the deep-pass budget; the bounded I/O
/// gate keeps container reads HDD-safe (`prepare_deep_sample`).
fn deep_producer_cap(budget: usize) -> usize {
    budget.max(1)
}

/// Multi-format EXIF date parser used by phase-clustering metadata
/// gathering. Accepts EXIF native, RFC 3339, and the common naive variants
/// found in lrcat. Returns unix seconds or `None` for unparseable inputs.
pub fn parse_capture_time_seconds(date_taken: Option<&str>) -> Option<i64> {
    let s = date_taken?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y:%m:%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(naive.and_utc().timestamp());
        }
    }
    None
}

pub fn apply_pack_metadata(
    profile: &mut redlnx_common::StyleProfile,
    pack_id: Option<String>,
    pack_name: Option<String>,
    is_pack_default: Option<bool>,
) {
    profile.pack_id = pack_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    profile.pack_name = pack_name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    profile.is_pack_default = is_pack_default.unwrap_or(false);
}

/// Stable u64 seed for the deep-pass sample selection, derived from the
/// candidate source paths. The sorted path set is hashed, so the seed depends
/// on which photos are in the run, not on enumeration order.
pub fn stable_deep_sample_seed(source_keys: &[String]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut keys: Vec<&str> = source_keys.iter().map(String::as_str).collect();
    keys.sort_unstable();
    let mut hasher = DefaultHasher::new();
    for key in keys {
        key.hash(&mut hasher);
    }
    hasher.finish()
}

/// Deterministic deep-sample selection: seed a `StdRng` from `seed`, shuffle
/// the candidates, take at most `cap`. Same inputs give the same subset in the
/// same order, so training is reproducible. Pair `seed` with
/// [`stable_deep_sample_seed`].
pub fn select_deep_samples<T>(candidates: Vec<T>, cap: usize, seed: u64) -> Vec<T> {
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rand::seq::SliceRandom;
    let mut rng = StdRng::seed_from_u64(seed);
    let mut candidates = candidates;
    candidates.shuffle(&mut rng);
    candidates.truncate(cap);
    candidates
}

/// Reconstruct EXIF diagnostics for a cache hit from the cached metadata. The
/// coverage counts (`any` / `shooting` / `missing`) derive from the metadata
/// and stay exact; the extraction-source split (`kamadak` vs `rawler`) is
/// unknown on a hit, so it is reported as `NotAttempted`.
pub fn exif_diagnostics_from_cached_features(
    features: &ImageFeatures,
) -> ExifExtractionDiagnostics {
    ExifExtractionDiagnostics {
        metadata: features.exif.clone(),
        source: ExifExtractionSource::NotAttempted,
        ..Default::default()
    }
}
