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

//! Corpus materialization for pack training: discovery, fast pass and source
//! hygiene over catalog develops and XMP sidecars. Progress callback and
//! cancel/pause flags, no Tauri types.

use crate::logging::{log_info, log_warn};
use redlnx_core::photo_files::{
    find_xmp_sidecar_for_raw, infer_raw_path_for_xmp, is_derived_training_asset_path,
    resolve_original_raw_for_training,
};
use redlnx_engine::adaptive_model::{
    EditProvenance, ProvenanceInput, TouchState, detect_provenance,
};
use redlnx_engine::profiling::analysis::*;
use redlnx_engine::profiling::deep_pass::*;
use redlnx_xmp::xmp_parser;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::{LrcatTrainHooks, ProfileProgressEvent, wait_if_profiling_paused};

/// Catalog develop already resolved for carrier provenance and
/// anti-ouroboros by the Tauri adapter. Native RedLnx and imported lrcat
/// rows join the same corpus as XMP records before sampling.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDevelopInput {
    pub raw_path: String,
    pub content_fingerprint: Option<String>,
    pub adjustments: redlnx_common::DevelopSettings,
    pub saved_at: Option<chrono::DateTime<chrono::Utc>>,
    pub source: String,
}

/// Ingestion outcome: the corpus the pack views are planned over.
pub(crate) struct XmpIngestedCorpus {
    pub(crate) parsed_records: Vec<ParsedXmpRecord>,
    pub(crate) successful: usize,
    pub(crate) failed: usize,
    /// Sidecar paths of the run — the genre-detection fallback input.
    pub(crate) xmp_file_paths: Vec<PathBuf>,
    pub(crate) excluded_bridge_applied: u32,
    pub(crate) excluded_adaptive_profile: u32,
}

/// Why the sidecar hygiene rejects an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidecarExclusion {
    BridgeApplied,
    AdaptiveProfile,
    Neutral,
}

/// The hygiene rule of a sidecar edit, shared by the Library counts and the
/// fast pass: our own apply, an adaptive profile, or no develop at all. The
/// AI-poison markers are read by the fast pass alone.
pub fn sidecar_exclusion(adjustments: &redlnx_common::DevelopSettings) -> Option<SidecarExclusion> {
    let provenance = detect_provenance(&[ProvenanceInput {
        touch_state: TouchState::Adjusted,
        adjustments: adjustments.clone(),
        scope_key: None,
    }]);
    match provenance.first() {
        Some(EditProvenance::BridgeApplied) => Some(SidecarExclusion::BridgeApplied),
        Some(EditProvenance::AdaptiveProfile) => Some(SidecarExclusion::AdaptiveProfile),
        _ if is_training_neutral_adjustments(adjustments) => Some(SidecarExclusion::Neutral),
        _ => None,
    }
}

/// Inputs of the fast pass. A pack materializes the union and slices per view
/// afterwards.
pub(crate) struct XmpMaterializeRequest {
    pub(crate) xmp_files: Vec<String>,
    pub(crate) catalog_develops: Vec<CatalogDevelopInput>,
    pub(crate) pre_excluded_bridge_applied: u32,
    pub(crate) deep_profile: Option<bool>,
    /// Heartbeat label of the run: the style name, or the pack name.
    pub(crate) run_label: String,
}

pub(crate) struct XmpMaterialized {
    pub(crate) corpus: XmpIngestedCorpus,
    pub(crate) source_selection_stats: TrainingSourceSelectionStats,
    pub(crate) heartbeat: ProfilingHeartbeatGuard,
}

pub(crate) fn materialize_xmp_corpus(
    request: XmpMaterializeRequest,
    hooks: &LrcatTrainHooks<'_>,
) -> Result<XmpMaterialized, String> {
    let catalog_develops = request.catalog_develops;
    let run_deep_pass = request.deep_profile.unwrap_or(true);

    log_info(format!(
        "xmp profiling start run='{}' deep={}",
        request.run_label, run_deep_pass
    ));

    let mut xmp_files: Vec<PathBuf> = Vec::new();
    let mut seen_xmp: HashSet<PathBuf> = HashSet::new();
    for file in request
        .xmp_files
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    {
        if file.is_file() && seen_xmp.insert(file.clone()) {
            xmp_files.push(file);
        }
    }
    if xmp_files.is_empty() && catalog_develops.is_empty() {
        log_warn("xmp profiling aborted: no eligible photo in the sources");
        return Err("No eligible photo in the selected sources".to_string());
    }

    let total_fast = xmp_files.len() + catalog_develops.len();
    let total_deep_estimate = if run_deep_pass {
        total_fast.min(DEFAULT_MAX_DEEP_SAMPLES)
    } else {
        0
    };
    let total_progress = total_fast + total_deep_estimate;
    let mut progress_limiter = ProgressEmitLimiter::new();

    log_info(format!(
        "xmp profiling discovered fast_total={} deep_estimate={} total_progress={}",
        total_fast, total_deep_estimate, total_progress
    ));
    let heartbeat = start_profiling_heartbeat("xmp", &request.run_label, total_progress);
    heartbeat.update("fast", "scan_xmp", 0, total_progress, 0, 0, None, None);

    (hooks.progress)(ProfileProgressEvent {
        total: total_progress,
        phase: "fast".to_string(),
        step: Some("scan_xmp".to_string()),
        ..Default::default()
    });
    progress_limiter.mark_emitted(0, "fast");

    let mut parsed_records: Vec<ParsedXmpRecord> = Vec::new();
    let mut successful = 0usize;
    let mut failed = 0usize;
    let mut errors: Vec<String> = Vec::new();
    let mut source_selection_stats = TrainingSourceSelectionStats::default();
    let mut seen_training_sources: HashSet<PathBuf> = HashSet::new();
    let mut fast_excluded_bridge = request.pre_excluded_bridge_applied;
    let mut fast_excluded_adaptive = 0u32;

    // Catalog records enter the existing corpus first. Their RAW identity
    // reserves the dedup key, so the sidecar for the same asset cannot become
    // a second (or poisoned fallback) opinion.
    for input in catalog_develops {
        let raw_path = PathBuf::from(&input.raw_path);
        if !seen_training_sources.insert(raw_path.clone()) {
            source_selection_stats.skipped_duplicate_sources += 1;
            continue;
        }
        if is_training_neutral_adjustments(&input.adjustments) {
            source_selection_stats.skipped_neutral_sources += 1;
            continue;
        }
        parsed_records.push(ParsedXmpRecord {
            raw_path: Some(raw_path.clone()),
            adjustments: input.adjustments,
            source: input.source,
            touch_time_unix_seconds: input.saved_at.map(|value| value.timestamp()),
            content_fingerprint: input.content_fingerprint,
        });
        successful += 1;
    }

    let native_fast_count = parsed_records.len();
    for (idx, xmp_path) in xmp_files.iter().enumerate() {
        wait_if_profiling_paused(hooks.paused, hooks.cancelled)?;
        if hooks.cancelled.load(Ordering::Relaxed) {
            return Err("Profiling cancelled by user".to_string());
        }

        let current_file = xmp_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| xmp_path.to_string_lossy().to_string());
        heartbeat.update(
            "fast",
            "parse_xmp",
            idx,
            total_progress,
            successful,
            failed,
            Some(current_file.clone()),
            None,
        );

        let mut current_raw_path: Option<String> = None;

        let mut selected_xmp_path = xmp_path.to_path_buf();
        let mut selected_raw_path = infer_raw_path_for_xmp(xmp_path);

        if let Some(raw_path) = selected_raw_path.as_ref()
            && is_derived_training_asset_path(raw_path)
        {
            match resolve_original_raw_for_training(raw_path) {
                Some(original_raw_path) => match find_xmp_sidecar_for_raw(&original_raw_path) {
                    Some(original_xmp_path) => {
                        selected_xmp_path = original_xmp_path;
                        selected_raw_path = Some(original_raw_path);
                        source_selection_stats.remapped_derived_sources += 1;
                    }
                    None => {
                        source_selection_stats.skipped_derived_sources += 1;
                        let message = format!(
                            "xmp training skipped derived source '{}' because the original sidecar XMP was not found",
                            raw_path.display()
                        );
                        push_training_warning(&mut errors, message);
                        let processed = native_fast_count + idx + 1;
                        heartbeat.update(
                            "fast",
                            "parse_xmp",
                            processed,
                            total_progress,
                            successful,
                            failed,
                            Some(current_file.clone()),
                            current_raw_path.clone(),
                        );
                        continue;
                    }
                },
                None => {
                    source_selection_stats.skipped_derived_sources += 1;
                    push_training_warning(
                        &mut errors,
                        format!(
                            "xmp training skipped derived source '{}' because the original RAW was not found",
                            raw_path.display()
                        ),
                    );
                    let processed = native_fast_count + idx + 1;
                    heartbeat.update(
                        "fast",
                        "parse_xmp",
                        processed,
                        total_progress,
                        successful,
                        failed,
                        Some(current_file.clone()),
                        current_raw_path.clone(),
                    );
                    continue;
                }
            }
        }

        current_raw_path = selected_raw_path
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());

        let training_source_key = selected_raw_path
            .clone()
            .unwrap_or_else(|| selected_xmp_path.clone());
        if !seen_training_sources.insert(training_source_key.clone()) {
            source_selection_stats.skipped_duplicate_sources += 1;
            let processed = native_fast_count + idx + 1;
            heartbeat.update(
                "fast",
                "parse_xmp",
                processed,
                total_progress,
                successful,
                failed,
                Some(current_file.clone()),
                current_raw_path.clone(),
            );
            continue;
        }

        match xmp_parser::detect_ai_training_poison_path(&selected_xmp_path) {
            Ok(Some(reason)) => {
                source_selection_stats.skipped_ai_sources += 1;
                let message = format!(
                    "xmp training skipped '{}' because it uses {}",
                    selected_xmp_path.display(),
                    reason
                );
                push_training_warning(&mut errors, message);
            }
            Ok(None) => match xmp_parser::parse_xmp_with_metadata(&selected_xmp_path) {
                Ok((adjustments, _metadata)) => {
                    if let Some(exclusion) = sidecar_exclusion(&adjustments) {
                        match exclusion {
                            SidecarExclusion::BridgeApplied => {
                                fast_excluded_bridge += 1;
                                push_training_warning(
                                    &mut errors,
                                    format!(
                                        "xmp training skipped bridge-authored sidecar '{}'",
                                        selected_xmp_path.display()
                                    ),
                                );
                            }
                            SidecarExclusion::AdaptiveProfile => {
                                fast_excluded_adaptive += 1;
                                push_training_warning(
                                    &mut errors,
                                    format!(
                                        "xmp training skipped adaptive-profile sidecar '{}'",
                                        selected_xmp_path.display()
                                    ),
                                );
                            }
                            SidecarExclusion::Neutral => {
                                source_selection_stats.skipped_neutral_sources += 1;
                            }
                        }
                        let processed = native_fast_count + idx + 1;
                        heartbeat.update(
                            "fast",
                            "parse_xmp",
                            processed,
                            total_progress,
                            successful,
                            failed,
                            Some(current_file.clone()),
                            current_raw_path.clone(),
                        );
                        continue;
                    }
                    parsed_records.push(ParsedXmpRecord {
                        raw_path: selected_raw_path.clone(),
                        adjustments,
                        source: "xmp".to_string(),
                        touch_time_unix_seconds: None,
                        content_fingerprint: None,
                    });
                    successful += 1;
                }
                Err(e) => {
                    failed += 1;
                    if errors.len() < 20 {
                        errors.push(format!("{}: {}", selected_xmp_path.display(), e));
                    }
                }
            },
            Err(e) => {
                failed += 1;
                if errors.len() < 20 {
                    errors.push(format!("{}: {}", selected_xmp_path.display(), e));
                }
            }
        }

        let processed = native_fast_count + idx + 1;
        heartbeat.update(
            "fast",
            "parse_xmp",
            processed,
            total_progress,
            successful,
            failed,
            Some(current_file.clone()),
            current_raw_path.clone(),
        );
        if progress_limiter.should_emit(processed, total_progress, "fast") {
            let percentage = (processed as f32 / total_progress as f32) * 100.0;
            (hooks.progress)(ProfileProgressEvent {
                total: total_progress,
                processed,
                successful,
                failed,
                phase: "fast".to_string(),
                step: Some("parse_xmp".to_string()),
                current_file: xmp_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string()),
                current_raw_path,
                percentage,
                ..Default::default()
            });
            progress_limiter.mark_emitted(processed, "fast");
        }
    }

    log_training_source_selection_summary("xmp", source_selection_stats, &mut errors);

    if successful == 0 {
        return Err("Unable to parse any XMP file in selected folder".to_string());
    }

    let corpus = XmpIngestedCorpus {
        parsed_records,
        successful,
        failed,
        xmp_file_paths: xmp_files,
        excluded_bridge_applied: fast_excluded_bridge,
        excluded_adaptive_profile: fast_excluded_adaptive,
    };
    Ok(XmpMaterialized {
        corpus,
        source_selection_stats,
        heartbeat,
    })
}
