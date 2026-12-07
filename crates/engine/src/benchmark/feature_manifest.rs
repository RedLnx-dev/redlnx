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

//! Feature/model manifest + evaluation comparability.
//!
//! A frozen dataset is only half of a benchmark's identity: the other half is
//! the feature/model stack that turned its photos into rows. This manifest
//! pins that stack — feature schema id, named column order, extractor and
//! decoder versions, the content hashes of the active ONNX models, the
//! evaluator, and the executable parity check. An evaluation run registers
//! both manifests; runs whose stacks differ are declared not comparable.

use serde::{Deserialize, Serialize};

use super::canonical_hash;
use crate::adaptive_model::schema;

/// Bump on any change to the manifest's meaning.
pub const FEATURE_MANIFEST_VERSION: u32 = 1;

/// A model/binary pinned by content, not by path (paths are hints).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub path_hint: String,
    /// Tagged content fingerprint of the file bytes (D4).
    pub fingerprint: String,
}

/// The frozen identity of the feature/model stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureModelManifest {
    pub manifest_version: u32,
    /// `ADAPTIVE_FEATURE_SCHEMA_VERSION` of the vector this stack emits.
    pub feature_schema_id: u32,
    /// Named column order of the CONST schema (base + camera context +
    /// exposure, no axis block).
    pub const_columns: Vec<String>,
    /// Marker describing the data-driven block appended after the const
    /// prefix (one column per (axis, value) the scene model emits).
    pub axis_block: String,
    /// Extractor identity (`feature_cache::EXTRACTOR_VERSION`).
    pub extractor_version: String,
    /// Cached-payload schema (`feature_cache::CACHE_SCHEMA_VERSION`).
    pub cache_schema_version: u32,
    /// RAW decoder identity (crate + version; the tree sha pins the rest).
    pub decoder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_model: Option<ModelRef>,
    /// The bench/evaluator binary the run used, content-pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluator: Option<ModelRef>,
    /// Pointer to the EXECUTABLE training/inference parity check.
    pub parity_check: String,
    /// Git tree the stack was built from, when the freezer knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_sha: Option<String>,
    pub created_at: String,
}

impl FeatureModelManifest {
    /// The stack's identity: tagged BLAKE3 of the canonical serialization.
    pub fn manifest_hash(&self) -> String {
        canonical_hash(self)
    }

    pub fn check_version(&self) -> Result<(), String> {
        if self.manifest_version != FEATURE_MANIFEST_VERSION {
            return Err(format!(
                "feature manifest version {} unsupported (expected {})",
                self.manifest_version, FEATURE_MANIFEST_VERSION
            ));
        }
        Ok(())
    }
}

/// Named column order of the CONST feature schema, straight from the single
/// registry the trainer and inference share (`adaptive_model::schema`). The
/// data-driven `axis:*` block is described by `axis_block`, not enumerated.
pub fn const_feature_columns() -> Vec<String> {
    schema::assembled_feature_names()
}

/// One registered evaluation: which frozen dataset was scored by which
/// frozen stack. This is the record that makes results comparable-or-not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationRecord {
    pub dataset_benchmark_id: String,
    pub dataset_manifest_hash: String,
    pub feature_manifest_hash: String,
    pub evaluated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results_path_hint: Option<String>,
}

/// Verdict on whether two evaluation records measure the same thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparability {
    Comparable,
    DatasetChanged { left: String, right: String },
    FeatureStackChanged { left: String, right: String },
}

impl std::fmt::Display for Comparability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Comparability::Comparable => write!(f, "COMPARABLE: same dataset, same stack"),
            Comparability::DatasetChanged { left, right } => write!(
                f,
                "NOT COMPARABLE: dataset manifest changed ({left} vs {right}) — different benchmark"
            ),
            Comparability::FeatureStackChanged { left, right } => write!(
                f,
                "NOT COMPARABLE: feature/model stack changed ({left} vs {right}) — immutable dataset scored by a different extractor is a different experiment"
            ),
        }
    }
}

/// Compare two evaluation records. Dataset drift dominates (a different
/// dataset is a different benchmark regardless of the stack); a same-dataset
/// stack change is the "immutable dataset + changed extractor" case the
/// report must call out.
pub fn comparability(a: &EvaluationRecord, b: &EvaluationRecord) -> Comparability {
    if a.dataset_manifest_hash != b.dataset_manifest_hash {
        return Comparability::DatasetChanged {
            left: a.dataset_manifest_hash.clone(),
            right: b.dataset_manifest_hash.clone(),
        };
    }
    if a.feature_manifest_hash != b.feature_manifest_hash {
        return Comparability::FeatureStackChanged {
            left: a.feature_manifest_hash.clone(),
            right: b.feature_manifest_hash.clone(),
        };
    }
    Comparability::Comparable
}
