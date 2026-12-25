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

use super::events::RefineStartPayload;
use super::frame::render_develop_frame;
use super::{
    AppState, DeferredFullRefine, DevelopEditState, DevelopFrame, IDLE_MAX_DIM, MaskProducerStatus,
    VIEWPORT_REFINE_MAX_DIMS, interaction, prebuild,
};
use redlnx_engine::render_session::{
    BackendTimings, CancelToken, REFINE_IDLE_MS, RefineKind, RefinePlan, RenderBackend, RenderKind,
    RenderOutput, SubmissionChange,
};
use tauri::AppHandle;
use tauri::{Emitter, Manager};

/// The engine actor's real backend: the preview render path over the
/// session's cached bases/checkpoints in [`AppState::manual_edit`].
pub struct DevelopBackend {
    pub(super) app: AppHandle,
    pub(super) photo_id: String,
}

impl DevelopBackend {
    fn render_open_photo(
        &self,
        state: &DevelopEditState,
        cancel: &CancelToken,
        timings: &mut BackendTimings,
    ) -> Result<RenderOutput<DevelopFrame>, String> {
        #[cfg(feature = "gpu")]
        let guarded;
        #[cfg(feature = "gpu")]
        let state = if cancel.kind() == RenderKind::Full
            && let Some(request) = state.refine_region
        {
            let region = request.guarded(
                state
                    .refine_max_dim
                    .unwrap_or(request.canvas.0.max(request.canvas.1)),
            );
            if !self.app.state::<AppState>().native_preview.begin_region(
                region,
                cancel.generation(),
                state.baseline_hold,
                &self.photo_id,
            ) {
                return Ok(RenderOutput::Superseded);
            }
            guarded = DevelopEditState {
                refine_region: Some(region),
                ..state.clone()
            };
            &guarded
        } else {
            if cancel.kind() == RenderKind::Full
                && !state.warm_checkpoints
                && !state.prebuild_base
                && !state.prebuild_warm
                && !state.baseline_hold
            {
                self.app
                    .state::<AppState>()
                    .native_preview
                    .begin_whole_frame(cancel.generation(), &self.photo_id);
            }
            state
        };
        // Every quality pass is announced here, where its snapshot is known:
        // the timer-armed refine and the viewport's `refine_current` alike. A
        // pass superseded before it reached the backend is never announced, and
        // a pass asked only by the second window stays off the main footer.
        #[cfg(feature = "gpu")]
        let for_second = state.refine_region.is_some_and(|request| request.second);
        #[cfg(not(feature = "gpu"))]
        let for_second = false;
        if cancel.kind() == RenderKind::Full
            && !state.warm_checkpoints
            && !state.prebuild_base
            && !for_second
        {
            let _ = self.app.emit(
                "render-session://refine-start",
                RefineStartPayload::of(&self.photo_id, cancel.generation(), state),
            );
        }
        let app_state = self.app.state::<AppState>();
        // The prebuild runs only while the device token is free: never beside
        // a mask producer or AI NR, and it takes nothing from the screen.
        if state.prebuild_base || state.prebuild_warm {
            let Some(_quota) = redlnx_app::governor::governor()
                .try_acquire(redlnx_app::governor::JobKind::NativeBase)
            else {
                return Ok(RenderOutput::CompletedWithoutFrame);
            };
            return render_develop_frame(&app_state, state, cancel, timings, None);
        }
        // The baseline is the photo's adjustments alone: no global look on it.
        let look = (!state.baseline_hold)
            .then(|| crate::tauri_commands::mood_look::snapshot(&app_state))
            .flatten();
        if state.baseline_hold
            && state.baseline_revision.is_none()
            && state.refine_region.is_none()
            && let Ok(mut guard) = app_state.manual_edit.0.lock()
            && let Some(session) = guard.as_mut()
        {
            session.compare_baseline = Some((cancel.edit_id(), state.clone()));
        }
        // The open photo's AI NR waits as the user's own turn: a background
        // pass hands the device over at its next unit instead of at its end.
        let kind = ((state.denoise_strength > 0.0 && cancel.kind() != RenderKind::Provisional)
            || look.is_some())
        .then_some(redlnx_app::governor::JobKind::InteractiveInference);
        if let Some(kind) = kind {
            let Some(mut quota) = redlnx_app::governor::governor()
                .acquire_blocking_cancellable(kind, || cancel.is_stale())?
            else {
                return Ok(RenderOutput::Superseded);
            };
            quota.run(|_| render_develop_frame(&app_state, state, cancel, timings, look))
        } else {
            render_develop_frame(&app_state, state, cancel, timings, look)
        }
    }
}

impl RenderBackend for DevelopBackend {
    type State = DevelopEditState;
    type Frame = DevelopFrame;

    fn submission_change(
        &self,
        current: &DevelopEditState,
        next: &DevelopEditState,
    ) -> SubmissionChange {
        interaction::submission_change(current, next)
    }

    fn refine_after_release(
        &self,
        state: &DevelopEditState,
        rendered: &DevelopEditState,
        completed: RenderKind,
    ) -> Option<RefinePlan<DevelopEditState>> {
        interaction::refine_after_release(state, rendered)
            .or_else(|| self.refine_plan(rendered, completed))
    }

    fn render(
        &self,
        state: &DevelopEditState,
        cancel: &CancelToken,
        timings: &mut BackendTimings,
    ) -> Result<RenderOutput<DevelopFrame>, String> {
        prebuild::install(&self.app);
        // The open photo's device stages go ahead of the background ones
        // waiting for device memory. One render is one job: its device stages
        // never wait on the frames it already holds.
        redlnx_common::resource_budget::job(|| {
            redlnx_render::admission_lane::scope(
                redlnx_render::admission_lane::Lane::Foreground,
                || self.render_open_photo(state, cancel, timings),
            )
        })
    }

    /// Adaptive full-res refine (actor-owned pacing): a settled, non-drag
    /// interactive snapshot of a photo larger than the idle preview gets a
    /// deferred full-native pass. No plan while dragging, at full res, or when
    /// the long side fits IDLE_MAX_DIM.
    fn refine_plan(
        &self,
        state: &DevelopEditState,
        completed: RenderKind,
    ) -> Option<RefinePlan<DevelopEditState>> {
        if completed == RenderKind::Provisional {
            let app_state = self.app.state::<AppState>();
            let mut reference = state.clone();
            reference.refine_eligible |=
                presentation_demand(&app_state).is_some_and(|demand| demand > IDLE_MAX_DIM);
            return Some(RefinePlan {
                kind: RefineKind::ReferencePreview,
                delay_ms: 0,
                state: reference,
            });
        }
        let app_state = self.app.state::<AppState>();
        // A baseline refines only the region the viewer shows of it, right
        // after its whole canvas lands.
        if state.baseline_hold {
            return state
                .refine_region
                .is_none()
                .then(|| baseline_region_refine(&app_state, state, state.baseline_revision))
                .flatten()
                .map(|state| RefinePlan {
                    kind: RefineKind::FullResolution,
                    delay_ms: 0,
                    state,
                });
        }
        // Side by side or split, a quality pass of the edit is followed by the
        // same region of the baseline.
        if completed == RenderKind::Full
            && let Some(state) = chained_baseline_region(&app_state)
        {
            return Some(RefinePlan {
                kind: RefineKind::FullResolution,
                delay_ms: 0,
                state,
            });
        }
        // A region was just developed without the tier's canvas checkpoints:
        // build them in the idle window, silently, so the next pans hit them.
        if completed == RenderKind::Full
            && state.refine_region.is_some()
            && let Some(warm) = take_checkpoint_warm(&app_state, state)
        {
            return Some(warm);
        }
        let (native_long, subject_producer_in_flight) = {
            let guard = app_state.manual_edit.0.lock().ok()?;
            let session = guard.as_ref()?;
            let in_flight = session
                .mask_producer_status
                .lock()
                .map(|status| matches!(*status, MaskProducerStatus::InFlight))
                .unwrap_or(false);
            (
                (session.frame.width.max(session.frame.height)) as u32,
                in_flight,
            )
        };
        let needs_bayer_plane = {
            let guard = app_state.manual_edit.0.lock().ok()?;
            let session = guard.as_ref()?;
            bayer_refine_needed(
                state,
                session
                    .preview_base
                    .as_ref()
                    .map(|base| base.bayer_refine_status),
            )
        };
        if needs_bayer_plane {
            return Some(RefinePlan {
                kind: RefineKind::DenoisePlane,
                delay_ms: 0,
                state: state.clone(),
            });
        }
        develop_refine_plan(
            state,
            native_long,
            subject_producer_in_flight,
            presentation_demand(&app_state),
        )
        .map(|mut refine| {
            // An edit made while zoomed refines the rectangle on screen, not the
            // whole native frame: the viewport's question is carried with it.
            #[cfg(feature = "gpu")]
            if refine.state.refine_region.is_none() {
                refine.state.refine_region = app_state.native_preview.viewport_region_request();
            }
            RefinePlan {
                kind: RefineKind::FullResolution,
                delay_ms: refine.delay_ms,
                state: refine.state,
            }
        })
        .or_else(|| {
            second_region_refine(&app_state, state, native_long, subject_producer_in_flight).map(
                |state| RefinePlan {
                    kind: RefineKind::FullResolution,
                    delay_ms: 0,
                    state,
                },
            )
        })
        .or_else(|| native_base_prebuild(&app_state, state, native_long))
    }
}

/// The region the second window shows of the open photo, at the density it
/// needs; `None` when the parked frames already cover it or when the main
/// viewer still has work of its own.
pub(super) fn second_region_refine(
    app_state: &AppState,
    edit: &DevelopEditState,
    native_long: u32,
    subject_producer_in_flight: bool,
) -> Option<DevelopEditState> {
    #[cfg(feature = "gpu")]
    {
        if edit.drag.is_some()
            || edit.crop_tool
            || edit.baseline_hold
            || subject_producer_in_flight
            || native_long <= IDLE_MAX_DIM
        {
            return None;
        }
        let (ask, demand) = app_state.native_preview.second_region_request()?;
        let target = viewport_refine_max_dim(native_long, demand);
        if target <= native_long.min(IDLE_MAX_DIM) {
            return None;
        }
        let mut refined = edit.clone();
        refined.drag = None;
        refined.full_res = target >= native_long;
        refined.full_res_immediate = false;
        refined.refine_max_dim = Some(target);
        refined.refine_region = Some(ask);
        refined.warm_checkpoints = false;
        refined.prebuild_base = false;
        refined.prebuild_warm = false;
        refined.baseline_revision = None;
        Some(refined)
    }
    #[cfg(not(feature = "gpu"))]
    {
        let _ = (app_state, edit, native_long, subject_producer_in_flight);
        None
    }
}

/// A settled view below 1:1 with nothing left to refine: build the native
/// chain, or its base alone, in the rest that follows, silently, so the first
/// 1:1 zoom starts from it. Never with AI NR (the base would run its
/// inference) and only what the quota holds (`render_session_prebuild::wanted`).
pub(super) fn native_base_prebuild(
    app_state: &AppState,
    state: &DevelopEditState,
    native_long: u32,
) -> Option<RefinePlan<DevelopEditState>> {
    if !cfg!(feature = "gpu")
        || state.refine_max_dim.is_some()
        || state.full_res
        || state.drag.is_some()
        || state.crop_tool
        || state.baseline_hold
        || state.denoise_strength > 0.0
        || state.adjustments.ai_denoise.render_strength() > 0.0
        || native_long <= IDLE_MAX_DIM
    {
        return None;
    }
    let mode = {
        let guard = app_state.manual_edit.0.lock().ok()?;
        prebuild::wanted(guard.as_ref()?, native_long)?
    };
    redlnx_common::trace_event!("prebuild", "mode={:?} native_long={}", mode, native_long);
    let mut prebuild = state.clone();
    prebuild.refine_max_dim = Some(native_long);
    prebuild.refine_region = None;
    match mode {
        prebuild::Prebuild::Chain => {
            prebuild.warm_checkpoints = true;
            prebuild.prebuild_warm = true;
        }
        prebuild::Prebuild::Base => prebuild.prebuild_base = true,
    }
    Some(RefinePlan {
        kind: RefineKind::FullResolution,
        delay_ms: prebuild::NATIVE_BASE_IDLE_MS,
        state: prebuild,
    })
}

/// `baseline` refined to the region of it the viewer shows, at the density
/// the view demands; `None` when the parked baseline already covers the view.
/// `revision` names the baseline render the region belongs to when it is not
/// the refine's own edit.
pub(super) fn baseline_region_refine(
    app_state: &AppState,
    baseline: &DevelopEditState,
    revision: Option<u64>,
) -> Option<DevelopEditState> {
    #[cfg(feature = "gpu")]
    {
        let ask = app_state.native_preview.baseline_region_request()?;
        // The baseline's own demand: the edit's may carry a crop it lacks.
        let demand = app_state.native_preview.baseline_presentation_demand()?;
        let native_long = {
            let guard = app_state.manual_edit.0.lock().ok()?;
            let session = guard.as_ref()?;
            session.frame.width.max(session.frame.height) as u32
        };
        let mut refined = baseline.clone();
        let target = viewport_refine_max_dim(native_long, demand);
        refined.drag = None;
        refined.full_res = target >= native_long;
        refined.full_res_immediate = false;
        refined.refine_max_dim = Some(target);
        refined.refine_region = Some(ask);
        refined.warm_checkpoints = false;
        refined.baseline_revision = revision;
        Some(refined)
    }
    #[cfg(not(feature = "gpu"))]
    {
        let _ = (app_state, baseline, revision);
        None
    }
}

/// The region the viewer shows of the newest baseline render, as a refine the
/// edit's own chain runs.
pub(super) fn chained_baseline_region(app_state: &AppState) -> Option<DevelopEditState> {
    let (revision, baseline) = {
        let guard = app_state.manual_edit.0.lock().ok()?;
        guard.as_ref()?.compare_baseline.clone()?
    };
    baseline_region_refine(app_state, &baseline, Some(revision))
}

/// The silent checkpoint warm the session asked for, if it did: the same
/// refined snapshot over the whole canvas, marked to cache and present
/// nothing, after the ordinary idle delay (any input cancels it). A run the
/// device does not hold whole develops in bands, the mask row's statistics
/// measured on the whole frame first.
pub(super) fn take_checkpoint_warm(
    app_state: &AppState,
    state: &DevelopEditState,
) -> Option<RefinePlan<DevelopEditState>> {
    let mut guard = app_state.manual_edit.0.lock().ok()?;
    let session = guard.as_mut()?;
    if !std::mem::take(&mut session.checkpoint_warm_wanted) {
        return None;
    }
    let mut warm = state.clone();
    warm.refine_region = None;
    warm.warm_checkpoints = true;
    Some(RefinePlan {
        kind: RefineKind::FullResolution,
        delay_ms: REFINE_IDLE_MS,
        state: warm,
    })
}

/// Physical pixels the viewer needs on the photo's longest edge. A GPU build
/// knows that an inactive viewer demands zero pixels; builds without the
/// presenter have no viewport fact and keep the pre-viewport policy.
#[cfg(feature = "gpu")]
pub(super) fn presentation_demand(state: &AppState) -> Option<u32> {
    Some(state.native_preview.presentation_demand().unwrap_or(0))
}

#[cfg(not(feature = "gpu"))]
pub(super) const fn presentation_demand(_state: &AppState) -> Option<u32> {
    None
}

/// Whether the interactive tier, `min(native_long, IDLE_MAX_DIM)` physical
/// pixels, already covers the viewer's demand, making a full pass useless.
/// `None` demand means no viewer fact and never refuses the pass.
pub(super) fn interactive_tier_covers_screen(
    presentation_demand: Option<u32>,
    native_long: u32,
) -> bool {
    presentation_demand.is_some_and(|demand| demand <= native_long.min(IDLE_MAX_DIM))
}

/// Choose the smallest whole-frame tier that covers the current physical
/// viewport demand. Native pixels are reserved for demand beyond the largest
/// intermediate tier (normally the actual 1:1 edge).
pub(crate) fn viewport_refine_max_dim(native_long: u32, presentation_demand: u32) -> u32 {
    let idle = native_long.min(IDLE_MAX_DIM);
    let demand = presentation_demand.min(native_long);
    if demand <= idle {
        return idle;
    }
    VIEWPORT_REFINE_MAX_DIMS
        .into_iter()
        .find(|tier| demand <= *tier)
        .map_or(native_long, |tier| tier.min(native_long))
}

pub(super) fn develop_refine_plan(
    state: &DevelopEditState,
    native_long: u32,
    subject_producer_in_flight: bool,
    presentation_demand: Option<u32>,
) -> Option<DeferredFullRefine> {
    if state.full_res
        || state.refine_max_dim.is_some()
        || !state.refine_eligible
        || state.drag.is_some()
        || state.crop_tool
        || state.baseline_hold
        || native_long <= IDLE_MAX_DIM
        || subject_producer_in_flight
        || interactive_tier_covers_screen(presentation_demand, native_long)
    {
        return None;
    }
    let mut refined = state.clone();
    let refine_max_dim = presentation_demand.map_or(native_long, |demand| {
        super::viewport_refine_max_dim(native_long, demand)
    });
    refined.full_res = refine_max_dim >= native_long;
    refined.refine_max_dim = Some(refine_max_dim);
    // The explicit zoom's immediate intent is consumed by this arming; the
    // internal target marks this snapshot as already planned, so no further
    // refine can arm from its result.
    let delay_ms = if state.full_res_immediate {
        0
    } else {
        REFINE_IDLE_MS
    };
    refined.full_res_immediate = false;
    Some(DeferredFullRefine {
        state: refined,
        delay_ms,
    })
}

pub(super) fn bayer_refine_needed(
    state: &DevelopEditState,
    status: Option<redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus>,
) -> bool {
    state.denoise_strength > 0.0
        && !state.full_res
        && state.drag.is_none()
        && status == Some(redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus::Pending)
}
