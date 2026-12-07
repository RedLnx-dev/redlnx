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

//! The pack pipeline.
//!
//! View specs and roles, the deduplicated extraction union, the join
//! carry-over, the black-and-white finalization and the fit/assembly. The
//! corpus adapter supplies how its corpus is materialized, how a view selects
//! its deep subset, and how deep results become fit inputs under its
//! provenance policy.

use std::collections::{HashMap, HashSet};

use redlnx_common::{AdaptiveRegressionModel, PhotoGenre, ProvenanceSummary};
use redlnx_engine::profiling::deep_pass::TrainingSourceSelectionStats;

use crate::logging::log_info;

use super::super::{evidence_store::EvidenceRecord, sample_dump::DumpedSample, service};
use super::views::{self, BlackWhitePlan, ViewFitInputs};
use super::xmp::XmpAdapter;
use super::{
    DeepUnionEntry, PackCounters, PackFamily, PackMember, PackMemberRole, PackStage,
    PackTrainContext, PackTrainRequest, PhotoIdentity, UnionPositions, results_for_view,
};

/// A fit target: which corpus records it owns, what it is, and how it names
/// itself.
#[derive(Clone)]
pub(crate) struct ViewSpec {
    pub(crate) role: PackMemberRole,
    pub(crate) source_id: Option<String>,
    pub(crate) name: String,
    pub(crate) genre: Option<String>,
    /// Corpus indices, in corpus order.
    pub(crate) members: Vec<usize>,
    pub(crate) union_source_count: usize,
}

impl ViewSpec {
    pub(crate) fn is_signature(&self) -> bool {
        self.role == PackMemberRole::Signature
    }

    /// Same deep selection and same samples: the two views fit the same
    /// model.
    pub(crate) fn fits_like(&self, other: &ViewSpec) -> bool {
        self.members == other.members && self.genre == other.genre
    }
}

/// One photo a view decided to extract, with the plan index that view will
/// address it by.
#[derive(Clone, Copy)]
pub(crate) struct ViewSelection {
    pub(crate) corpus_index: usize,
    pub(crate) plan_index: usize,
}

/// What the corpus adapter produces for one view out of that view's deep
/// results.
pub(crate) struct ViewOutcome {
    pub(crate) inputs: ViewFitInputs,
    pub(crate) evidence: Vec<EvidenceRecord>,
    pub(crate) dump: Vec<DumpedSample>,
    pub(crate) provenance: ProvenanceSummary,
}

/// What a view's fit takes besides its samples: the words and the figures of
/// the run they come from.
pub(crate) struct FitSource {
    pub(crate) texts: service::SourceTexts,
    pub(crate) detected_genre: PhotoGenre,
    pub(crate) description: Option<String>,
    pub(crate) creator: Option<String>,
    pub(crate) pack_id: String,
    pub(crate) pack_name: Option<String>,
    pub(crate) run_deep_pass: bool,
    pub(crate) profile_raw_dimension: u32,
    pub(crate) selection_stats: TrainingSourceSelectionStats,
    pub(crate) deep: service::DeepRunCounters,
    pub(crate) provenance_summary: ProvenanceSummary,
    pub(crate) started: std::time::Instant,
    /// The signature's model, for a view over exactly its samples.
    pub(crate) reused_model: Option<AdaptiveRegressionModel>,
}

pub(crate) struct DriveInputs<'a> {
    pub(crate) request: &'a PackTrainRequest,
    pub(crate) ctx: &'a PackTrainContext<'a>,
    pub(crate) heartbeat: &'a redlnx_engine::profiling::deep_pass::ProfilingHeartbeatGuard,
    pub(crate) fast_successful: usize,
    pub(crate) fast_failed: usize,
    pub(crate) materialize_seconds: f64,
    pub(crate) started: std::time::Instant,
}

pub(super) fn drive(
    adapter: &XmpAdapter<'_>,
    inputs: DriveInputs<'_>,
) -> Result<PackFamily, String> {
    let DriveInputs {
        request,
        ctx,
        heartbeat,
        fast_successful,
        fast_failed,
        materialize_seconds,
        started,
    } = inputs;
    let run_deep_pass = request.deep_profile.unwrap_or(true);

    let mut views = build_view_specs(adapter, request)?;

    let selections: Vec<Vec<ViewSelection>> = views
        .iter()
        .map(|view| {
            if run_deep_pass {
                adapter.select_view_deep(view)
            } else {
                Vec::new()
            }
        })
        .collect();

    let (union_order, positions) = build_deep_union(adapter, &selections);
    let entries: Vec<DeepUnionEntry<'_>> = union_order
        .iter()
        .filter_map(|index| adapter.union_entry(*index))
        .collect();
    (ctx.stage)(PackStage::DeepUnion {
        planned: entries.len(),
    });
    let extraction_started = std::time::Instant::now();
    let union = super::run_deep_union(
        &entries,
        super::DeepUnionCtx {
            source_label: adapter.source_label(),
            stage: ctx.stage.as_ref(),
            settings: &ctx.settings,
            hooks: ctx.hooks,
            heartbeat,
            profile_raw_dimension: adapter.profile_raw_dimension(),
            total_fast: adapter.corpus_len(),
            fast_successful,
            fast_failed,
            selected: views[0].members.len(),
        },
    );
    let extract_seconds = extraction_started.elapsed().as_secs_f64();
    if ctx
        .hooks
        .cancelled
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        return Err("Profiling cancelled by user".to_string());
    }

    // A join brings the pack's stored samples back so the signature and the
    // B&W look are refitted over old + new, never averaged from profiles.
    let stored = if request.join_existing {
        let corpus = views::stored_pack_corpus(&ctx.existing_evidence, Some(&request.pack_id));
        if corpus.is_empty() {
            return Err(views::LEGACY_PACK_REFUSAL.to_string());
        }
        corpus
    } else {
        Vec::new()
    };
    let replaced: HashSet<String> = request
        .collections
        .iter()
        .map(|collection| collection.source_id.clone())
        .collect();

    let fit_source =
        |view: &ViewSpec, inputs: &ViewFitInputs, provenance_summary, reused_model| FitSource {
            texts: adapter.fit_texts(view),
            detected_genre: adapter.detected_genre(view, &inputs.regression_samples),
            description: request.description.clone(),
            creator: request.creator.clone(),
            pack_id: request.pack_id.clone(),
            pack_name: Some(request.pack_name.clone()),
            run_deep_pass,
            profile_raw_dimension: adapter.profile_raw_dimension(),
            selection_stats: adapter.selection_stats(),
            deep: service::DeepRunCounters {
                successful: union.successful,
                failed: union.failed,
                attempted: union.to_extract,
                cache_hits: union.cache_hits,
                cache_misses: union.cache_misses,
            },
            provenance_summary,
            started,
            reused_model,
        };

    let fit_started = std::time::Instant::now();
    let fit_total = views.len();
    let mut members: Vec<PackMember> = Vec::new();
    let mut evidence: Vec<EvidenceRecord> = Vec::new();
    let mut signature_dump: Vec<DumpedSample> = Vec::new();
    let mut mono_dump: Vec<DumpedSample> = Vec::new();
    let mut family_provenance = ProvenanceSummary::default();
    let mut black_white_view: Option<(usize, ViewSpec)> = None;

    for (view_index, view) in views.iter().enumerate() {
        let outcome = adapter.build_view(
            view,
            results_for_view(&union.results, &selections[view_index], &positions),
            &request.pack_id,
        )?;
        let ViewOutcome {
            mut inputs,
            evidence: mut view_evidence,
            dump,
            provenance,
        } = outcome;
        evidence.append(&mut view_evidence);

        if view.role == PackMemberRole::BlackWhite {
            // Kept; whether it becomes a profile is decided below, against
            // everything the fit has.
            mono_dump = dump;
            black_white_view = Some((view_index, view.clone()));
            continue;
        }
        if view.is_signature() {
            signature_dump = dump.clone();
            family_provenance = provenance.clone();
            if !stored.is_empty() {
                let carried = inputs.extend_from_samples(carry_over(&stored, &replaced, &evidence));
                log_info(format!(
                    "{} pack join: signature refitted over {} stored + {} fresh samples",
                    adapter.source_label(),
                    carried,
                    signature_dump.len()
                ));
            }
        }
        (ctx.stage)(PackStage::Fitting {
            index: view_index + 1,
            total: fit_total,
            name: view.name.clone(),
        });
        // A collection view over exactly the signature's samples (one
        // collection, nothing carried over) has the signature's fit.
        let reused_model = members
            .first()
            .filter(|signature| {
                signature.role == PackMemberRole::Signature
                    && stored.is_empty()
                    && view.role == PackMemberRole::Collection
                    && views[0].fits_like(view)
            })
            .and_then(|signature| signature.profile.adaptive_model.clone());
        if reused_model.is_some() {
            log_info(format!(
                "{} pack view '{}': reusing the signature's fit over the same samples",
                adapter.source_label(),
                view.name
            ));
        }
        let source = fit_source(view, &inputs, provenance, reused_model);
        let member = fit_view(view, inputs, source);
        (ctx.stage)(fitted(&member));
        members.push(member);
    }

    if let Some((view_index, view)) = black_white_view {
        let carried: Vec<DumpedSample> = carry_over(&stored, &replaced, &evidence)
            .into_iter()
            .cloned()
            .collect();
        if let Some(inputs) = views::finalize_black_white(views::BlackWhiteMaterial {
            mono_view: &mono_dump,
            signature: &signature_dump,
            carried: &carried,
        }) {
            (ctx.stage)(PackStage::Fitting {
                index: view_index + 1,
                total: fit_total,
                name: view.name.clone(),
            });
            let source = fit_source(&view, &inputs, family_provenance.clone(), None);
            let member = fit_view(&view, inputs, source);
            (ctx.stage)(fitted(&member));
            members.push(member);
        } else {
            views.retain(|spec| spec.role != PackMemberRole::BlackWhite);
        }
    }
    let fit_seconds = fit_started.elapsed().as_secs_f64();

    let signature_position = members
        .iter()
        .position(|member| member.role == PackMemberRole::Signature)
        .ok_or_else(|| "pack family produced no signature".to_string())?;
    let signature = members.remove(signature_position);

    Ok(PackFamily {
        refit: false,
        provenance_summary: family_provenance,
        counters: PackCounters {
            unique_fast: adapter.corpus_len(),
            unique_deep_planned: entries.len(),
            unique_deep_executed: union.to_extract,
            deep_cache_hits: union.cache_hits,
            deep_cache_misses: union.cache_misses,
            reused_evidence_samples: stored.len(),
            fits: members.len() + 1,
            workers: union.workers,
            provider: union.provider.clone(),
            membership: views
                .iter()
                .map(|view| (view.name.clone(), view.members.len()))
                .collect(),
            materialize_seconds,
            extract_seconds,
            fit_seconds,
        },
        signature,
        substyles: members,
        evidence,
    })
}

/// Signature (the union of every declared collection), one view per
/// collection, and the mono view when the eligible corpus shows one.
fn build_view_specs(
    adapter: &XmpAdapter<'_>,
    request: &PackTrainRequest,
) -> Result<Vec<ViewSpec>, String> {
    let mut collections: Vec<ViewSpec> = Vec::new();
    let mut signature_members: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for collection in &request.collections {
        let members = adapter.members_of(collection);
        if members.is_empty() {
            return Err(format!(
                "Collection '{}' matched no record in the materialized corpus",
                collection.name
            ));
        }
        for index in &members {
            if seen.insert(*index) {
                signature_members.push(*index);
            }
        }
        collections.push(ViewSpec {
            role: PackMemberRole::Collection,
            source_id: Some(collection.source_id.clone()),
            name: collection.name.clone(),
            genre: collection.genre.clone().or_else(|| request.genre.clone()),
            members,
            union_source_count: 1,
        });
    }
    signature_members.sort_unstable();
    let mono_members: Vec<usize> = signature_members
        .iter()
        .copied()
        .filter(|index| views::is_mono(adapter.adjustments(*index)))
        .collect();
    // Provisional: the mono deep subset must be planned before extraction. The
    // final decision is taken again on the samples the fit received.
    let planned = views::decide_black_white(signature_members.len(), mono_members.len());
    let signature_is_mono = planned == BlackWhitePlan::SignatureIsMono;

    let mut views = vec![ViewSpec {
        role: PackMemberRole::Signature,
        source_id: None,
        name: request.pack_name.trim().to_string(),
        genre: request.genre.clone(),
        members: if signature_is_mono {
            mono_members.clone()
        } else {
            signature_members
        },
        union_source_count: request.collections.len(),
    }];
    views.extend(collections);
    if planned == BlackWhitePlan::SeparateProfile {
        views.push(ViewSpec {
            role: PackMemberRole::BlackWhite,
            source_id: None,
            name: views::black_white_profile_name(&request.pack_name),
            genre: request.genre.clone(),
            members: mono_members,
            union_source_count: 1,
        });
    }
    Ok(views)
}

/// Fold the per-view selections into one extraction list. A photo selected by
/// two views takes one union slot mapped into both, without shrinking either
/// view's budget.
fn build_deep_union(
    adapter: &XmpAdapter<'_>,
    selections: &[Vec<ViewSelection>],
) -> (Vec<usize>, UnionPositions) {
    let mut order: Vec<usize> = Vec::new();
    let mut by_identity: HashMap<PhotoIdentity, usize> = HashMap::new();
    let mut positions: UnionPositions = HashMap::new();
    for selection in selections {
        for item in selection {
            let Some(identity) = adapter.identity(item.corpus_index) else {
                continue;
            };
            let position = *by_identity.entry(identity).or_insert_with(|| {
                order.push(item.corpus_index);
                order.len() - 1
            });
            positions.insert(item.corpus_index, position);
        }
    }
    (order, positions)
}

/// Stored samples that survive this run: a collection being retrained is
/// replaced wholesale, and a stored revision the run just re-mined is not
/// counted twice.
pub(crate) fn carry_over<'a>(
    stored: &'a [views::StoredSample],
    replaced: &HashSet<String>,
    fresh: &[EvidenceRecord],
) -> Vec<&'a DumpedSample> {
    let fresh_identities: HashSet<(String, String)> =
        fresh.iter().map(|record| record.identity_key()).collect();
    stored
        .iter()
        .filter(|sample| {
            !sample
                .collection_source_ids
                .iter()
                .any(|id| replaced.contains(id))
                && !fresh_identities.contains(&(
                    sample.content_fingerprint.clone(),
                    sample.variant_key.clone(),
                ))
        })
        .map(|sample| &sample.sample)
        .collect()
}

/// What a finished fit tells the progress: the photos its model learned from
/// and the parts it fitted.
fn fitted(member: &PackMember) -> PackStage {
    let model = member.profile.adaptive_model.as_ref();
    PackStage::Fitted {
        role: member.role,
        photos: model.map_or(0, |model| model.training_samples),
        light: model.is_some_and(|model| !model.light_offsets.is_empty()),
        white: model.is_some_and(|model| model.white_balance_offsets.is_some()),
    }
}

/// One view's member of the family: its samples through the fit every
/// training source shares.
pub(crate) fn fit_view(view: &ViewSpec, inputs: ViewFitInputs, source: FitSource) -> PackMember {
    let member_count = inputs.regression_samples.len();
    let record_views: Vec<service::RecordView<'_>> = inputs
        .adjustments
        .iter()
        .map(|adjustments| service::RecordView {
            has_raw_path: true,
            adjustments,
        })
        .collect();
    let (mut profile, result) = service::fit_and_assemble(service::FitAssembleInputs {
        texts: source.texts,
        style_name: view.name.clone(),
        detected_genre: source.detected_genre,
        description: source.description,
        creator: source.creator,
        pack_id: Some(source.pack_id),
        pack_name: source.pack_name,
        is_pack_default: Some(view.is_signature()),
        run_deep_pass: source.run_deep_pass,
        union_source_count: view.union_source_count,
        reused_model: source.reused_model,
        profile_raw_dimension: source.profile_raw_dimension,
        total_fast: view.members.len(),
        successful: view.members.len(),
        failed: 0,
        records: record_views,
        accumulator: inputs.accumulator,
        regression_samples: inputs.regression_samples,
        profile_signatures: inputs.profile_signatures,
        preview_candidate_paths: inputs.preview_candidate_paths,
        provenance_summary: source.provenance_summary,
        source_selection_stats: source.selection_stats,
        deep: source.deep,
        deep_exif_stats: inputs.deep_exif_stats,
        errors: Vec::new(),
        start: source.started,
    });
    profile.is_pack_default = view.is_signature();
    PackMember {
        role: view.role,
        source_id: view.source_id.clone(),
        member_count,
        profile,
        result,
    }
}
