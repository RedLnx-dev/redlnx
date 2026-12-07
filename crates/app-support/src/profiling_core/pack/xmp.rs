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

//! Library corpus adapter.
//!
//! The hygiene this corpus owns — sidecar poison, native-vs-imported carrier,
//! `weigh_samples` provenance — is applied while materializing and planning.
//!
//! Membership is a set of files, and some files the Library hands over are
//! sidecars. A sidecar names its RAW only through
//! [`infer_raw_path_for_xmp`] (`IMG.xmp` belongs to `IMG.ARW`), so member paths
//! are resolved by that same resolver and compared as photo identities, never
//! by trimming an extension.

use std::collections::{BTreeMap, HashMap, HashSet};

use redlnx_common::{DevelopSettings, PhotoGenre, ProvenanceSummary};
use redlnx_engine::adaptive_model::{DEFAULT_RECENCY_HALF_LIFE_DAYS, TrainingSample};
use redlnx_engine::genre::{detect_genre_from_paths, genre_from_events, parse_genre};
use redlnx_engine::profiling::ProfilingAccumulator;
use redlnx_engine::profiling::deep_pass::*;

use super::super::{select_deep_samples, service, stable_deep_sample_seed, xmp_training, xmp_view};
use super::driver::{DriveInputs, ViewOutcome, ViewSelection, ViewSpec, drive};
use super::views::ViewFitInputs;
use super::{
    DeepUnionEntry, PackCollectionRequest, PackFamily, PackSource, PackStage, PackTrainContext,
    PackTrainRequest, PhotoIdentity, photo_identity, view_deep_cap,
};

const SOURCE_LABEL: &str = "library";

pub(super) fn train(
    request: PackTrainRequest,
    ctx: PackTrainContext<'_>,
) -> Result<PackFamily, String> {
    let PackSource {
        xmp_files,
        catalog_develops,
        pre_excluded_bridge_applied,
    } = &request.source;

    let started = std::time::Instant::now();
    let pack_name = request.pack_name.trim().to_string();
    (ctx.stage)(PackStage::Materializing);
    let materialized = xmp_training::materialize_xmp_corpus(
        xmp_training::XmpMaterializeRequest {
            xmp_files: xmp_files.clone(),
            catalog_develops: catalog_develops.clone(),
            pre_excluded_bridge_applied: *pre_excluded_bridge_applied,
            deep_profile: request.deep_profile,
            run_label: pack_name.clone(),
        },
        ctx.hooks,
    )?;
    let heartbeat = materialized.heartbeat;
    let corpus = materialized.corpus.parsed_records;
    let materialize_seconds = started.elapsed().as_secs_f64();

    let mut source_totals: BTreeMap<String, u32> = BTreeMap::new();
    for record in &corpus {
        *source_totals.entry(record.source.clone()).or_default() += 1;
    }
    let adapter = XmpAdapter {
        source_by_raw_path: corpus
            .iter()
            .filter_map(|record| {
                record
                    .raw_path
                    .as_ref()
                    .map(|path| (path.to_string_lossy().into_owned(), record.source.clone()))
            })
            .collect(),
        source_grade: redlnx_common::detect_catalog_grade(
            corpus
                .iter()
                .filter_map(|record| record.raw_path.as_ref())
                .filter_map(|path| path.extension().and_then(|ext| ext.to_str())),
        ),
        profile_raw_dimension: adaptive_profile_raw_dimension(corpus.len()),
        selection_stats: materialized.source_selection_stats,
        excluded_bridge: materialized.corpus.excluded_bridge_applied,
        excluded_adaptive: materialized.corpus.excluded_adaptive_profile,
        xmp_file_paths: materialized.corpus.xmp_file_paths,
        genre: request.genre.clone(),
        source_totals,
        corpus: &corpus,
    };
    drive(
        &adapter,
        DriveInputs {
            request: &request,
            ctx: &ctx,
            heartbeat: &heartbeat,
            fast_successful: materialized.corpus.successful,
            fast_failed: materialized.corpus.failed,
            materialize_seconds,
            started,
        },
    )
}

/// The corpus-specific half of a pack run.
pub(super) struct XmpAdapter<'a> {
    corpus: &'a [ParsedXmpRecord],
    source_by_raw_path: HashMap<String, String>,
    source_totals: BTreeMap<String, u32>,
    source_grade: Option<redlnx_common::SourceGrade>,
    profile_raw_dimension: u32,
    selection_stats: TrainingSourceSelectionStats,
    excluded_bridge: u32,
    excluded_adaptive: u32,
    xmp_file_paths: Vec<std::path::PathBuf>,
    genre: Option<String>,
}

/// A declared member path as the Library hands it over. A sidecar is resolved
/// to the RAW it belongs to by the ingest's own resolver; anything else is
/// already a photo path.
fn member_identity(path: &str) -> Option<PhotoIdentity> {
    let path = std::path::Path::new(path.trim());
    if path.as_os_str().is_empty() {
        return None;
    }
    let resolved = if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xmp"))
    {
        redlnx_core::photo_files::infer_raw_path_for_xmp(path)?
    } else {
        path.to_path_buf()
    };
    Some(photo_identity(&resolved))
}

impl XmpAdapter<'_> {
    pub(super) fn source_label(&self) -> &'static str {
        SOURCE_LABEL
    }

    pub(super) fn corpus_len(&self) -> usize {
        self.corpus.len()
    }

    pub(super) fn adjustments(&self, index: usize) -> &DevelopSettings {
        &self.corpus[index].adjustments
    }

    /// `None` when the record has no on-disk photo to extract.
    pub(super) fn identity(&self, index: usize) -> Option<PhotoIdentity> {
        self.corpus[index]
            .raw_path
            .as_ref()
            .map(|path| photo_identity(path))
    }

    pub(super) fn union_entry(&self, index: usize) -> Option<DeepUnionEntry<'_>> {
        let record = &self.corpus[index];
        Some(DeepUnionEntry {
            raw_path: record.raw_path.as_ref()?,
            adjustments: &record.adjustments,
            touch_time_unix_seconds: record.touch_time_unix_seconds,
        })
    }

    pub(super) fn members_of(&self, collection: &PackCollectionRequest) -> Vec<usize> {
        let declared: HashSet<PhotoIdentity> = collection
            .member_paths
            .iter()
            .filter_map(|path| member_identity(path))
            .collect();
        (0..self.corpus.len())
            .filter(|index| {
                self.identity(*index)
                    .is_some_and(|identity| declared.contains(&identity))
            })
            .collect()
    }

    /// The photos this view would extract on its own — same cap, same seed,
    /// same order it would have had alone.
    pub(super) fn select_view_deep(&self, view: &ViewSpec) -> Vec<ViewSelection> {
        let candidates: Vec<usize> = view
            .members
            .iter()
            .copied()
            .filter(|index| self.corpus[*index].raw_path.is_some())
            .collect();
        let seed = stable_deep_sample_seed(
            &candidates
                .iter()
                .filter_map(|index| self.corpus[*index].raw_path.as_ref())
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        );
        select_deep_samples(candidates, view_deep_cap(), seed)
            .into_iter()
            .enumerate()
            .map(|(plan_index, corpus_index)| ViewSelection {
                corpus_index,
                plan_index,
            })
            .collect()
    }

    pub(super) fn build_view(
        &self,
        view: &ViewSpec,
        results: Vec<service::DeepResult>,
        pack_id: &str,
    ) -> Result<ViewOutcome, String> {
        let samples = xmp_view::build_view_samples(
            results,
            xmp_view::XmpViewParams {
                genre: view.genre.clone(),
                source_by_raw_path: &self.source_by_raw_path,
                pack_id: Some(pack_id.to_string()),
                collection_source_ids: view
                    .source_id
                    .clone()
                    .map(|id| vec![id])
                    .unwrap_or_default(),
            },
        )?;
        let mut accumulator = ProfilingAccumulator::default();
        for index in &view.members {
            accumulator.add(&self.corpus[*index].adjustments);
        }
        Ok(ViewOutcome {
            provenance: self.provenance_summary(&samples),
            inputs: ViewFitInputs {
                adjustments: view
                    .members
                    .iter()
                    .map(|index| self.corpus[*index].adjustments.clone())
                    .collect(),
                accumulator,
                regression_samples: samples.regression_samples,
                profile_signatures: samples.profile_signatures,
                preview_candidate_paths: samples.preview_candidate_paths,
                deep_exif_stats: samples.deep_exif_stats,
            },
            evidence: samples.evidence_records,
            dump: samples.dump_records,
        })
    }

    pub(super) fn fit_texts(&self, view: &ViewSpec) -> service::SourceTexts {
        service::SourceTexts {
            label: SOURCE_LABEL,
            base_model_deep: "fast+deep-profile",
            base_model_fast: "fast-profile",
            description_default: format!("Pack view '{}' from one materialized corpus", view.name),
            leading_specialties: vec!["XMP profiling".to_string()],
            trailing_specialties: vec![format!("pack view members {}", view.members.len())],
        }
    }

    /// The view's genre: the one declared for it, else the one the scene
    /// model's `event` axis gives the samples it fits ([`genre_from_events`]),
    /// else the one the names of its sidecar paths read as.
    pub(super) fn detected_genre(&self, view: &ViewSpec, samples: &[TrainingSample]) -> PhotoGenre {
        parse_genre(view.genre.as_deref().or(self.genre.as_deref()))
            .or_else(|| {
                genre_from_events(samples.iter().map(|sample| sample.axis_scores.as_slice()))
            })
            .unwrap_or_else(|| {
                detect_genre_from_paths(self.xmp_file_paths.iter().map(|path| path.as_path()))
            })
    }

    pub(super) fn selection_stats(&self) -> TrainingSourceSelectionStats {
        self.selection_stats
    }

    pub(super) fn profile_raw_dimension(&self) -> u32 {
        self.profile_raw_dimension
    }

    fn provenance_summary(&self, samples: &xmp_view::XmpViewSamples) -> ProvenanceSummary {
        let source_counts: Vec<redlnx_common::TrainingSourceCount> = self
            .source_totals
            .iter()
            .map(|(source, total)| redlnx_common::TrainingSourceCount {
                source: source.clone(),
                total: *total,
                included: samples.included_by_source.get(source).copied().unwrap_or(0),
            })
            .collect();
        let source = if source_counts.len() == 1 {
            source_counts[0].source.clone()
        } else {
            "mixed".to_string()
        };
        ProvenanceSummary {
            total_photos: samples.items as u32 + self.excluded_bridge + self.excluded_adaptive,
            excluded_untouched: samples.excluded_untouched,
            excluded_adaptive_profile: samples.excluded_adaptive_profile + self.excluded_adaptive,
            excluded_bridge_applied: samples.excluded_bridge_applied + self.excluded_bridge,
            preset_bulk_groups: samples.preset_bulk_groups,
            preset_bulk_collapsed_members: 0,
            recency_half_life_days: if samples.has_touch_times {
                DEFAULT_RECENCY_HALF_LIFE_DAYS
            } else {
                0.0
            },
            source,
            source_counts,
            source_grade: self.source_grade,
            ..Default::default()
        }
    }
}
