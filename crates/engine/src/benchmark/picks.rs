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

//! Guided-calibration pick schema: rich persistence, never a bare boolean,
//! and an exclusive downstream role assigned before any fit.
//!
//! Schema only: no UI or runtime consumer yet. A pick's meaning is relative to
//! the pool it was chosen from, so the ordered candidate pool is persisted
//! with a canonical hash; a revoked or superseded pick stays on record
//! (append-only).

use serde::{Deserialize, Serialize};

use super::canonical_hash;
use super::dataset::ItemRole;

/// Bump on any change to the pick record's meaning.
pub const PICK_SCHEMA_VERSION: u32 = 1;

/// Typed task semantics: tasks are about the edit, never "best shot" (that
/// measures culling, not post).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickSemantics {
    RepresentativeLook,
    DifferentValidMode,
    BadAccidental,
    HardButCorrect,
    CorrectedFinalEdit,
    HoldoutJudgement,
    NoneOfThese,
}

/// One candidate as shown: content identity + the edit revision on screen.
/// A top-N answer is meaningless without the exact pool it ranked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickCandidate {
    /// Tagged content fingerprint of the RAW (D4), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_fingerprint: Option<String>,
    /// Canonical revision hash of the edit shown (see `dataset::target_revision`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_revision: Option<String>,
    /// Resolution fallback only.
    pub raw_path_hint: String,
}

/// Canonical hash of the ordered candidate pool: position bias is auditable
/// only if the order is on record.
pub fn candidate_pool_hash(pool: &[PickCandidate]) -> String {
    canonical_hash(&pool)
}

/// One persisted guided-calibration answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickRecord {
    pub pick_schema_version: u32,
    pub pick_id: String,
    /// Profile/alter-ego the question calibrated, with its era/version.
    pub profile_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_version: Option<String>,
    /// Stable id of the question template (copy + semantics).
    pub prompt_id: String,
    pub semantics: PickSemantics,
    /// The ordered pool as shown, and its canonical hash.
    pub candidate_pool: Vec<PickCandidate>,
    pub candidate_pool_hash: String,
    /// 0-based rank of the chosen candidate; `None` = none-of-these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_rank: Option<u32>,
    /// Shoot/event and burst the chosen photo belongs to (independence caps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burst_id: Option<String>,
    /// Model version that generated the question (anti-leakage bookkeeping).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    /// EXCLUSIVE downstream role, assigned before any fit (rule 5).
    pub downstream_role: ItemRole,
    pub created_at: String,
    /// Revocation/supersession keep the record; consumers must honor them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
}

impl PickRecord {
    pub fn check_version(&self) -> Result<(), String> {
        if self.pick_schema_version != PICK_SCHEMA_VERSION {
            return Err(format!(
                "pick schema version {} unsupported (expected {})",
                self.pick_schema_version, PICK_SCHEMA_VERSION
            ));
        }
        Ok(())
    }
}
