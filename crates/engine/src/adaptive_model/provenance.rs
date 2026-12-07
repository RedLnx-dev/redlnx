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

//! Edit-provenance hygiene for adaptive-model training data.
//!
//! Classifies each catalog photo by how its develop settings came to be:
//!
//! - [`EditProvenance::Untouched`]: never developed. Absence of data, not a
//!   neutral choice: response weight 0, excluded. A photo worked on and left
//!   near-neutral stays in.
//! - [`EditProvenance::PresetBulk`]: in a group with bit-identical parametric
//!   settings (a bulk preset). The group is one look observation and zero
//!   response observations: N copies would teach "no response to the photo".
//! - [`EditProvenance::Adjusted`]: an individual edit, full signal. A photo
//!   diverging from a preset-bulk group on few sliders yields the per-slider
//!   delta from that baseline, the cleanest response signal.
//!
//! The recency weight is separate and composable: a long catalog spans several
//! eras of taste, and the latest is the one to learn.

use redlnx_common::{CameraProfile, DevelopSettings};
use std::collections::{BTreeMap, HashMap};

use super::SLIDER_SPECS;
use super::training::TrainingSample;
use crate::develop_record::is_machine_only;

/// Minimum number of photos sharing identical parametric settings before the
/// group is treated as a bulk-applied preset rather than coincidence.
pub const PRESET_BULK_MIN_GROUP_SIZE: usize = 4;

/// Default half-life for the recency weight, in days (~2 years): an edit two
/// years old counts half as much as one made today.
pub const DEFAULT_RECENCY_HALF_LIFE_DAYS: f32 = 730.0;

/// Fraction of sliders a photo must share (bit-quantized equal) with a
/// preset-bulk baseline for the divergent rest to qualify as a delta-from-preset.
const DELTA_MIN_SHARED_FRACTION: f32 = 0.75;

/// Quantization for the parametric hash and per-slider equality: absorbs f32
/// round-trip noise without collapsing any crs slider step.
pub(crate) const SLIDER_HASH_QUANTUM: f32 = 1e-3;

/// One slider's divergence from a preset baseline: `delta = photo - preset`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SliderDelta {
    pub slider: String,
    pub delta: f32,
}

/// Where a photo's develop settings came from. See the module docs for the
/// training semantics of each variant.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum EditProvenance {
    /// Never worked on in Develop — absence of data, not a neutral choice.
    Untouched,
    /// The catalog did not record whether the photo was worked on (older lrcat
    /// schema without `hasDevelopAdjustmentsEx`). The develop blob is real but
    /// may be a default import: weight 0.5, not excluded.
    Unknown,
    /// Developed with an automatic adaptive profile: not the
    /// photographer's choice. Zero weight and excluded like
    /// [`EditProvenance::Untouched`], counted separately for the honesty block.
    AdaptiveProfile,
    /// Develop state its writers made and no hand corrected since
    /// ([`is_machine_only`]): our own output, so zero weight and excluded, or
    /// the model would train on itself. Counted separately for the honesty
    /// block. Once a lever is corrected the photo is `Adjusted`, its accepted
    /// levers at [`crate::develop_record::ACCEPTED_LEVER_WEIGHT`].
    BridgeApplied,
    /// Member of a bulk-preset group (identical parametric settings).
    PresetBulk { group_id: u64, group_size: usize },
    /// Individually edited. `delta_from_preset` is present when the photo is
    /// a small divergence from a preset-bulk baseline in the same scope.
    Adjusted {
        delta_from_preset: Option<Vec<SliderDelta>>,
    },
}

/// Adaptive profiles land in `Custom(name)` with the exact name
/// of the adaptive-profile marker (case-insensitive). Matched exactly, not by substring, so
/// a user profile named "My Adaptive Punch" is kept.
pub fn is_adaptive_profile(profile: &CameraProfile) -> bool {
    matches!(profile, CameraProfile::Custom(name) if name.trim().eq_ignore_ascii_case("Adobe Adaptive"))
}

impl EditProvenance {
    /// Per-photo weight for response training (how the photographer reacts to
    /// one photo's state).
    pub fn response_weight(&self) -> f32 {
        match self {
            EditProvenance::Untouched
            | EditProvenance::AdaptiveProfile
            | EditProvenance::BridgeApplied
            | EditProvenance::PresetBulk { .. } => 0.0,
            EditProvenance::Unknown => 0.5,
            EditProvenance::Adjusted { .. } => 1.0,
        }
    }
}

/// Exponential recency weight: 1.0 at `now`, halving every `half_life_days`;
/// future ages clamp to 1.0. Multiplies [`EditProvenance::response_weight`].
pub fn recency_weight(edit_unix_seconds: i64, now_unix_seconds: i64, half_life_days: f32) -> f32 {
    if !half_life_days.is_finite() || half_life_days <= 0.0 {
        return 1.0;
    }
    let age_seconds = (now_unix_seconds - edit_unix_seconds).max(0) as f32;
    let age_days = age_seconds / 86_400.0;
    0.5f32.powf(age_days / half_life_days)
}

/// Catalog develop-flag state. A missing flag is unknown provenance
/// (de-weighted), not a verified untouched (excluded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchState {
    /// Verified never worked on in Develop (lrcat `hasDevelopAdjustmentsEx <= 0`).
    Untouched,
    /// Verified worked on, or an edit/sidecar is known to be present.
    Adjusted,
    /// The catalog did not record the flag (older schema). Unknown provenance.
    Unknown,
}

/// Per-photo input to [`detect_provenance`].
#[derive(Debug, Clone)]
pub struct ProvenanceInput {
    /// Catalog develop-flag state (lrcat `hasDevelopAdjustmentsEx`): verified
    /// untouched, verified adjusted, or unknown (missing flag on an older
    /// schema). See [`TouchState`].
    pub touch_state: TouchState,
    pub adjustments: DevelopSettings,
    /// Folder/collection key used to scope delta-from-preset matching.
    pub scope_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProvenanceIdentity {
    pub image_id: i64,
    pub raw_path: Option<String>,
    pub copy_identity: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProvenancePlanInput {
    pub provenance: ProvenanceInput,
    pub identity: ProvenanceIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetBulkGroupPlan {
    pub group_id: u64,
    pub group_size: usize,
    pub representative_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetBulkBaselinePlan {
    pub scope_key: String,
    pub group_id: u64,
    pub representative_index: usize,
}

#[derive(Debug, Clone)]
pub struct ProvenancePlan {
    pub provenance: Vec<EditProvenance>,
    pub look_deep_indices: Vec<usize>,
    pub response_indices: Vec<usize>,
    pub preset_bulk_groups: Vec<PresetBulkGroupPlan>,
    pub preset_bulk_baselines: Vec<PresetBulkBaselinePlan>,
    pub preset_bulk_members: usize,
    pub collapsed_members: usize,
    pub excluded_no_signal: usize,
}

pub fn plan_provenance(inputs: &[ProvenancePlanInput]) -> ProvenancePlan {
    let provenance_inputs: Vec<ProvenanceInput> = inputs
        .iter()
        .map(|input| input.provenance.clone())
        .collect();
    let provenance = detect_provenance(&provenance_inputs);
    let mut members_by_group: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    let mut response_indices = Vec::new();
    let mut excluded_no_signal = 0usize;

    for (index, classification) in provenance.iter().enumerate() {
        match classification {
            EditProvenance::PresetBulk { group_id, .. } => {
                members_by_group.entry(*group_id).or_default().push(index);
            }
            EditProvenance::Adjusted { .. } | EditProvenance::Unknown => {
                response_indices.push(index);
            }
            EditProvenance::Untouched
            | EditProvenance::AdaptiveProfile
            | EditProvenance::BridgeApplied => excluded_no_signal += 1,
        }
    }

    response_indices.sort_by(|left, right| {
        inputs[*left]
            .identity
            .cmp(&inputs[*right].identity)
            .then_with(|| left.cmp(right))
    });

    let mut preset_bulk_groups = Vec::with_capacity(members_by_group.len());
    for (group_id, members) in &members_by_group {
        let representative_index = *members
            .iter()
            .min_by(|left, right| {
                inputs[**left]
                    .identity
                    .cmp(&inputs[**right].identity)
                    .then_with(|| left.cmp(right))
            })
            .expect("preset-bulk group must contain a member");
        preset_bulk_groups.push(PresetBulkGroupPlan {
            group_id: *group_id,
            group_size: members.len(),
            representative_index,
        });
    }
    preset_bulk_groups.sort_by(|left, right| {
        inputs[left.representative_index]
            .identity
            .cmp(&inputs[right.representative_index].identity)
            .then_with(|| left.group_id.cmp(&right.group_id))
    });

    let mut look_deep_indices = response_indices.clone();
    look_deep_indices.extend(
        preset_bulk_groups
            .iter()
            .map(|group| group.representative_index),
    );
    look_deep_indices.sort_by(|left, right| {
        inputs[*left]
            .identity
            .cmp(&inputs[*right].identity)
            .then_with(|| left.cmp(right))
    });

    let representatives_by_group: BTreeMap<u64, usize> = preset_bulk_groups
        .iter()
        .map(|group| (group.group_id, group.representative_index))
        .collect();
    let mut baselines = BTreeMap::new();
    for (index, classification) in provenance.iter().enumerate() {
        let EditProvenance::PresetBulk { group_id, .. } = classification else {
            continue;
        };
        let Some(scope_key) = inputs[index].provenance.scope_key.as_ref() else {
            continue;
        };
        baselines
            .entry((scope_key.clone(), *group_id))
            .or_insert(representatives_by_group[group_id]);
    }
    let preset_bulk_baselines = baselines
        .into_iter()
        .map(
            |((scope_key, group_id), representative_index)| PresetBulkBaselinePlan {
                scope_key,
                group_id,
                representative_index,
            },
        )
        .collect();
    let preset_bulk_members = preset_bulk_groups
        .iter()
        .map(|group| group.group_size)
        .sum();
    let collapsed_members = preset_bulk_groups
        .iter()
        .map(|group| group.group_size.saturating_sub(1))
        .sum();

    ProvenancePlan {
        provenance,
        look_deep_indices,
        response_indices,
        preset_bulk_groups,
        preset_bulk_baselines,
        preset_bulk_members,
        collapsed_members,
        excluded_no_signal,
    }
}

/// Classify a batch of photos into [`EditProvenance`] values, index-aligned
/// with `inputs`. Returns a new vector; inputs are not mutated.
pub fn detect_provenance(inputs: &[ProvenanceInput]) -> Vec<EditProvenance> {
    // Group by the hash of the SLIDER_SPECS vector (no crop, geometry or
    // metadata).
    let mut groups: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, input) in inputs.iter().enumerate() {
        // Only verified-adjusted photos join a preset-bulk group; the other
        // classes must not seed or inflate one.
        if input.touch_state == TouchState::Adjusted
            && !is_adaptive_profile(&input.adjustments.camera_profile)
            && !is_machine_only(&input.adjustments)
        {
            groups
                .entry(parametric_hash(&input.adjustments))
                .or_default()
                .push(idx);
        }
    }

    let bulk_groups: HashMap<u64, usize> = groups
        .iter()
        .filter(|(_, members)| members.len() >= PRESET_BULK_MIN_GROUP_SIZE)
        .map(|(hash, members)| (*hash, members.len()))
        .collect();

    // Scope -> preset baselines present in that scope (one representative
    // index per bulk group; members are identical by construction).
    let mut baselines_by_scope: HashMap<&str, Vec<usize>> = HashMap::new();
    for (hash, members) in &groups {
        if !bulk_groups.contains_key(hash) {
            continue;
        }
        for &member in members {
            if let Some(scope) = inputs[member].scope_key.as_deref() {
                let entry = baselines_by_scope.entry(scope).or_default();
                if !entry
                    .iter()
                    .any(|&existing| parametric_hash(&inputs[existing].adjustments) == *hash)
                {
                    entry.push(member);
                }
            }
        }
    }
    // HashMap order is random per run and `delta_from_scoped_baseline` breaks
    // ties by first-seen: sort so the lowest input index wins.
    for baselines in baselines_by_scope.values_mut() {
        baselines.sort_unstable();
    }

    inputs
        .iter()
        .map(|input| {
            match input.touch_state {
                TouchState::Untouched => return EditProvenance::Untouched,
                TouchState::Unknown => return EditProvenance::Unknown,
                TouchState::Adjusted => {}
            }
            if is_adaptive_profile(&input.adjustments.camera_profile) {
                return EditProvenance::AdaptiveProfile;
            }
            if is_machine_only(&input.adjustments) {
                return EditProvenance::BridgeApplied;
            }
            let hash = parametric_hash(&input.adjustments);
            if let Some(&group_size) = bulk_groups.get(&hash) {
                return EditProvenance::PresetBulk {
                    group_id: hash,
                    group_size,
                };
            }
            EditProvenance::Adjusted {
                delta_from_preset: delta_from_scoped_baseline(input, &baselines_by_scope, inputs),
            }
        })
        .collect()
}

/// Delta-from-preset, exact match only: the in-scope baseline sharing the most
/// quantized-equal sliders; past [`DELTA_MIN_SHARED_FRACTION`] the divergent
/// sliders' deltas are the response signal, else `None`.
fn delta_from_scoped_baseline(
    input: &ProvenanceInput,
    baselines_by_scope: &HashMap<&str, Vec<usize>>,
    inputs: &[ProvenanceInput],
) -> Option<Vec<SliderDelta>> {
    let scope = input.scope_key.as_deref()?;
    let baselines = baselines_by_scope.get(scope)?;

    let mut best: Option<(usize, Vec<SliderDelta>)> = None;
    for &baseline_idx in baselines {
        let baseline = &inputs[baseline_idx].adjustments;
        let mut shared = 0usize;
        let mut deltas: Vec<SliderDelta> = Vec::new();
        for spec in SLIDER_SPECS {
            let photo_value = (spec.getter)(&input.adjustments);
            let baseline_value = (spec.getter)(baseline);
            if quantize(photo_value) == quantize(baseline_value) {
                shared += 1;
            } else {
                deltas.push(SliderDelta {
                    slider: spec.key.to_string(),
                    delta: photo_value - baseline_value,
                });
            }
        }
        let shared_fraction = shared as f32 / SLIDER_SPECS.len() as f32;
        if shared_fraction < DELTA_MIN_SHARED_FRACTION || deltas.is_empty() {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(best_shared, _)| shared > *best_shared)
        {
            best = Some((shared, deltas));
        }
    }
    best.map(|(_, deltas)| deltas)
}

/// Hash of the parametric slider vector, quantized so f32 round-trip noise
/// does not split identical presets into distinct groups.
fn parametric_hash(adjustments: &DevelopSettings) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for spec in SLIDER_SPECS {
        quantize((spec.getter)(adjustments)).hash(&mut hasher);
    }
    hasher.finish()
}

fn quantize(value: f32) -> i64 {
    if value.is_finite() {
        (value / SLIDER_HASH_QUANTUM).round() as i64
    } else {
        i64::MIN
    }
}

/// Result of [`weigh_samples`]: per-sample provenance + composite weight, plus
/// the two honesty counters the `alter_ego.json` `sources` block reports.
#[derive(Debug, Clone)]
pub struct ProvenanceWeighting {
    /// Classification per input, index-aligned with the `inputs` slice.
    pub provenance: Vec<EditProvenance>,
    /// Composite weight per input (`response_weight × recency_weight`).
    pub weights: Vec<f32>,
    /// How many inputs were classified [`EditProvenance::Untouched`].
    pub excluded_untouched: u32,
    /// Inputs classified [`EditProvenance::Unknown`] (trained at half weight),
    /// reported apart from verified untouched.
    pub unknown_provenance: u32,
    /// How many inputs were classified [`EditProvenance::AdaptiveProfile`].
    pub excluded_adaptive_profile: u32,
    /// How many inputs were classified [`EditProvenance::BridgeApplied`].
    pub excluded_bridge_applied: u32,
    /// How many distinct preset-bulk groups were collapsed.
    pub preset_bulk_groups: u32,
}

/// Provenance and weight for a batch: [`detect_provenance`], then
/// `response_weight × recency_weight`. `touch_times[i]` is the last-edit unix
/// time; `None` (e.g. the XMP-folder path) means no recency decay. The counters
/// feed the `alter_ego.json` honesty block.
pub fn weigh_samples(
    inputs: &[ProvenanceInput],
    touch_times: &[Option<i64>],
    now_unix_seconds: i64,
    half_life_days: f32,
) -> ProvenanceWeighting {
    let provenance = detect_provenance(inputs);
    let mut weights = Vec::with_capacity(provenance.len());
    let mut excluded_untouched = 0u32;
    let mut unknown_provenance = 0u32;
    let mut excluded_adaptive_profile = 0u32;
    let mut excluded_bridge_applied = 0u32;
    let mut bulk_groups: std::collections::HashSet<u64> = std::collections::HashSet::new();

    for (idx, p) in provenance.iter().enumerate() {
        match p {
            EditProvenance::Untouched => excluded_untouched += 1,
            EditProvenance::Unknown => unknown_provenance += 1,
            EditProvenance::AdaptiveProfile => excluded_adaptive_profile += 1,
            EditProvenance::BridgeApplied => excluded_bridge_applied += 1,
            EditProvenance::PresetBulk { group_id, .. } => {
                bulk_groups.insert(*group_id);
            }
            EditProvenance::Adjusted { .. } => {}
        }
        let recency = touch_times
            .get(idx)
            .copied()
            .flatten()
            .map(|touch| recency_weight(touch, now_unix_seconds, half_life_days))
            .unwrap_or(1.0);
        weights.push(p.response_weight() * recency);
    }

    ProvenanceWeighting {
        provenance,
        weights,
        excluded_untouched,
        unknown_provenance,
        excluded_adaptive_profile,
        excluded_bridge_applied,
        preset_bulk_groups: bulk_groups.len() as u32,
    }
}

pub fn is_response_sample(sample: &TrainingSample) -> bool {
    match &sample.provenance {
        None => sample.sample_weight > 0.0,
        Some(EditProvenance::Unknown) | Some(EditProvenance::Adjusted { .. }) => {
            sample.sample_weight > 0.0
        }
        Some(EditProvenance::Untouched)
        | Some(EditProvenance::AdaptiveProfile)
        | Some(EditProvenance::BridgeApplied)
        | Some(EditProvenance::PresetBulk { .. }) => false,
    }
}

/// Drops samples with no response signal before `train_adaptive_model`.
/// Samples without provenance metadata pass when their weight is positive.
pub fn filter_samples_by_provenance(samples: &[TrainingSample]) -> Vec<TrainingSample> {
    samples
        .iter()
        .filter(|sample| is_response_sample(sample))
        .cloned()
        .collect()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "provenance_tests.rs"]
mod tests;
