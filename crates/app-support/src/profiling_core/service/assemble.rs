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

//! Shared fit + assembly stage of the profiling service: corpus statistics,
//! adaptive-model training, and the assembly of the
//! `StyleProfile` + honest `StyleProfilingResult`.
//!
//! Shared by the XMP and lrcat training paths. Source-specific content is data:
//! [`SourceTexts`] carries the labels/specialty lines, [`FitAssembleInputs`]
//! the per-run aggregates.

use crate::logging::log_info;
use crate::types::{MaskPatternInfo, StyleProfilingResult};
use redlnx_common::{AdaptiveRegressionModel, DevelopSettings, PhotoGenre, ProvenanceSummary};
use redlnx_engine::adaptive_model::TrainingSample;
use redlnx_engine::adaptive_model::train_adaptive_model;
use redlnx_engine::profiling::analysis::*;
use redlnx_engine::profiling::deep_pass::{
    DEFAULT_PROFILE_RAW_DIMENSION, ExifCoverageStats, TrainingSourceSelectionStats,
    summarize_shooting_preferences,
};
use redlnx_engine::profiling::suggestions::{build_adjustment_preview, format_shutter_speed};
use redlnx_engine::profiling::{ProfilingAccumulator, calculate_profile_confidence};

use super::super::{apply_pack_metadata, build_preview_candidates};

/// Per-record view of the parsed corpus — the slice of a source record the
/// shared statistics consume.
pub(crate) struct RecordView<'a> {
    pub(crate) has_raw_path: bool,
    pub(crate) adjustments: &'a DevelopSettings,
}

/// Corpus-specific strings of the assembly, carried here as data.
pub(crate) struct SourceTexts {
    /// Log prefix.
    pub(crate) label: &'static str,
    pub(crate) base_model_deep: &'static str,
    pub(crate) base_model_fast: &'static str,
    /// Default profile description when the caller supplied none.
    pub(crate) description_default: String,
    /// First specialty lines (source headline).
    pub(crate) leading_specialties: Vec<String>,
    /// Extra specialty lines appended after the shared conditional ones.
    pub(crate) trailing_specialties: Vec<String>,
}

/// Deep-pass counters the ladder measured, passed through to the result.
#[derive(Default)]
pub(crate) struct DeepRunCounters {
    pub(crate) successful: usize,
    pub(crate) failed: usize,
    pub(crate) attempted: usize,
    pub(crate) cache_hits: usize,
    pub(crate) cache_misses: usize,
}

pub(crate) struct FitAssembleInputs<'a> {
    pub(crate) texts: SourceTexts,
    pub(crate) style_name: String,
    pub(crate) detected_genre: PhotoGenre,
    pub(crate) description: Option<String>,
    pub(crate) creator: Option<String>,
    pub(crate) pack_id: Option<String>,
    pub(crate) pack_name: Option<String>,
    pub(crate) is_pack_default: Option<bool>,
    pub(crate) run_deep_pass: bool,
    /// Sources united by this one run.
    pub(crate) union_source_count: usize,
    /// The calibrated model of a fit this run already made over the same
    /// samples, taken as it is instead of fitting and calibrating again.
    pub(crate) reused_model: Option<AdaptiveRegressionModel>,
    pub(crate) profile_raw_dimension: u32,
    pub(crate) total_fast: usize,
    pub(crate) successful: usize,
    pub(crate) failed: usize,
    pub(crate) records: Vec<RecordView<'a>>,
    pub(crate) accumulator: ProfilingAccumulator,
    pub(crate) regression_samples: Vec<TrainingSample>,
    pub(crate) profile_signatures: Vec<redlnx_common::FeatureSignature>,
    pub(crate) preview_candidate_paths: Vec<String>,
    pub(crate) provenance_summary: ProvenanceSummary,
    pub(crate) source_selection_stats: TrainingSourceSelectionStats,
    pub(crate) deep: DeepRunCounters,
    pub(crate) deep_exif_stats: ExifCoverageStats,
    pub(crate) errors: Vec<String>,
    /// Command/ladder start, for durations in profile and result.
    pub(crate) start: std::time::Instant,
}

/// Statistics → fit → profile/result assembly, for every
/// training source.
pub(crate) fn fit_and_assemble(
    inputs: FitAssembleInputs<'_>,
) -> (redlnx_common::StyleProfile, StyleProfilingResult) {
    let FitAssembleInputs {
        texts,
        style_name,
        detected_genre,
        description,
        creator,
        pack_id,
        pack_name,
        is_pack_default,
        run_deep_pass,
        union_source_count,
        reused_model,
        profile_raw_dimension,
        total_fast,
        successful,
        failed,
        records,
        accumulator,
        regression_samples,
        profile_signatures,
        preview_candidate_paths,
        provenance_summary,
        source_selection_stats,
        deep,
        deep_exif_stats,
        errors,
        start,
    } = inputs;
    let label = texts.label;

    log_info(format!(
        "{label} profiling complete style='{}' parsed_ok={} total_fast={} deep_ok={} deep_failed={} duration_s={:.1}",
        style_name,
        successful,
        total_fast,
        deep.successful,
        deep.failed,
        start.elapsed().as_secs_f64()
    ));

    let records_with_raw_path = records.iter().filter(|r| r.has_raw_path).count();
    let records_with_camera_make = records
        .iter()
        .filter(|r| has_non_empty_text(r.adjustments.camera_make.as_deref()))
        .count();
    let records_with_camera_model = records
        .iter()
        .filter(|r| has_non_empty_text(r.adjustments.camera_model.as_deref()))
        .count();
    let records_with_non_default_camera_profile = records
        .iter()
        .filter(|r| {
            !matches!(
                r.adjustments.camera_profile,
                redlnx_common::CameraProfile::AdobeStandard
            )
        })
        .count();
    let records_with_film_simulation = records
        .iter()
        .filter(|r| r.adjustments.film_simulation.is_some())
        .count();
    let (records_with_shooting_metadata, shooting_signature) =
        summarize_shooting_preferences(records.iter().map(|r| r.adjustments));
    let mask_metrics = summarize_mask_metrics(records.iter().map(|r| r.adjustments));
    let training_health_score = calculate_training_health_score(
        successful,
        total_fast,
        records_with_raw_path,
        records_with_camera_make,
        records_with_camera_model,
        records_with_non_default_camera_profile,
        records_with_film_simulation,
        deep.attempted,
        deep.successful,
        run_deep_pass,
    );

    let confidence = calculate_profile_confidence(successful, total_fast);
    let dominant_camera_profile = accumulator.dominant_camera_profile();
    let dominant_film_simulation = accumulator.dominant_film_simulation();
    let sample_adjustments = accumulator.to_adjustments();
    let mask_patterns = accumulator.extract_mask_patterns(20.0);

    // No `.onnx` is produced: the trained model lives inside the profile
    // (`adaptive_model`), so the path stays empty.
    let mut profile = redlnx_common::StyleProfile::new(
        style_name.clone(),
        detected_genre,
        std::path::PathBuf::new(),
    );
    profile.fit_version = redlnx_common::STYLE_FIT_VERSION;
    profile.sample_adjustments = sample_adjustments.clone();
    profile.confidence = confidence;
    profile.creator = creator.or_else(|| std::env::var("USER").ok());
    apply_pack_metadata(&mut profile, pack_id, pack_name, is_pack_default);
    profile.description = description.or(Some(texts.description_default));
    profile.training_info.photo_count = successful;
    profile.training_info.training_duration_minutes =
        Some((start.elapsed().as_secs_f64() / 60.0).ceil() as u32);
    profile.training_info.base_model = Some(
        if run_deep_pass {
            texts.base_model_deep
        } else {
            texts.base_model_fast
        }
        .to_string(),
    );
    profile.training_info.final_loss = None;
    let mut specialties = texts.leading_specialties;
    specialties.extend([
        format!("{} successful parses", successful),
        format!(
            "coverage raw/make/model: {}/{}/{} of {}",
            records_with_raw_path, records_with_camera_make, records_with_camera_model, successful
        ),
        format!(
            "profile/film signals: {}/{}",
            records_with_non_default_camera_profile, records_with_film_simulation
        ),
        format!(
            "mask usage {:.1}% | semantic {:.1}% | reliance {:.1}/100",
            mask_metrics.mask_usage_rate,
            mask_metrics.semantic_mask_usage_rate,
            mask_metrics.mask_reliance_score
        ),
        format!(
            "editing behavior {}",
            mask_behavior_label(mask_metrics.behavior)
        ),
        format!(
            "shooting signature coverage {:.1}% | median {}mm | f/{:.1} | {} | ISO {}",
            shooting_signature.metadata_coverage_pct,
            shooting_signature.median_focal_length.unwrap_or(0.0),
            shooting_signature.median_aperture.unwrap_or(0.0),
            format_shutter_speed(shooting_signature.median_exposure_time),
            shooting_signature
                .median_iso
                .map(|value| value.to_string())
                .unwrap_or_else(|| "n/a".to_string())
        ),
        format!(
            "deep EXIF any/shooting {:.1}%/{:.1}% | primary {} | fallback {} | missing {}",
            deep_exif_stats.any_coverage_pct(),
            deep_exif_stats.shooting_coverage_pct(),
            deep_exif_stats.via_kamadak,
            deep_exif_stats.via_rawler,
            deep_exif_stats.missing_all,
        ),
        format!(
            "source remap/skips derived {} / ai {} / duplicate {} / unresolved {} / neutral {}",
            source_selection_stats.remapped_derived_sources,
            source_selection_stats.skipped_ai_sources,
            source_selection_stats.skipped_duplicate_sources,
            source_selection_stats.skipped_derived_sources,
            source_selection_stats.skipped_neutral_sources,
        ),
        format!("training health {:.1}/100", training_health_score),
        if run_deep_pass {
            format!(
                "pipeline: fast_profile + deep_profile ({} deep samples, {} failed)",
                deep.successful, deep.failed
            )
        } else {
            "pipeline: fast_profile only".to_string()
        },
    ]);
    profile.training_info.specialties = specialties;
    if run_deep_pass && profile_raw_dimension < DEFAULT_PROFILE_RAW_DIMENSION {
        profile.training_info.specialties.push(format!(
            "adaptive deep preview size {}px (default {}px)",
            profile_raw_dimension, DEFAULT_PROFILE_RAW_DIMENSION
        ));
    }
    profile
        .training_info
        .specialties
        .extend(texts.trailing_specialties);

    log_info(format!(
        "{label} adaptive regression start samples={} union_sources={}",
        regression_samples.len(),
        union_source_count,
    ));
    let reused = reused_model.is_some();
    let mut adaptive_model = reused_model.or_else(|| train_adaptive_model(&regression_samples));
    if !reused && let Some(model) = adaptive_model.as_mut() {
        model.feature_max_dimension = profile_raw_dimension;
    }
    log_info(format!(
        "{label} adaptive regression complete model={}",
        adaptive_model.is_some()
    ));
    profile.adaptive_model = adaptive_model;
    profile.feature_signature =
        redlnx_engine::adaptive_model::average_signatures(&profile_signatures);
    profile.scene_signature = redlnx_engine::adaptive_model::scene_signature(
        regression_samples
            .iter()
            .map(|sample| sample.axis_scores.as_slice()),
    );
    profile.light_distribution = redlnx_common::LightDistribution::of(
        regression_samples
            .iter()
            .filter_map(|sample| sample.light.map(|(_, measure)| measure.scene_light)),
    );
    if let Some(model) = &profile.adaptive_model {
        profile.training_info.specialties.push(format!(
            "adaptive regression on {} samples",
            model.training_samples
        ));
    } else if !regression_samples.is_empty() {
        profile.training_info.specialties.push(format!(
            "{} feature samples found (need >= 24 for regression)",
            regression_samples.len()
        ));
    }

    profile.mask_patterns = mask_patterns
        .into_iter()
        .map(|p| redlnx_common::MaskPattern {
            mask_type: match p.mask_type {
                redlnx_engine::profiling::MaskType::Sky => redlnx_common::MaskType::Sky,
                redlnx_engine::profiling::MaskType::Subject => redlnx_common::MaskType::Subject,
                redlnx_engine::profiling::MaskType::Background => {
                    redlnx_common::MaskType::Background
                }
                redlnx_engine::profiling::MaskType::RadialGradient => {
                    redlnx_common::MaskType::RadialGradient
                }
                redlnx_engine::profiling::MaskType::LinearGradient => {
                    redlnx_common::MaskType::LinearGradient
                }
                redlnx_engine::profiling::MaskType::Range => redlnx_common::MaskType::Range,
            },
            usage_pct: p.usage_pct,
            adjustments: p.adjustments,
            enabled: p.enabled,
        })
        .collect();
    profile.mask_reliance_score = mask_metrics.mask_reliance_score;
    profile.semantic_mask_usage_pct = mask_metrics.semantic_mask_usage_rate;
    profile.mask_editing_behavior = mask_metrics.behavior;
    profile.shooting_signature = shooting_signature.clone();

    // Camera profile and film simulation come from the gated decision plan; the
    // accumulator argmaxes below only feed the result's `dominant_*` strings.
    profile.sample_adjustments = redlnx_engine::adaptive_model::with_gated_style_choices(
        &profile.sample_adjustments,
        profile.adaptive_model.as_ref().map(|m| &m.decision_plan),
    );

    // After the gated camera-profile/film-simulation decision, so the tags
    // describe what the pack applies. Profiles without stored tags fall back to
    // recomputing.
    profile.tags = redlnx_engine::style_tags::generate_style_tags(
        &profile.sample_adjustments,
        &profile.shooting_signature,
        profile.mask_editing_behavior,
        profile.mask_reliance_score,
        &profile.mask_patterns,
    );

    log_info(format!(
        "{label} profiling saving style profile id={} mask_patterns={}",
        profile.id,
        profile.mask_patterns.len()
    ));

    let result = StyleProfilingResult {
        style_id: profile.id.to_string(),
        style_name: profile.name.clone(),
        total_xmp_files: total_fast,
        parsed_xmp_files: successful,
        failed_xmp_files: failed,
        confidence,
        detected_genre: detected_genre.display_name().to_string(),
        dominant_camera_profile: dominant_camera_profile
            .map(|v| format!("{:?}", v))
            .unwrap_or_else(|| "Unknown".to_string()),
        dominant_film_simulation: dominant_film_simulation.map(|v| format!("{:?}", v)),
        processing_time_seconds: start.elapsed().as_secs_f64(),
        training_mode: if run_deep_pass {
            "fast+deep".to_string()
        } else {
            "fast".to_string()
        },
        fast_samples: successful,
        deep_samples: regression_samples.len(),
        deep_successful: deep.successful,
        deep_failed: deep.failed,
        deep_attempted: deep.attempted,
        deep_cache_hits: deep.cache_hits,
        deep_cache_misses: deep.cache_misses,
        deep_exif_attempted: deep_exif_stats.attempted,
        deep_exif_with_any_data: deep_exif_stats.with_any_data,
        deep_exif_with_shooting_data: deep_exif_stats.with_shooting_data,
        deep_exif_missing_all: deep_exif_stats.missing_all,
        deep_exif_via_kamadak: deep_exif_stats.via_kamadak,
        deep_exif_via_rawler: deep_exif_stats.via_rawler,
        deep_exif_any_coverage_pct: deep_exif_stats.any_coverage_pct(),
        deep_exif_shooting_coverage_pct: deep_exif_stats.shooting_coverage_pct(),
        remapped_derived_sources: source_selection_stats.remapped_derived_sources,
        skipped_derived_sources: source_selection_stats.skipped_derived_sources,
        skipped_ai_sources: source_selection_stats.skipped_ai_sources,
        skipped_duplicate_sources: source_selection_stats.skipped_duplicate_sources,
        training_health_score,
        records_with_raw_path,
        records_with_camera_make,
        records_with_camera_model,
        records_with_non_default_camera_profile,
        records_with_film_simulation,
        records_with_any_masks: mask_metrics.records_with_any_masks,
        records_with_semantic_masks: mask_metrics.records_with_semantic_masks,
        mask_usage_rate: mask_metrics.mask_usage_rate,
        semantic_mask_usage_rate: mask_metrics.semantic_mask_usage_rate,
        mask_reliance_score: mask_metrics.mask_reliance_score,
        style_behavior: mask_behavior_label(mask_metrics.behavior).to_string(),
        records_with_shooting_metadata,
        shooting_signature,
        model_path: profile.model_path.to_string_lossy().to_string(),
        // The caller sets this after persisting.
        model_exists: false,
        adjustment_preview: build_adjustment_preview(&sample_adjustments),
        suggested_preview_candidates: build_preview_candidates(&preview_candidate_paths),
        mask_patterns: profile
            .mask_patterns
            .iter()
            .map(|p| MaskPatternInfo {
                mask_type: format!("{:?}", p.mask_type),
                usage_pct: p.usage_pct,
                adjustments: serde_json::to_value(&p.adjustments).unwrap_or_default(),
                enabled: p.enabled,
            })
            .collect(),
        tags: profile.tags.clone(),
        provenance: provenance_summary,
        errors,
    };

    (profile, result)
}
