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

//! The single entry point of apply-by-pack: `plan → numbers → commit →
//! resume → rollback`, with the value types re-exported below. Consumers
//! import this module only. The functions are thin wrappers over
//! `batch_plan` and `batch_commit`; they add only the boundary stamps
//! (commit stamp, rollback timestamp), which never enter the plan.

use std::path::Path;

use redlnx_common::StyleProfile;
use serde::{Deserialize, Serialize};

pub use crate::batch_commit::{
    BatchJournal, BatchReport, CommitStamp, JournalError, ResumeReport, RollbackReport,
    commit_batch, commit_batch_watched, resume_batch, rollback_batch,
};
pub use crate::batch_plan::{
    BatchPlan, PlanPhase, PlanPhotoId, PlanPhotoInput, PlanSource, PlanWatch, plan_batch,
    plan_batch_with_uniform,
};
pub use crate::lr_seam::SeamVersion;

use crate::ProcessingPipeline;

/// The three transparency numbers, always shown to the user. Plan-wide here;
/// the per-group trio travels in every [`crate::batch_plan::PlanGroup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeNumbers {
    pub applied: usize,
    pub prior: usize,
    pub abstained: usize,
    /// Hand-edited photos of this job the verdicts followed: what the batch
    /// had to go on, not what it decided.
    pub work_anchors: u32,
}

/// Build the plan for a selection. Writes nothing to the library.
/// `context` holds other photos of the selection's job, read and never
/// planned; `uniform_set` levels each event group by set-match before the
/// style; `None` when `watch` cancels. [`plan_batch_with_uniform`] also
/// hands back the features the plan read.
pub fn plan(
    pipeline: &ProcessingPipeline,
    pack: &StyleProfile,
    photos: &[PlanPhotoInput],
    context: &[PlanPhotoInput],
    uniform_set: bool,
    watch: Option<&PlanWatch<'_>>,
) -> Option<BatchPlan> {
    plan_batch_with_uniform(pipeline, pack, photos, context, uniform_set, watch)
        .map(|(plan, _)| plan)
}

/// The plan-wide transparency trio.
pub fn numbers(plan: &BatchPlan) -> BridgeNumbers {
    let (applied, prior, abstained) = plan.decision_counts();
    BridgeNumbers {
        applied,
        prior,
        abstained,
        work_anchors: plan.work_anchors,
    }
}

/// Apply the plan; the only writer. The commit stamp (batch id + wall-clock)
/// is minted here, never in the plan. `on_photo` hears each photo once done.
pub fn commit(
    plan: &BatchPlan,
    journal: &mut dyn BatchJournal,
    on_photo: &mut dyn FnMut(&Path),
) -> BatchReport {
    commit_batch_watched(plan, journal, &CommitStamp::generate(), on_photo)
}

/// Converge a crashed batch (§7).
pub fn resume(
    journal: &mut dyn BatchJournal,
    batch_id: &str,
) -> Result<ResumeReport, JournalError> {
    resume_batch(journal, batch_id)
}

/// Roll a batch back, whole or only `subset`. The rollback timestamp is
/// minted here, like the commit stamp.
pub fn rollback(
    journal: &mut dyn BatchJournal,
    batch_id: &str,
    subset: Option<&[PlanPhotoId]>,
) -> Result<RollbackReport, JournalError> {
    rollback_batch(journal, batch_id, subset, &chrono::Utc::now().to_rfc3339())
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build features field-by-field
#[path = "bridge_tests.rs"]
mod tests;
