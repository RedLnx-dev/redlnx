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

//! The two product rules a pack view obeys: how the black-and-white look
//! becomes a view, and how a stored corpus becomes fit inputs again.
//!
//! Kept in one place so every source applies them identically. A view's deep
//! subset and provenance plan are the ordinary per-source machinery.

use std::collections::{HashMap, HashSet};

use redlnx_common::{DecisionThresholds, DevelopSettings, ImageFeatures};
use redlnx_engine::adaptive_model::{TrainingSample, feature_signature};
use redlnx_engine::profiling::ProfilingAccumulator;

use super::super::{evidence_store, sample_dump::DumpedSample};

pub const LEGACY_PACK_REFUSAL: &str = "This pack was trained before the corpus was stored, so a new collection cannot be joined \
     to it. Retrain this pack with the current training pipeline.";

/// Share of the eligible corpus above which the pack signature IS the mono
/// look, so no second profile is minted for it.
pub(crate) const SIGNATURE_MONO_SHARE: f32 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlackWhitePlan {
    /// The corpus is essentially mono: the signature is fitted on the mono
    /// view and there is no separate B&W profile to duplicate it.
    SignatureIsMono,
    /// Mixed corpus with enough mono support for one non-default profile.
    SeparateProfile,
    /// Not enough mono support to decide anything. The samples stay in
    /// evidence; no profile claims a look the corpus does not show.
    EvidenceOnly,
}

/// One formula for every source, at planning and at fit time.
///
/// `total` is the whole eligible population, mono and colour, including at fit
/// time the stored samples a join carried over; counting only mono would
/// inflate the share. Support is gated by the decision plan's abstention
/// threshold.
pub(crate) fn decide_black_white(total: usize, mono: usize) -> BlackWhitePlan {
    if total == 0 || mono == 0 {
        return BlackWhitePlan::EvidenceOnly;
    }
    if mono as f32 / total as f32 >= SIGNATURE_MONO_SHARE {
        return BlackWhitePlan::SignatureIsMono;
    }
    if mono >= DecisionThresholds::default().min_support {
        return BlackWhitePlan::SeparateProfile;
    }
    BlackWhitePlan::EvidenceOnly
}

pub(crate) fn black_white_profile_name(pack_name: &str) -> String {
    format!("{} B&W", pack_name.trim())
}

pub(crate) fn is_mono(adjustments: &DevelopSettings) -> bool {
    adjustments.is_blackwhite()
}

/// Everything the mono look can be fitted from: its own extraction, the
/// signature's samples, and — on a join — the pack's carried-over corpus.
pub(crate) struct BlackWhiteMaterial<'a> {
    pub(crate) mono_view: &'a [DumpedSample],
    pub(crate) signature: &'a [DumpedSample],
    pub(crate) carried: &'a [DumpedSample],
}

/// Decide, on the material the fit has, whether the pack ships a separate B&W
/// profile, and build its inputs when it does.
///
/// The mono view's own extraction is used: it reached photos beyond the
/// signature's budget. The denominator is the whole population those samples
/// were drawn from, colour included.
pub(crate) fn finalize_black_white(material: BlackWhiteMaterial<'_>) -> Option<ViewFitInputs> {
    let mut population: Vec<&DumpedSample> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for sample in material
        .signature
        .iter()
        .chain(material.carried)
        .chain(material.mono_view)
    {
        if seen.insert(sample.raw_path.as_str()) {
            population.push(sample);
        }
    }
    let mono: Vec<&DumpedSample> = population
        .iter()
        .copied()
        .filter(|sample| is_mono(&sample.adjustments))
        .collect();
    if decide_black_white(population.len(), mono.len()) != BlackWhitePlan::SeparateProfile {
        return None;
    }
    let mut inputs = ViewFitInputs::default();
    inputs.extend_from_samples(mono);
    Some(inputs)
}

/// A pack sample recovered from the durable archive, ready to be refitted.
pub(crate) struct StoredSample {
    pub(crate) content_fingerprint: String,
    pub(crate) variant_key: String,
    pub(crate) collection_source_ids: Vec<String>,
    pub(crate) sample: DumpedSample,
}

/// The stored corpus of `pack_id`, or of every pack without one, deduplicated
/// by photographic identity. Records without a fit payload (legacy) are
/// dropped here: a join needs material it can refit.
pub(crate) fn stored_pack_corpus(
    records: &[evidence_store::EvidenceRecord],
    pack_id: Option<&str>,
) -> Vec<StoredSample> {
    let mut out: Vec<StoredSample> = Vec::new();
    let mut index_of: HashMap<(String, String), usize> = HashMap::new();
    for record in evidence_store::active_pack_samples(records, pack_id) {
        let Some(sample) = record.sample.clone() else {
            continue;
        };
        let key = record.identity_key();
        match index_of.get(&key) {
            Some(position) => {
                let existing: &mut StoredSample = &mut out[*position];
                existing.sample = sample;
                existing
                    .collection_source_ids
                    .extend(record.collection_source_ids.iter().cloned());
                existing.collection_source_ids.sort();
                existing.collection_source_ids.dedup();
            }
            None => {
                index_of.insert(key, out.len());
                out.push(StoredSample {
                    content_fingerprint: record.content_fingerprint.clone(),
                    variant_key: record.variant_key.clone(),
                    collection_source_ids: record.collection_source_ids.clone(),
                    sample,
                });
            }
        }
    }
    out
}

/// The owned fit inputs of one view. Source adapters fill it from their own
/// deep results; a join extends it with stored samples so the signature is
/// refitted over old + new instead of averaging profiles.
///
/// EXIF extraction stats count only this run's decodes, never stored samples.
#[derive(Default)]
pub(crate) struct ViewFitInputs {
    pub(crate) adjustments: Vec<DevelopSettings>,
    pub(crate) accumulator: ProfilingAccumulator,
    pub(crate) regression_samples: Vec<TrainingSample>,
    pub(crate) profile_signatures: Vec<redlnx_common::FeatureSignature>,
    pub(crate) preview_candidate_paths: Vec<String>,
    pub(crate) deep_exif_stats: redlnx_engine::profiling::deep_pass::ExifCoverageStats,
}

impl ViewFitInputs {
    pub(crate) fn extend_from_samples<'a>(
        &mut self,
        samples: impl IntoIterator<Item = &'a DumpedSample>,
    ) -> usize {
        let mut added = 0usize;
        for sample in samples {
            let features: &ImageFeatures = &sample.image_features;
            self.accumulator.add(&sample.adjustments);
            self.adjustments.push(sample.adjustments.clone());
            self.profile_signatures.push(feature_signature(features));
            let training = sample.to_training_sample();
            self.regression_samples.push(training);
            self.preview_candidate_paths.push(sample.raw_path.clone());
            added += 1;
        }
        added
    }
}
