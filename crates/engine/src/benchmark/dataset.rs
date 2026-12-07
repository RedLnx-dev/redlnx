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

//! Dataset manifest: the frozen, content-addressed identity of a benchmark.
//!
//! One manifest per benchmark. Items carry the RAW's content fingerprint
//! (tagged BLAKE3, absent only with a declared reason), the frozen edit
//! revision (canonical hash of the develop target), an assigned immutable
//! event id (never re-derived from folders), a provenance class, a
//! deterministic event-disjoint fold and an exclusive pre-fit role.
//! [`DatasetManifest::manifest_hash`] is the benchmark's identity.

use redlnx_common::DevelopSettings;
use serde::{Deserialize, Serialize};

use super::canonical_hash;
use super::picks::PickRecord;
use crate::adaptive_model::EditProvenance;
use crate::adaptive_model::stable_hash::StableHasher;

/// Bump on any change to the manifest's meaning; readers refuse unknown
/// versions.
pub const DATASET_MANIFEST_VERSION: u32 = 1;

/// Target share of items reserved for the representative holdout (event-level,
/// greedy fill in deterministic hash order).
const HOLDOUT_ITEM_SHARE: f64 = 0.15;
/// Target share of items reserved for calibration, after the holdout fill.
const CALIBRATION_ITEM_SHARE: f64 = 0.15;
/// Fold count of the persisted event-disjoint split (advisory CV structure
/// within a role; the role itself is the hard usage gate).
const SPLIT_FOLDS: u64 = 5;

/// What a benchmark measures — declared at freeze, never inferred later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchmarkTaxonomy {
    /// In-domain evidence: verdicts aggregate into the ordinary gates.
    Representative,
    /// Out-of-distribution for the profile under test: reported as its own
    /// domain, never averaged into representative verdicts.
    Ood,
    /// Failure/recovery stress set: never aggregated into ordinary verdicts.
    Stress,
}

/// Exclusive pre-fit role of an item: a pick/sample never both trains and
/// judges the same artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemRole {
    AnchorTrain,
    Calibration,
    RepresentativeHoldout,
    StressHoldout,
    ReviewOnly,
}

impl ItemRole {
    /// Roles that may adapt a model (fit side of the dual-use audit).
    pub fn is_train_side(self) -> bool {
        matches!(self, ItemRole::AnchorTrain | ItemRole::Calibration)
    }

    /// Roles that may judge a model (holdout side of the dual-use audit).
    pub fn is_holdout_side(self) -> bool {
        matches!(
            self,
            ItemRole::RepresentativeHoldout | ItemRole::StressHoldout
        )
    }
}

/// A benchmark either froze or is registered as lost, with its cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchmarkStatus {
    Frozen,
    NonReconstructible { cause: String },
}

/// The sample dump a manifest was frozen from (path hint + tagged hash of the
/// dump bytes, so the freeze's provenance is checkable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDump {
    pub path_hint: String,
    pub dump_hash: String,
}

/// Immutable event identity: the assigned id plus the source grouping key it
/// was minted from (kept for traceability; the id is what consumers use).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    pub event_id: String,
    pub source_key: String,
    pub item_count: usize,
}

/// One frozen benchmark item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManifestItem {
    pub item_id: String,
    /// Resolution fallback only; identity is the fingerprint.
    pub raw_path_hint: String,
    /// Tagged content fingerprint of the RAW bytes (`blake3:<hex64>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_fingerprint: Option<String>,
    /// Mandatory honesty when the fingerprint is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_absent_reason: Option<String>,
    /// Canonical hash of the frozen develop target (the edit/label revision).
    pub target_revision: String,
    /// Provenance class name (see [`provenance_class`]).
    pub provenance_class: String,
    /// Assigned immutable event id (`ev-NNN`), never folder-derived at runtime.
    pub event_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_time_seconds: Option<i64>,
    /// Deterministic event-disjoint fold (0..SPLIT_FOLDS) for representative
    /// benchmarks; `None` for stress/ood (holdout-only, nothing to fold).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_fold: Option<u32>,
    pub role: ItemRole,
    pub sample_weight: f32,
}

/// The frozen benchmark, serialized as JSON on local disk (it carries user
/// paths, never committed); its canonical hash is the identity in reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetManifest {
    pub manifest_version: u32,
    pub benchmark_id: String,
    pub taxonomy: BenchmarkTaxonomy,
    pub status: BenchmarkStatus,
    /// RFC3339 freeze instant, part of the identity: refreezing makes a new
    /// benchmark.
    pub frozen_at: String,
    /// Human-readable inclusion criteria (what was in scope and why).
    pub inclusion_criteria: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dump: Option<SourceDump>,
    pub events: Vec<EventRecord>,
    pub items: Vec<ManifestItem>,
    /// Typed guided-calibration picks. Frozen manifests carry an empty list:
    /// nothing produces picks yet.
    #[serde(default)]
    pub picks: Vec<PickRecord>,
}

impl DatasetManifest {
    /// The benchmark's identity: tagged BLAKE3 of the canonical serialization.
    pub fn manifest_hash(&self) -> String {
        canonical_hash(self)
    }

    /// Reader-side version gate — refuse rather than mis-read.
    pub fn check_version(&self) -> Result<(), String> {
        if self.manifest_version != DATASET_MANIFEST_VERSION {
            return Err(format!(
                "dataset manifest version {} unsupported (expected {})",
                self.manifest_version, DATASET_MANIFEST_VERSION
            ));
        }
        Ok(())
    }
}

/// Canonical revision hash of the frozen develop target. Field order is
/// neutralized (`serde_json::Value` sorts keys), so the same edit always
/// yields the same revision across releases that don't change the schema.
pub fn target_revision(adjustments: &DevelopSettings) -> String {
    canonical_hash(adjustments)
}

/// Flat provenance class name for the manifest (the audit reasons over
/// classes, not over the enum's payloads).
pub fn provenance_class(provenance: Option<&EditProvenance>) -> String {
    match provenance {
        None => "unrecorded".to_string(),
        Some(EditProvenance::Untouched) => "untouched".to_string(),
        Some(EditProvenance::Unknown) => "unknown".to_string(),
        Some(EditProvenance::AdaptiveProfile) => "adaptive_profile".to_string(),
        Some(EditProvenance::BridgeApplied) => "bridge_applied".to_string(),
        Some(EditProvenance::PresetBulk { .. }) => "preset_bulk".to_string(),
        Some(EditProvenance::Adjusted { delta_from_preset }) => {
            if delta_from_preset.is_some() {
                "adjusted_delta_from_preset".to_string()
            } else {
                "adjusted".to_string()
            }
        }
    }
}

/// One item of a freeze request, built by the caller from `DumpedSample` or
/// another source.
#[derive(Debug, Clone)]
pub struct FreezeItem {
    pub raw_path: String,
    pub content_fingerprint: Option<String>,
    pub fingerprint_absent_reason: Option<String>,
    pub adjustments: DevelopSettings,
    pub provenance: Option<EditProvenance>,
    /// Source grouping key (e.g. the dump's event id). `None` groups under a
    /// synthetic `unassigned` event whose items are demoted to review-only.
    pub source_event_key: Option<String>,
    pub capture_time_seconds: Option<i64>,
    pub sample_weight: f32,
}

/// A freeze request: everything the manifest records about where the items
/// came from and what the benchmark claims to measure.
#[derive(Debug, Clone)]
pub struct FreezeInput {
    pub benchmark_id: String,
    pub taxonomy: BenchmarkTaxonomy,
    pub inclusion_criteria: String,
    pub source_dump: Option<SourceDump>,
    pub items: Vec<FreezeItem>,
}

/// Synthetic event key for items whose source carried no grouping; they can
/// never be leakage-audited, so they are demoted to review-only.
const UNASSIGNED_EVENT_KEY: &str = "unassigned";

/// Cross-release-stable ordering hash for role assignment (FNV-1a via
/// [`StableHasher`]).
fn event_order_hash(benchmark_id: &str, purpose: &str, source_key: &str) -> u64 {
    let mut hasher = StableHasher::new();
    hasher.write_str(benchmark_id);
    hasher.write_str(purpose);
    hasher.write_str(source_key);
    hasher.finish()
}

/// Freeze a dataset manifest from a freeze request.
///
/// Event identity: source keys are collected, sorted, and minted immutable
/// `ev-NNN` ids — the assignment is persisted in the manifest and never
/// re-derived. Roles are event-disjoint and deterministic:
/// - `representative`: events ordered by stable hash, greedily filled to
///   ~15% holdout items, then ~15% calibration items, remainder anchor-train;
/// - `ood` / `stress`: every item is `stress_holdout` (evaluation-only
///   benchmarks never feed a fit, and their verdicts are reported apart).
///
/// `frozen_at` is caller-provided (RFC3339) so a freeze is reproducible
/// byte for byte.
pub fn freeze_dataset_manifest(input: FreezeInput, frozen_at: String) -> DatasetManifest {
    // Mint immutable event ids from the sorted source keys.
    let mut source_keys: Vec<String> = input
        .items
        .iter()
        .map(|item| {
            item.source_event_key
                .clone()
                .unwrap_or_else(|| UNASSIGNED_EVENT_KEY.to_string())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    source_keys.sort();
    let event_id_of = |key: &str| -> String {
        let index = source_keys
            .binary_search_by(|probe| probe.as_str().cmp(key))
            .expect("every item key was collected");
        format!("ev-{:03}", index + 1)
    };

    let mut items_per_key: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for item in &input.items {
        let key = item
            .source_event_key
            .clone()
            .unwrap_or_else(|| UNASSIGNED_EVENT_KEY.to_string());
        *items_per_key.entry(key).or_default() += 1;
    }

    let role_of_key = assign_event_roles(&input, &items_per_key);

    let events: Vec<EventRecord> = source_keys
        .iter()
        .map(|key| EventRecord {
            event_id: event_id_of(key),
            source_key: key.clone(),
            item_count: items_per_key.get(key).copied().unwrap_or(0),
        })
        .collect();

    let items: Vec<ManifestItem> = input
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let key = item
                .source_event_key
                .clone()
                .unwrap_or_else(|| UNASSIGNED_EVENT_KEY.to_string());
            let split_fold = match input.taxonomy {
                BenchmarkTaxonomy::Representative if key != UNASSIGNED_EVENT_KEY => {
                    Some((event_order_hash(&input.benchmark_id, "fold", &key) % SPLIT_FOLDS) as u32)
                }
                _ => None,
            };
            ManifestItem {
                item_id: format!("it-{:04}", index + 1),
                raw_path_hint: item.raw_path.clone(),
                content_fingerprint: item.content_fingerprint.clone(),
                fingerprint_absent_reason: item.fingerprint_absent_reason.clone(),
                target_revision: target_revision(&item.adjustments),
                provenance_class: provenance_class(item.provenance.as_ref()),
                event_id: event_id_of(&key),
                capture_time_seconds: item.capture_time_seconds,
                split_fold,
                role: *role_of_key.get(&key).expect("every key was assigned"),
                sample_weight: item.sample_weight,
            }
        })
        .collect();

    DatasetManifest {
        manifest_version: DATASET_MANIFEST_VERSION,
        benchmark_id: input.benchmark_id,
        taxonomy: input.taxonomy,
        status: BenchmarkStatus::Frozen,
        frozen_at,
        inclusion_criteria: input.inclusion_criteria,
        source_dump: input.source_dump,
        events,
        items,
        picks: Vec::new(),
    }
}

/// Event-level exclusive role assignment (see [`freeze_dataset_manifest`]).
fn assign_event_roles(
    input: &FreezeInput,
    items_per_key: &std::collections::BTreeMap<String, usize>,
) -> std::collections::BTreeMap<String, ItemRole> {
    let mut roles = std::collections::BTreeMap::new();
    match input.taxonomy {
        BenchmarkTaxonomy::Ood | BenchmarkTaxonomy::Stress => {
            for key in items_per_key.keys() {
                let role = if key == UNASSIGNED_EVENT_KEY {
                    ItemRole::ReviewOnly
                } else {
                    ItemRole::StressHoldout
                };
                roles.insert(key.clone(), role);
            }
        }
        BenchmarkTaxonomy::Representative => {
            let assignable: Vec<&String> = items_per_key
                .keys()
                .filter(|key| key.as_str() != UNASSIGNED_EVENT_KEY)
                .collect();
            let total_items: usize = assignable
                .iter()
                .map(|key| items_per_key[key.as_str()])
                .sum();
            let mut ordered: Vec<&String> = assignable.clone();
            ordered.sort_by_key(|key| {
                (
                    event_order_hash(&input.benchmark_id, "role", key),
                    key.as_str().to_string(),
                )
            });
            let holdout_target = (total_items as f64 * HOLDOUT_ITEM_SHARE).ceil() as usize;
            let calibration_target = (total_items as f64 * CALIBRATION_ITEM_SHARE).ceil() as usize;
            let mut holdout_items = 0usize;
            let mut calibration_items = 0usize;
            for key in ordered {
                let count = items_per_key[key.as_str()];
                let role = if holdout_items < holdout_target {
                    holdout_items += count;
                    ItemRole::RepresentativeHoldout
                } else if calibration_items < calibration_target {
                    calibration_items += count;
                    ItemRole::Calibration
                } else {
                    ItemRole::AnchorTrain
                };
                roles.insert(key.clone(), role);
            }
            roles.insert(UNASSIGNED_EVENT_KEY.to_string(), ItemRole::ReviewOnly);
        }
    }
    roles
}

/// Register a benchmark that can no longer be rebuilt: the loss and its cause
/// get an identity of their own.
pub fn non_reconstructible_manifest(
    benchmark_id: String,
    taxonomy: BenchmarkTaxonomy,
    cause: String,
    inclusion_criteria: String,
    frozen_at: String,
) -> DatasetManifest {
    DatasetManifest {
        manifest_version: DATASET_MANIFEST_VERSION,
        benchmark_id,
        taxonomy,
        status: BenchmarkStatus::NonReconstructible { cause },
        frozen_at,
        inclusion_criteria,
        source_dump: None,
        events: Vec::new(),
        items: Vec::new(),
        picks: Vec::new(),
    }
}

#[cfg(test)]
#[path = "dataset_tests.rs"]
mod tests;
