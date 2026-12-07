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

use image::DynamicImage;
use redlnx_common::{DevelopSettings, ImageFeatures, ShootingPreferenceSignature};
use redlnx_core::{ExifExtractionDiagnostics, ExifExtractionSource, RawProcessor};
use redlnx_ml::SceneClassifier;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use super::analysis::ratio;
use super::suggestions::{median_f32, median_u32, round1};

pub const DEFAULT_MAX_DEEP_SAMPLES: usize = 2200;
pub const PROGRESS_EMIT_MIN_ITEMS: usize = 24;
pub const PROGRESS_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(140);
pub const PROFILING_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);
pub const EXIF_DIAGNOSTIC_WARN_MS: u128 = 1200;
pub const DEFAULT_PROFILE_RAW_DIMENSION: u32 = 1024;
pub const LARGE_CATALOG_PROFILE_RAW_DIMENSION: u32 = 768;

pub struct DeepSampleResult {
    pub features: ImageFeatures,
    pub adjustments: DevelopSettings,
}

#[derive(Default, Clone, Copy)]
pub struct DeepSampleStageTimings {
    pub container_read_seek_ms: u128,
    pub jpeg_decode_ms: u128,
    pub full_raw_fallback_ms: u128,
    pub extract_features_ms: u128,
    pub extract_exif_ms: u128,
    pub wb_metadata_ms: u128,
    pub classify_ms: u128,
}

impl DeepSampleStageTimings {
    pub fn total_ms(&self) -> u128 {
        self.container_read_seek_ms
            + self.jpeg_decode_ms
            + self.full_raw_fallback_ms
            + self.extract_features_ms
            + self.extract_exif_ms
            + self.wb_metadata_ms
            + self.classify_ms
    }
}

pub struct DeepSampleOutcome {
    pub sample: Option<DeepSampleResult>,
    pub timings: DeepSampleStageTimings,
    pub exif_diagnostics: ExifExtractionDiagnostics,
    pub failure_reason: Option<String>,
}

#[derive(Clone, Copy)]
pub struct DeepPassExecutionConfig {
    pub parallelism: usize,
    pub sample_cooldown: Duration,
    pub throttled: bool,
}

#[derive(Default, Clone, Copy)]
pub struct TrainingSourceSelectionStats {
    pub remapped_derived_sources: usize,
    pub skipped_derived_sources: usize,
    pub skipped_ai_sources: usize,
    pub skipped_duplicate_sources: usize,
    pub skipped_neutral_sources: usize,
}

#[derive(Default, Clone)]
pub struct ExifCoverageStats {
    pub attempted: usize,
    pub with_any_data: usize,
    pub with_shooting_data: usize,
    pub missing_all: usize,
    pub via_kamadak: usize,
    pub via_rawler: usize,
}

impl ExifCoverageStats {
    pub fn record(&mut self, diagnostics: &ExifExtractionDiagnostics) {
        self.attempted += 1;
        if diagnostics.has_any_data() {
            self.with_any_data += 1;
        } else {
            self.missing_all += 1;
        }
        if diagnostics.has_shooting_data() {
            self.with_shooting_data += 1;
        }

        match diagnostics.source {
            ExifExtractionSource::KamadakExif => self.via_kamadak += 1,
            ExifExtractionSource::RawlerFallback => self.via_rawler += 1,
            ExifExtractionSource::Missing | ExifExtractionSource::NotAttempted => {}
        }
    }

    pub fn any_coverage_pct(&self) -> f32 {
        ratio(self.with_any_data, self.attempted) * 100.0
    }

    pub fn shooting_coverage_pct(&self) -> f32 {
        ratio(self.with_shooting_data, self.attempted) * 100.0
    }
}

pub fn push_training_warning(errors: &mut Vec<String>, message: String) {
    tracing::warn!("{}", &message);
    if errors.len() < 20 {
        errors.push(message);
    }
}

pub fn log_training_source_selection_summary(
    prefix: &str,
    stats: TrainingSourceSelectionStats,
    errors: &mut Vec<String>,
) {
    tracing::info!(
        "{} training source handling remapped_derived={} skipped_derived={} skipped_ai={} skipped_duplicate={} skipped_neutral={}",
        prefix,
        stats.remapped_derived_sources,
        stats.skipped_derived_sources,
        stats.skipped_ai_sources,
        stats.skipped_duplicate_sources,
        stats.skipped_neutral_sources,
    );

    if stats.remapped_derived_sources > 0 {
        push_training_warning(
            errors,
            format!(
                "{} training remapped {} enhanced/derived files to original RAW pixels while retaining catalog adjustments",
                prefix, stats.remapped_derived_sources
            ),
        );
    }
    if stats.skipped_derived_sources > 0 {
        push_training_warning(
            errors,
            format!(
                "{} training skipped {} enhanced/derived files because the original sidecar could not be resolved",
                prefix, stats.skipped_derived_sources
            ),
        );
    }
    if stats.skipped_ai_sources > 0 {
        push_training_warning(
            errors,
            format!(
                "{} training skipped {} Adobe AI/Adaptive Color sources to avoid dataset poisoning",
                prefix, stats.skipped_ai_sources
            ),
        );
    }
    if stats.skipped_duplicate_sources > 0 {
        push_training_warning(
            errors,
            format!(
                "{} training skipped {} duplicate sources after remapping enhanced files and virtual-copy overlaps",
                prefix, stats.skipped_duplicate_sources
            ),
        );
    }
    if stats.skipped_neutral_sources > 0 {
        push_training_warning(
            errors,
            format!(
                "{} training skipped {} neutral sources with no develop edits to avoid dataset poisoning",
                prefix, stats.skipped_neutral_sources
            ),
        );
    }
}

pub struct ProfilingHeartbeatSnapshot {
    pub run_kind: &'static str,
    pub style_name: String,
    pub phase: String,
    pub step: String,
    pub processed: usize,
    pub total: usize,
    pub successful: usize,
    pub failed: usize,
    pub current_file: Option<String>,
    pub current_raw_path: Option<String>,
    pub run_started_at: Instant,
    pub step_started_at: Instant,
}

pub struct ProfilingHeartbeatGuard {
    pub snapshot: Arc<Mutex<ProfilingHeartbeatSnapshot>>,
    stop_tx: Option<mpsc::Sender<()>>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl ProfilingHeartbeatGuard {
    #[allow(clippy::too_many_arguments)] // cohesive params; struct-ifying is a separate refactor
    pub fn update(
        &self,
        phase: &str,
        step: &str,
        processed: usize,
        total: usize,
        successful: usize,
        failed: usize,
        current_file: Option<String>,
        current_raw_path: Option<String>,
    ) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            let step_changed = snapshot.phase != phase
                || snapshot.step != step
                || snapshot.current_file != current_file
                || snapshot.current_raw_path != current_raw_path;
            snapshot.phase = phase.to_string();
            snapshot.step = step.to_string();
            snapshot.processed = processed;
            snapshot.total = total;
            snapshot.successful = successful;
            snapshot.failed = failed;
            snapshot.current_file = current_file;
            snapshot.current_raw_path = current_raw_path;
            if step_changed {
                snapshot.step_started_at = Instant::now();
            }
        }
    }

    pub fn update_step(
        &self,
        phase: &str,
        step: &str,
        current_file: String,
        current_raw_path: String,
    ) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            let file = Some(current_file);
            let raw = Some(current_raw_path);
            let step_changed = snapshot.phase != phase
                || snapshot.step != step
                || snapshot.current_file != file
                || snapshot.current_raw_path != raw;
            snapshot.phase = phase.to_string();
            snapshot.step = step.to_string();
            snapshot.current_file = file;
            snapshot.current_raw_path = raw;
            if step_changed {
                snapshot.step_started_at = Instant::now();
            }
        }
    }
}

impl Drop for ProfilingHeartbeatGuard {
    fn drop(&mut self) {
        if let Some(stop_tx) = self.stop_tx.take() {
            let _ = stop_tx.send(());
        }
        if let Some(join_handle) = self.join_handle.take() {
            let _ = join_handle.join();
        }
    }
}

pub fn start_profiling_heartbeat(
    run_kind: &'static str,
    style_name: &str,
    total: usize,
) -> ProfilingHeartbeatGuard {
    let snapshot = Arc::new(Mutex::new(ProfilingHeartbeatSnapshot {
        run_kind,
        style_name: style_name.to_string(),
        phase: "starting".to_string(),
        step: "init".to_string(),
        processed: 0,
        total,
        successful: 0,
        failed: 0,
        current_file: None,
        current_raw_path: None,
        run_started_at: Instant::now(),
        step_started_at: Instant::now(),
    }));
    let (stop_tx, stop_rx) = mpsc::channel();
    let thread_snapshot = Arc::clone(&snapshot);
    let join_handle = thread::spawn(move || {
        loop {
            match stop_rx.recv_timeout(PROFILING_HEARTBEAT_INTERVAL) {
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(snapshot) = thread_snapshot.lock() {
                        tracing::info!(
                            "profiling heartbeat kind={} style='{}' phase={} step={} processed={}/{} ok={} failed={} current_file='{}' raw='{}' run_elapsed_s={} step_elapsed_s={}",
                            snapshot.run_kind,
                            snapshot.style_name,
                            snapshot.phase,
                            snapshot.step,
                            snapshot.processed,
                            snapshot.total,
                            snapshot.successful,
                            snapshot.failed,
                            snapshot.current_file.as_deref().unwrap_or(""),
                            snapshot.current_raw_path.as_deref().unwrap_or(""),
                            snapshot.run_started_at.elapsed().as_secs(),
                            snapshot.step_started_at.elapsed().as_secs(),
                        );
                    }
                }
            }
        }
    });

    ProfilingHeartbeatGuard {
        snapshot,
        stop_tx: Some(stop_tx),
        join_handle: Some(join_handle),
    }
}

pub fn log_deep_sample_diagnostics(
    prefix: &str,
    raw_path: &Path,
    outcome: &str,
    timings: DeepSampleStageTimings,
    reason: Option<&str>,
) {
    let message = format!(
        "{} deep sample {} raw='{}' total_ms={} container_read_seek_ms={} jpeg_decode_ms={} full_raw_fallback_ms={} feature_math_ms={} wb_metadata_ms={} exif_ms={} scene_ms={} reason='{}'",
        prefix,
        outcome,
        raw_path.display(),
        timings.total_ms(),
        timings.container_read_seek_ms,
        timings.jpeg_decode_ms,
        timings.full_raw_fallback_ms,
        timings.extract_features_ms,
        timings.wb_metadata_ms,
        timings.extract_exif_ms,
        timings.classify_ms,
        reason.unwrap_or("")
    );

    if outcome == "ok" && timings.total_ms() < 1500 {
        tracing::info!("{}", message);
    } else if outcome == "ok" {
        tracing::warn!("{}", message);
    } else {
        tracing::error!("{}", message);
    }
}

pub fn should_log_exif_diagnostics(
    diagnostics: &ExifExtractionDiagnostics,
    elapsed_ms: u128,
) -> bool {
    if diagnostics.source == ExifExtractionSource::NotAttempted {
        return false;
    }

    diagnostics.source != ExifExtractionSource::KamadakExif
        || !diagnostics.has_any_data()
        || elapsed_ms >= EXIF_DIAGNOSTIC_WARN_MS
}

pub fn log_exif_diagnostics(
    prefix: &str,
    raw_path: &Path,
    elapsed_ms: u128,
    diagnostics: &ExifExtractionDiagnostics,
) {
    let message = format!(
        "{} exif sample source={} raw='{}' exif_ms={} fields={} any_data={} shooting_data={} primary_error='{}' fallback_error='{}'",
        prefix,
        diagnostics.source.as_str(),
        raw_path.display(),
        elapsed_ms,
        diagnostics.present_field_count(),
        diagnostics.has_any_data(),
        diagnostics.has_shooting_data(),
        diagnostics.primary_error.as_deref().unwrap_or(""),
        diagnostics.fallback_error.as_deref().unwrap_or(""),
    );

    if !diagnostics.has_any_data() {
        tracing::error!("{}", message);
    } else if diagnostics.source != ExifExtractionSource::KamadakExif
        || elapsed_ms >= EXIF_DIAGNOSTIC_WARN_MS
    {
        tracing::warn!("{}", message);
    } else {
        tracing::info!("{}", message);
    }
}

pub struct ProfilingRunGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for ProfilingRunGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Relaxed);
    }
}

pub fn begin_profiling_run(flag: &AtomicBool) -> Result<ProfilingRunGuard<'_>, String> {
    flag.compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .map_err(|_| "Profiling is already running".to_string())?;

    Ok(ProfilingRunGuard { flag })
}

pub struct PreparedDeepSample {
    image: DynamicImage,
    features: ImageFeatures,
    adjustments: DevelopSettings,
    exif_diagnostics: ExifExtractionDiagnostics,
    timings: DeepSampleStageTimings,
    raw_path: PathBuf,
}

pub enum DeepSamplePreparation {
    Ready(PreparedDeepSample),
    Failed(DeepSampleOutcome),
}

pub fn prepare_deep_sample(
    raw_processor: &RawProcessor,
    heartbeat: &ProfilingHeartbeatGuard,
    raw_path: &Path,
    adjustments: DevelopSettings,
) -> DeepSamplePreparation {
    // The bounded I/O gate covers container reads and fallback reopen paths.
    // JPEG decode and feature math scale with the Governor producer quota.
    let mut timings = DeepSampleStageTimings::default();
    let current_file = format!("deep:{}", raw_path.display());
    let current_raw_path = raw_path.to_string_lossy().to_string();

    heartbeat.update_step(
        "deep",
        "load_raw",
        current_file.clone(),
        current_raw_path.clone(),
    );
    let source = match crate::photo_features::read_feature_source(raw_processor, raw_path) {
        Ok(source) => source,
        Err(error) => {
            return DeepSamplePreparation::Failed(DeepSampleOutcome {
                sample: None,
                timings,
                exif_diagnostics: ExifExtractionDiagnostics {
                    metadata: Default::default(),
                    source: ExifExtractionSource::NotAttempted,
                    primary_error: None,
                    fallback_error: None,
                    recovered_from_embedded: Vec::new(),
                },
                failure_reason: Some(error.to_string()),
            });
        }
    };
    timings.container_read_seek_ms = source.diagnostics.container_read_seek_ms;
    timings.jpeg_decode_ms = source.diagnostics.jpeg_decode_ms;
    timings.full_raw_fallback_ms = source.diagnostics.full_raw_fallback_ms;
    timings.extract_exif_ms = source.diagnostics.exif_ms;
    timings.wb_metadata_ms = source.diagnostics.wb_metadata_ms;

    heartbeat.update_step(
        "deep",
        "extract_features",
        current_file.clone(),
        current_raw_path.clone(),
    );
    let features_start = Instant::now();
    let features = crate::photo_features::source_features(raw_processor, &source, raw_path);
    timings.extract_features_ms = features_start.elapsed().as_millis();

    DeepSamplePreparation::Ready(PreparedDeepSample {
        image: source.image,
        features,
        adjustments,
        exif_diagnostics: source.exif_diagnostics,
        timings,
        raw_path: raw_path.to_path_buf(),
    })
}

pub fn classify_prepared_deep_samples(
    mut prepared: Vec<PreparedDeepSample>,
    scene_classifier: &Option<Arc<SceneClassifier>>,
    heartbeat: &ProfilingHeartbeatGuard,
) -> Vec<PreparedDeepSample> {
    if let Some(classifier) = scene_classifier {
        heartbeat.update_step(
            "deep",
            "scene_classify_batch",
            format!(
                "deep:{} (+{})",
                prepared[0].raw_path.display(),
                prepared.len() - 1
            ),
            prepared[0].raw_path.to_string_lossy().to_string(),
        );
        let classify_start = Instant::now();
        let images: Vec<&DynamicImage> = prepared.iter().map(|item| &item.image).collect();
        let attributes = prepared
            .iter()
            .map(|item| item.features.scene_attributes.clone())
            .collect();
        match classifier.classify_batch_with_axes_and_attributes(&images, attributes) {
            Ok(classifications) => {
                for (item, (classification, axes)) in prepared.iter_mut().zip(classifications) {
                    crate::photo_features::record_scene(&mut item.features, classification, axes);
                }
            }
            Err(error) => tracing::error!(
                batch = prepared.len(),
                error = %error,
                "batched scene inference failed; scene features remain unset"
            ),
        }
        let per_item_ms = classify_start.elapsed().as_millis() / prepared.len() as u128;
        for item in &mut prepared {
            item.timings.classify_ms = per_item_ms;
        }
    }
    prepared
}

pub fn finish_prepared_deep_sample(item: PreparedDeepSample) -> DeepSampleOutcome {
    DeepSampleOutcome {
        sample: Some(DeepSampleResult {
            features: item.features,
            adjustments: item.adjustments,
        }),
        timings: item.timings,
        exif_diagnostics: item.exif_diagnostics,
        failure_reason: None,
    }
}

#[derive(Clone)]
pub struct ParsedXmpRecord {
    pub raw_path: Option<PathBuf>,
    pub adjustments: DevelopSettings,
    /// Concrete carrier for mixed-source honesty.
    pub source: String,
    /// Real native save time; absent for XMP because file mtimes are not edit
    /// provenance.
    pub touch_time_unix_seconds: Option<i64>,
    /// Catalog fingerprint when already known.
    pub content_fingerprint: Option<String>,
}

pub struct ProgressEmitLimiter {
    pub last_emitted_processed: usize,
    pub last_emitted_phase: &'static str,
    pub last_emit_at: Instant,
}

impl Default for ProgressEmitLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressEmitLimiter {
    pub fn new() -> Self {
        Self {
            last_emitted_processed: 0,
            last_emitted_phase: "",
            last_emit_at: Instant::now(),
        }
    }

    pub fn should_emit(&self, processed: usize, total: usize, phase: &'static str) -> bool {
        if processed == 0 || processed >= total {
            return true;
        }

        if phase != self.last_emitted_phase {
            return true;
        }

        if processed.saturating_sub(self.last_emitted_processed) >= PROGRESS_EMIT_MIN_ITEMS {
            return true;
        }

        self.last_emit_at.elapsed() >= PROGRESS_EMIT_MIN_INTERVAL
    }

    pub fn mark_emitted(&mut self, processed: usize, phase: &'static str) {
        self.last_emitted_processed = processed;
        self.last_emitted_phase = phase;
        self.last_emit_at = Instant::now();
    }
}

pub fn adaptive_profile_raw_dimension(total_fast_records: usize) -> u32 {
    if total_fast_records >= 6000 {
        LARGE_CATALOG_PROFILE_RAW_DIMENSION
    } else {
        DEFAULT_PROFILE_RAW_DIMENSION
    }
}

pub fn summarize_shooting_preferences<'a, I>(rows: I) -> (usize, ShootingPreferenceSignature)
where
    I: IntoIterator<Item = &'a DevelopSettings>,
{
    let adjustments: Vec<&DevelopSettings> = rows.into_iter().collect();
    let sample_count = adjustments.len();
    if sample_count == 0 {
        return (0, ShootingPreferenceSignature::default());
    }

    let mut metadata_count = 0usize;
    let mut iso_values: Vec<u32> = Vec::new();
    let mut focal_values: Vec<f32> = Vec::new();
    let mut aperture_values: Vec<f32> = Vec::new();
    let mut shutter_values: Vec<f32> = Vec::new();

    for row in adjustments {
        if row.iso.is_some()
            || row.focal_length.is_some()
            || row.aperture.is_some()
            || row.exposure_time.is_some()
        {
            metadata_count += 1;
        }
        if let Some(iso) = row.iso {
            iso_values.push(iso);
        }
        if let Some(focal) = row.focal_length.filter(|value| *value > 0.0) {
            focal_values.push(focal);
        }
        if let Some(aperture) = row.aperture.filter(|value| *value > 0.0) {
            aperture_values.push(aperture);
        }
        if let Some(shutter) = row.exposure_time.filter(|value| *value > 0.0) {
            shutter_values.push(shutter);
        }
    }

    let coverage_pct = ratio(metadata_count, sample_count) * 100.0;

    let focal_count = focal_values.len();
    let iso_count = iso_values.len();
    let aperture_count = aperture_values.len();
    let shutter_count = shutter_values.len();

    let wide_focal_pct = if focal_count == 0 {
        0.0
    } else {
        (focal_values.iter().filter(|value| **value < 35.0).count() as f32 / focal_count as f32)
            * 100.0
    };
    let normal_focal_pct = if focal_count == 0 {
        0.0
    } else {
        (focal_values
            .iter()
            .filter(|value| **value >= 35.0 && **value < 85.0)
            .count() as f32
            / focal_count as f32)
            * 100.0
    };
    let tele_focal_pct = if focal_count == 0 {
        0.0
    } else {
        (focal_values.iter().filter(|value| **value >= 85.0).count() as f32 / focal_count as f32)
            * 100.0
    };

    let low_iso_pct = if iso_count == 0 {
        0.0
    } else {
        (iso_values.iter().filter(|value| **value <= 400).count() as f32 / iso_count as f32) * 100.0
    };
    let high_iso_pct = if iso_count == 0 {
        0.0
    } else {
        (iso_values.iter().filter(|value| **value >= 1600).count() as f32 / iso_count as f32)
            * 100.0
    };

    let wide_aperture_pct = if aperture_count == 0 {
        0.0
    } else {
        (aperture_values
            .iter()
            .filter(|value| **value <= 2.0)
            .count() as f32
            / aperture_count as f32)
            * 100.0
    };
    let fast_shutter_pct = if shutter_count == 0 {
        0.0
    } else {
        (shutter_values
            .iter()
            .filter(|value| **value <= 1.0 / 250.0)
            .count() as f32
            / shutter_count as f32)
            * 100.0
    };
    let slow_shutter_pct = if shutter_count == 0 {
        0.0
    } else {
        (shutter_values
            .iter()
            .filter(|value| **value >= 1.0 / 60.0)
            .count() as f32
            / shutter_count as f32)
            * 100.0
    };

    (
        metadata_count,
        ShootingPreferenceSignature {
            sample_count,
            metadata_coverage_pct: round1(coverage_pct),
            median_iso: median_u32(&mut iso_values),
            median_focal_length: median_f32(&mut focal_values),
            median_aperture: median_f32(&mut aperture_values),
            median_exposure_time: median_f32(&mut shutter_values),
            wide_focal_pct: round1(wide_focal_pct),
            normal_focal_pct: round1(normal_focal_pct),
            tele_focal_pct: round1(tele_focal_pct),
            low_iso_pct: round1(low_iso_pct),
            high_iso_pct: round1(high_iso_pct),
            wide_aperture_pct: round1(wide_aperture_pct),
            fast_shutter_pct: round1(fast_shutter_pct),
            slow_shutter_pct: round1(slow_shutter_pct),
        },
    )
}
