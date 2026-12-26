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

// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;

use redlnx_engine::render_session::{RefineKind, RefinePlan, SubmissionChange};
use redlnx_render::RenderContext;

use super::DevelopEditState;
use crate::state::AppState;
use crate::tauri_commands::base_identity::BakedIdentity;
use crate::tauri_commands::manual_edit::EditSession;

pub(super) fn submission_change(
    current: &DevelopEditState,
    next: &DevelopEditState,
) -> SubmissionChange {
    let released = current.drag.is_some() && next.drag.is_none();
    if current.adjustments != next.adjustments
        || current.look_version != next.look_version
        || current.active_look_pack != next.active_look_pack
        || current.display_cm != next.display_cm
        || current.denoise_strength != next.denoise_strength
        || current.lr_seam_v1 != next.lr_seam_v1
        || current.baseline_hold != next.baseline_hold
        || current.crop_canvas() != next.crop_canvas()
        || (!released && current.full_res != next.full_res)
        || (!released && current.full_res_immediate != next.full_res_immediate)
        || current.refine_eligible != next.refine_eligible
        || current.refine_max_dim != next.refine_max_dim
        || current.refine_region != next.refine_region
        || current.warm_checkpoints != next.warm_checkpoints
        || current.prebuild_base != next.prebuild_base
        || current.prebuild_warm != next.prebuild_warm
        || current.baseline_revision != next.baseline_revision
    {
        return SubmissionChange::Render;
    }
    if current.drag == next.drag {
        SubmissionChange::Unchanged
    } else if released {
        SubmissionChange::Released
    } else {
        SubmissionChange::Render
    }
}

pub(super) fn refine_after_release(
    state: &DevelopEditState,
    rendered: &DevelopEditState,
) -> Option<RefinePlan<DevelopEditState>> {
    // A drag may have used a smaller tier or held the baked denoise
    // strength. Finish it first, then settle through the reference path.
    if rendered.drag.is_some() && state.drag.is_none() {
        Some(RefinePlan {
            kind: RefineKind::ReferencePreview,
            delay_ms: 0,
            state: state.clone(),
        })
    } else {
        None
    }
}

pub(super) struct BaseBuild {
    pub(super) frame: Arc<redlnx_core::RawLinearFrame>,
    pub(super) ctx: RenderContext,
    pub(super) denoise_plane: Option<redlnx_render::denoise_plane::DenoisePlaneStore>,
    pub(super) session_id: u64,
    pub(super) revision: u64,
    pub(super) photo_path: std::path::PathBuf,
    pub(super) baked: BakedIdentity,
    pub(super) denoise_model: redlnx_common::AiDenoiseModel,
}

impl BaseBuild {
    pub(super) fn matches_session(&self, session: &EditSession) -> bool {
        session.session_id == self.session_id
            && session.photo_path == self.photo_path
            && Arc::ptr_eq(&session.frame, &self.frame)
    }

    pub(super) fn still_needed(&self, state: &AppState, denoise_only: bool) -> bool {
        let latest = state
            .last_develop_state
            .lock()
            .ok()
            .and_then(|latest| latest.clone());
        let Some(latest) = latest else {
            return false;
        };
        let Ok(guard) = state.manual_edit.0.lock() else {
            return false;
        };
        let Some(session) = guard.as_ref() else {
            return false;
        };
        if !self.matches_session(session) {
            return false;
        }
        let strength = if latest.drag.as_deref() == Some("ai_denoise_strength") {
            session
                .preview_base
                .as_ref()
                .map_or(0.0, |base| base.denoise_strength)
        } else {
            (latest.denoise_strength / 100.0).clamp(0.0, 1.0)
        };
        let baked = BakedIdentity::resolve(&session.frame, &latest.adjustments, strength);
        if denoise_only {
            latest.adjustments.ai_denoise.model == self.denoise_model
                && (self.denoise_model != redlnx_common::AiDenoiseModel::RawNind
                    || (baked.hl_recon_mode == self.baked.hl_recon_mode
                        && baked.raw_auto_ca == self.baked.raw_auto_ca))
        } else {
            session.checkpoint_context_revision == self.revision && baked == self.baked
        }
    }
}
