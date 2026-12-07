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

//! Deep results → fit inputs, for one view of a materialized Library corpus.
//!
//! It keeps the corpus's own hygiene: there is no `untouched` here — a RAW without a
//! sidecar never reaches this stage — so provenance detection's job is
//! preset-bulk (identical sidecars = a preset synced across a shoot), and the
//! recency weight only applies where a carrier carries a real save time. No
//! invented timestamp proxy.

use std::collections::{BTreeMap, HashMap};

use redlnx_engine::adaptive_model::{
    CameraContextStats, DEFAULT_RECENCY_HALF_LIFE_DAYS, ExposureContextStats,
    MINING_BURST_MAX_GAP_SECS, ProvenanceInput, TouchState, TrainingSample, burst_collapse_factors,
    weigh_samples,
};
use redlnx_engine::event_grouping::{GroupingPhoto, event_scope_keys};
use redlnx_engine::profiling::catalog_source::catalog_folder_filter;
use redlnx_engine::profiling::deep_pass::ExifCoverageStats;

use crate::logging::log_info;

use super::{evidence_store, now_unix_seconds, parse_capture_time_seconds, sample_dump, service};

pub(crate) struct XmpViewParams<'a> {
    pub(crate) genre: Option<String>,
    /// Carrier of each RAW path (native RedLnx vs imported lrcat), for the
    /// per-source honesty counters.
    pub(crate) source_by_raw_path: &'a HashMap<String, String>,
    pub(crate) pack_id: Option<String>,
    pub(crate) collection_source_ids: Vec<String>,
}

#[derive(Default)]
pub(crate) struct XmpViewSamples {
    pub(crate) regression_samples: Vec<TrainingSample>,
    pub(crate) profile_signatures: Vec<redlnx_common::FeatureSignature>,
    pub(crate) preview_candidate_paths: Vec<String>,
    pub(crate) deep_exif_stats: ExifCoverageStats,
    pub(crate) evidence_records: Vec<evidence_store::EvidenceRecord>,
    pub(crate) dump_records: Vec<sample_dump::DumpedSample>,
    pub(crate) items: usize,
    pub(crate) excluded_untouched: u32,
    pub(crate) excluded_adaptive_profile: u32,
    pub(crate) excluded_bridge_applied: u32,
    pub(crate) preset_bulk_groups: u32,
    pub(crate) has_touch_times: bool,
    pub(crate) included_by_source: BTreeMap<String, u32>,
}

pub(crate) fn build_view_samples(
    deep_items: Vec<service::DeepResult>,
    params: XmpViewParams<'_>,
) -> Result<XmpViewSamples, String> {
    let mut out = XmpViewSamples {
        items: deep_items.len(),
        ..XmpViewSamples::default()
    };
    let mut provenance_inputs: Vec<ProvenanceInput> = Vec::with_capacity(deep_items.len());
    let mut capture_times: Vec<Option<i64>> = Vec::with_capacity(deep_items.len());
    let mut folder_keys: Vec<Option<String>> = Vec::with_capacity(deep_items.len());
    let mut cam_ctx_stats = CameraContextStats::default();
    let mut exposure_ctx_stats = ExposureContextStats::default();
    for item in &deep_items {
        out.deep_exif_stats.record(&item.exif_diagnostics);
        cam_ctx_stats.record(&item.wb_features, Some(&item.adjustments));
        exposure_ctx_stats.record(&item.wb_features);
        out.profile_signatures.push(item.feature_sig.clone());
        folder_keys.push(catalog_folder_filter(Some(&item.raw_path)));
        provenance_inputs.push(ProvenanceInput {
            touch_state: TouchState::Adjusted,
            adjustments: item.adjustments.clone(),
            scope_key: None,
        });
        capture_times.push(parse_capture_time_seconds(
            item.exif_diagnostics.metadata.date_taken.as_deref(),
        ));
    }
    cam_ctx_stats.log_degradation("xmp");
    exposure_ctx_stats.log_degradation("xmp");

    // S12 event-pooling: the scope is the EVENT from `group_events`, so
    // delta-from-preset matching crosses the folders of one event.
    let grouping_photos: Vec<GroupingPhoto<'_>> = deep_items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            folder_keys[idx].as_deref().map(|folder| GroupingPhoto {
                index: idx,
                id: &item.raw_path,
                folder,
                capture_ts: capture_times[idx],
                embedding: None,
            })
        })
        .collect();
    let event_scopes = event_scope_keys(&grouping_photos, deep_items.len());
    for (input, scope) in provenance_inputs.iter_mut().zip(event_scopes) {
        input.scope_key = scope;
    }

    let touch_times: Vec<Option<i64>> = deep_items
        .iter()
        .map(|item| item.touch_time_unix_seconds)
        .collect();
    let weighting = weigh_samples(
        &provenance_inputs,
        &touch_times,
        now_unix_seconds(),
        DEFAULT_RECENCY_HALF_LIFE_DAYS,
    );
    // Burst collapse: members split the weight (1/burst_size), so one burst
    // contributes one opinion.
    let scope_keys: Vec<Option<String>> = provenance_inputs
        .iter()
        .map(|input| input.scope_key.clone())
        .collect();
    let burst_collapse = burst_collapse_factors(
        &capture_times,
        &scope_keys,
        &weighting.weights,
        MINING_BURST_MAX_GAP_SECS,
    );
    log_info(format!(
        "xmp profiling burst-collapse bursts={} members={} (weight = 1/burst_size per member)",
        burst_collapse.bursts, burst_collapse.burst_members
    ));
    let sample_weights: Vec<f32> = weighting
        .weights
        .iter()
        .zip(burst_collapse.factors.iter())
        .map(|(weight, factor)| weight * factor)
        .collect();
    for (item, weight) in deep_items.iter().zip(weighting.weights.iter()) {
        if *weight > 0.0
            && let Some(source) = params.source_by_raw_path.get(&item.raw_path)
        {
            *out.included_by_source.entry(source.clone()).or_default() += 1;
        }
    }
    out.excluded_untouched = weighting.excluded_untouched;
    out.excluded_adaptive_profile = weighting.excluded_adaptive_profile;
    out.excluded_bridge_applied = weighting.excluded_bridge_applied;
    out.preset_bulk_groups = weighting.preset_bulk_groups;
    out.has_touch_times = touch_times.iter().any(Option::is_some);

    for (idx, item) in deep_items.into_iter().enumerate() {
        let scene = item
            .wb_features
            .scene_type
            .as_ref()
            .and_then(|label| label.as_scene_type());
        let capture_time = capture_times[idx];
        let event_id = provenance_inputs[idx].scope_key.clone();
        let payload = sample_dump::DumpedSample {
            raw_path: item.raw_path.clone(),
            feature_row: item.feature_row.clone(),
            adjustments: item.adjustments.clone(),
            scene,
            capture_time_seconds: capture_time,
            event_id,
            genre: params.genre.clone(),
            axis_scores: item.wb_features.axis_scores.clone(),
            provenance: Some(weighting.provenance[idx].clone()),
            sample_weight: sample_weights[idx],
            image_features: item.wb_features.clone(),
        };
        let evidence_record =
            evidence_store::EvidenceRecord::from_sample(evidence_store::EvidenceSampleInput {
                raw_path: &item.raw_path,
                content_fingerprint: item
                    .content_fingerprint
                    .clone()
                    .expect("Required fingerprint policy guarantees a fingerprint"),
                variant_key: "master",
                feature_row: &item.feature_row,
                adjustments: &item.adjustments,
                image_features: &item.wb_features,
                provenance: weighting.provenance[idx].clone(),
                weight: sample_weights[idx],
                valid_from: item.touch_time_unix_seconds.unwrap_or(0),
            })?;
        out.evidence_records.push(
            evidence_record
                .with_membership(params.pack_id.clone(), params.collection_source_ids.clone())
                .with_sample(payload.clone()),
        );
        out.regression_samples.push(payload.to_training_sample());
        out.preview_candidate_paths.push(item.raw_path);
        out.dump_records.push(payload);
    }

    Ok(out)
}
