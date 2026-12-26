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

use super::checkpoints::CheckpointContext;
use super::{
    AppState, DevelopEditState, DevelopFrame, prepare_effective_preview_adjustments, source,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::render_session::{BackendTimings, CancelToken, RenderKind, RenderOutput};

#[derive(Clone, Copy)]
pub(super) struct FrameRequest<'a> {
    pub(super) state: &'a AppState,
    pub(super) edit: &'a DevelopEditState,
    pub(super) cancel: &'a CancelToken,
    pub(super) adjustments: &'a DevelopSettings,
}

impl FrameRequest<'_> {
    pub(super) fn provisional(self) -> bool {
        self.cancel.kind() == RenderKind::Provisional
    }

    pub(super) fn commits_checkpoints(self) -> bool {
        !self.provisional() && !self.edit.baseline_hold
    }

    pub(super) fn should_abort(self) -> bool {
        #[cfg(feature = "gpu")]
        if self.cancel.kind() == RenderKind::Full
            && self
                .state
                .native_preview
                .region_obsolete(self.cancel.generation())
        {
            return true;
        }
        self.cancel.is_stale()
            || ((self.edit.prebuild_base || self.edit.prebuild_warm)
                && redlnx_app::governor::governor()
                    .status()
                    .interactive_waiting
                    > 0)
    }
}

/// The Governor's RenderSession signal for the life of one render: the
/// background budget tightens and speculative work (the neighbour prefetch)
/// waits for it. One render at a time, so a flag, not a count.
struct RenderActivity;

impl RenderActivity {
    fn enter() -> Self {
        redlnx_app::governor::governor().set_render_active(true);
        Self
    }
}

impl Drop for RenderActivity {
    fn drop(&mut self) {
        redlnx_app::governor::governor().set_render_active(false);
    }
}

/// Render one develop frame from a complete edit-state snapshot, on the
/// actor's blocking thread; `cancel.is_stale()` is polled at the pipeline's
/// cache seams. A completed warm and a superseded render both emit nothing,
/// with distinct terminal outcomes.
///
/// Each edit reuses the session's cached `PreviewBase` (~80% of the preview
/// cost) and the three hash-keyed checkpoint slots (economic, spatial,
/// tonescale), so a lever-only drag reruns only the exact tail.
pub(super) fn render_develop_frame(
    state: &AppState,
    edit: &DevelopEditState,
    cancel: &CancelToken,
    timings: &mut BackendTimings,
    look: Option<crate::tauri_commands::mood_look::LoadedLook>,
) -> Result<RenderOutput<DevelopFrame>, String> {
    let _render_activity = RenderActivity::enter();
    let mut source_edit = std::borrow::Cow::Borrowed(edit);
    let provisional = cancel.kind() == RenderKind::Provisional;
    source_edit.to_mut().denoise_strength = edit.adjustments.ai_denoise.render_strength() * 100.0;
    let edit = source_edit.as_ref();
    // The look snapshot is taken before inference admission, so a concurrent
    // load cannot add unbudgeted classification to this render.
    let active_pack =
        crate::tauri_commands::look_packs::snapshot_for_photo(state, &edit.adjustments, true);
    // Resolved before the session lock: reading the settings under it would
    // pair two mutexes for a path string.
    let mut denoise_placement = (!provisional && edit.denoise_strength > 0.0)
        .then(|| state.collateral_placement().ok())
        .flatten();
    let Some(dcp_prepare_us) =
        source::prepare_frame_source(state, &mut source_edit, cancel, &mut denoise_placement)?
    else {
        return Ok(RenderOutput::Superseded);
    };
    let edit = source_edit.as_ref();

    let edit_context = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no photo loaded")?;
        CheckpointContext::from_session(session)
    };
    let (adjustments, camera_look) = prepare_effective_preview_adjustments(
        &edit.adjustments,
        edit.lr_seam_v1,
        edit.crop_canvas(),
    );

    let request = FrameRequest {
        state,
        edit,
        cancel,
        adjustments: &adjustments,
    };
    let mut prepared =
        match super::base_build::prepare_base(&request, edit_context, &denoise_placement, timings)?
        {
            RenderOutput::Frame(base) => base,
            RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
            RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
        };
    let base = &prepared.base;
    // An automatic Upright renders settled from the answer its base keeps, so
    // the transform row stays on the device.
    let settled = redlnx_render::preview::settle_upright(base, &adjustments)
        .map_err(|error| error.to_string())?;
    let adjustments: &DevelopSettings = &settled;
    let request = FrameRequest {
        adjustments,
        ..request
    };
    let max_dim = prepared.max_dim;
    let denoise_strength = prepared.denoise_strength;
    let early_reference = prepared.early_reference.take();
    // Read from the base that served this frame, not the session (a hit and a
    // fresh build differ): the client holds the camera preview on it.
    let nr_pending = denoise_strength > 0.0
        && base.bayer_refine_status
            == redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus::Pending;

    let mut snapshot = match super::snapshot::take_snapshot(&request, &prepared, early_reference)? {
        RenderOutput::Frame(snapshot) => snapshot,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
    };
    timings.base_prepare_us = prepared.base_prep_us + dcp_prepare_us;
    let looks = super::looks::FrameLooks {
        camera_look,
        look,
        active_pack,
    };
    let chain =
        match super::chain::render_chain(&request, &prepared, &mut snapshot, &looks, timings)? {
            RenderOutput::Frame(chain) => chain,
            RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
            RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
        };
    let mut terminal = chain.terminal;
    let frame_region = chain.region;
    let native_route = chain.display.native_route;
    let preview_odt = chain.display.preview_odt;
    let native_density = prepared.max_dim >= snapshot.native_long;
    let should_abort = || request.should_abort();
    // The tail below (looks, classification, encode) has no seam of its own and
    // costs ~1.4 s at a native tier for a frame the emit-gate drops.
    // Ordering: below the cost line, so work already paid stays in `client.log`.
    if should_abort() {
        return Ok(RenderOutput::Superseded);
    }

    let frame_scene = looks.apply(&request, &snapshot, &mut terminal, timings);
    // Ordering: after the scene-key commit, so an abort here costs no reclassify.
    if should_abort() {
        return Ok(RenderOutput::Superseded);
    }

    looks.publish(
        &request,
        &snapshot,
        frame_region,
        frame_scene.as_ref(),
        prepared.ts_hash,
    );

    let (width, height) = terminal.dimensions();
    let scope_readout = terminal.scope_readout(&request, native_route.is_err(), native_density);
    let payload = terminal.into_payload(
        edit,
        adjustments,
        preview_odt,
        frame_region,
        native_route,
        timings,
    )?;
    Ok(RenderOutput::Frame(DevelopFrame {
        payload,
        width,
        height,
        full_res: native_density,
        warning: prepared.budget_warning.take(),
        denoise_unavailable: prepared.denoise_unavailable,
        max_dim,
        region: frame_region,
        pending_collateral: prepared.fresh_collateral.take(),
        scope_readout,
        nr_pending,
        provisional,
        producer_adjustments: (!provisional && !edit.baseline_hold)
            .then(|| edit.adjustments.clone()),
        baseline: edit
            .baseline_hold
            .then(|| edit.baseline_revision.unwrap_or(cancel.edit_id())),
    }))
}
