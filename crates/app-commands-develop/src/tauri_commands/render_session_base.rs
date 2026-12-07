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

// Shared preview bases and tier selection for the develop session.
// Pixel resizing runs outside the session lock; publication requires current context.
// Provisional frames borrow canonical pixels without changing canonical caches.

#[cfg(feature = "gpu")]
use super::checkpoints::reference_dehaze_ambient;
use super::checkpoints::{
    BASE_DERIVED_HIT, BASE_HIT, CachedTonescale, CheckpointContext, reference_tonescale,
};
use super::frame::FrameRequest;
use super::interaction::BaseBuild;
use super::timing::{ElapsedTimer, timed_clone};
use super::{
    IDLE_MAX_DIM, INTERACTIVE_MAX_DIM, PROVISIONAL_MAX_DIM, bayer_refine_base_reusable, prebuild,
    preview_memory,
};
use crate::tauri_commands::base_identity::BakedIdentity;
use crate::tauri_commands::derived_bases::DerivedBases;
use redlnx_common::resource_budget::need;
use redlnx_engine::render_session::{BackendTimings, RenderKind, RenderOutput};
use redlnx_render::PreviewBase;
use redlnx_render::RenderContext;
use std::sync::Arc;

pub(super) fn provisional_reference(
    reference: Option<&Arc<PreviewBase>>,
    derived: &DerivedBases,
    max_dim: u32,
) -> Option<Arc<PreviewBase>> {
    use redlnx_render::operators::demosaic::DemosaicIntent;
    let reference = reference.filter(|base| base.demosaic_intent == DemosaicIntent::Reference)?;
    let source = derived
        .get(max_dim)
        .filter(|base| base.demosaic_intent == DemosaicIntent::Reference)
        .unwrap_or(reference);
    Some(Arc::clone(source))
}

pub(super) fn downscaled(source: Arc<PreviewBase>, max_dim: u32) -> Arc<PreviewBase> {
    if source.image.width.max(source.image.height) <= max_dim {
        source
    } else {
        Arc::new(source.downscaled_to(max_dim))
    }
}

pub(super) fn derive(
    state: &super::AppState,
    source: Arc<PreviewBase>,
    max_dim: u32,
    context: super::CheckpointContext,
    cancel: &super::CancelToken,
    timings: &mut super::BackendTimings,
) -> Result<Option<(Arc<PreviewBase>, u128)>, String> {
    if cancel.is_stale() {
        return Ok(None);
    }
    let started = std::time::Instant::now();
    let base = downscaled(Arc::clone(&source), max_dim);
    let prepare_us = started.elapsed().as_micros();
    let mut guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let Some(session) = guard.as_mut() else {
        return Ok(None);
    };
    if cancel.is_stale() || !context.is_current(session) {
        return Ok(None);
    }
    if cancel.kind() != super::RenderKind::Provisional {
        // Canonical tiers resize the current main base exactly once. A
        // chained resize has different pixels and cannot occupy this slot.
        if !session
            .preview_base
            .as_ref()
            .is_some_and(|reference| Arc::ptr_eq(reference, &source))
        {
            return Ok(None);
        }
        session.derived_bases.insert(
            max_dim,
            super::timed_clone(&base, &mut timings.derived_clone_us),
        );
        session.enforce_cache_budget();
    }
    Ok(Some((base, prepare_us)))
}

#[cfg(feature = "gpu")]
pub(super) fn resident_drag_tier(
    session: &super::EditSession,
    adjustments: &redlnx_common::DevelopSettings,
    denoise_strength: f32,
) -> Option<u32> {
    let dim = super::IDLE_MAX_DIM;
    let baked = super::BakedIdentity::resolve(&session.frame, adjustments, denoise_strength);
    let reference = session.preview_base.as_ref()?;
    if !baked.matches(reference)
        || reference.demosaic_intent
            != redlnx_render::operators::demosaic::DemosaicIntent::Reference
        || session.current_base_max_dim? < dim
    {
        return None;
    }
    let checkpoint = session.tonescale.get(dim)?;
    (checkpoint.params_hash
        == redlnx_render::param_hash::tonescale_checkpoint_params_hash(adjustments)
        && checkpoint.device_twin.as_ref()?.resident_bytes() > 0)
        .then_some(dim)
}

pub(super) enum BaseWork {
    Ready(Arc<redlnx_render::PreviewBase>, &'static str, u128),
    Derive(Arc<redlnx_render::PreviewBase>),
    Build(Box<BaseBuild>),
    /// The native base the rest before this zoom built: committed as a
    /// fresh build.
    Prebuilt(Box<prebuild::Prebuilt>),
}

pub(super) struct BasePlan {
    pub(super) max_dim: u32,
    pub(super) denoise_strength: f32,
    pub(super) base_work: BaseWork,
    pub(super) base_context: CheckpointContext,
    pub(super) budget_warning: Option<String>,
    pub(super) early_reference: Option<CachedTonescale>,
    #[cfg(feature = "gpu")]
    pub(super) early_dehaze_ambient: Option<redlnx_render::operators::basic::dehaze::DehazeAmbient>,
    #[cfg(not(feature = "gpu"))]
    pub(super) early_dehaze_ambient: (),
    pub(super) prebuild_held: Option<redlnx_common::resource_budget::Permit>,
}

pub(super) fn select_base_plan(
    request: &FrameRequest<'_>,
    edit_context: CheckpointContext,
    denoise_placement: &Option<redlnx_catalog::CollateralPlacement>,
    timings: &mut BackendTimings,
) -> Result<RenderOutput<BasePlan>, String> {
    let FrameRequest {
        state,
        edit,
        cancel,
        adjustments,
    } = *request;
    let provisional = request.provisional();
    let wait_started_at = std::time::Instant::now();
    let mut guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    timings.manual_lock_wait_us = wait_started_at.elapsed().as_micros();
    let _lock_timer = ElapsedTimer::start(&mut timings.manual_lock_held_us);
    let session = guard
        .as_mut()
        .ok_or_else(|| "no photo loaded — open a render session first".to_string())?;
    if cancel.is_stale() || !edit_context.is_current(session) {
        return Ok(RenderOutput::Superseded);
    }

    session.enforce_cache_budget();

    // A denoise drag keeps the last baked strength. Only the release may
    // acquire or release the training-domain Bayer plane.
    let denoise_strength = if provisional {
        0.0
    } else if edit.drag.as_deref() == Some("ai_denoise_strength") {
        session
            .preview_base
            .as_ref()
            .map_or(0.0, |base| base.denoise_strength)
    } else {
        (edit.denoise_strength / 100.0).clamp(0.0, 1.0)
    };
    // Tier policy (internal): drag → the interactive resolutions,
    // quality refine → the viewport-bounded whole-frame target, otherwise
    // the idle preview. Only a target at native_long is truly full-res.
    let native_long = (session.frame.width.max(session.frame.height)) as u32;
    #[cfg_attr(not(feature = "gpu"), allow(unused_mut))]
    let mut max_dim = match cancel.kind() {
        RenderKind::Provisional => PROVISIONAL_MAX_DIM,
        RenderKind::Reference => IDLE_MAX_DIM,
        RenderKind::Full => edit.refine_max_dim.unwrap_or(native_long).min(native_long),
        _ if edit.drag.is_some() => INTERACTIVE_MAX_DIM,
        _ => IDLE_MAX_DIM,
    }
    .max(64);

    // HL recon and AI denoise are baked into the base (pre-colour). A denoise
    // drag keeps the last base: the costly GPU pass runs only on release.
    let baked = BakedIdentity::resolve(&session.frame, &edit.adjustments, denoise_strength);
    // The denoise planes depend on the pre-demosaic state alone, not on the
    // strength that keys the base.
    if !provisional
        && session.preview_base.as_ref().is_some_and(|base| {
            base.hl_recon_mode != baked.hl_recon_mode || base.raw_auto_ca != baked.raw_auto_ca
        })
    {
        session.denoise_planes.clear_classic();
    }
    if !provisional {
        session.denoise_strength = denoise_strength;
    }
    #[cfg(feature = "gpu")]
    if cancel.kind() == RenderKind::Interactive
        && edit.drag.is_some()
        && state.native_preview.route().is_ok()
        && let Some(resident_dim) = resident_drag_tier(session, adjustments, denoise_strength)
    {
        max_dim = resident_dim;
    }

    let requested_dim = max_dim;
    max_dim = session.admitted_render_tier(requested_dim)?;
    if max_dim == native_long {
        prebuild::release_idle_models_for_native(session);
    }
    // A prebuild that would not land a native base it can keep ends here.
    if edit.prebuild_warm && max_dim != native_long {
        redlnx_common::trace_event!(
            "prebuild",
            "max_dim={} native_long={}",
            max_dim,
            native_long
        );
        return Ok(RenderOutput::CompletedWithoutFrame);
    }
    let prebuild_held = edit.prebuild_base.then(|| {
        (max_dim == native_long
            && prebuild::wanted(session, native_long) == Some(prebuild::Prebuild::Base))
        .then(|| prebuild::hold(session))
        .flatten()
    });
    if matches!(prebuild_held, Some(None)) {
        redlnx_common::trace_event!(
            "prebuild",
            "max_dim={} native_long={}",
            max_dim,
            native_long
        );
        return Ok(RenderOutput::CompletedWithoutFrame);
    }
    let prebuild_held = prebuild_held.flatten();
    // A new base clears every tier's tonescale slot but the reference it
    // keeps, which the budget may drop at once: take it first.
    let early_reference = (!provisional)
        .then(|| {
            reference_tonescale(
                session,
                max_dim,
                redlnx_render::param_hash::tonescale_checkpoint_params_hash(adjustments),
            )
        })
        .flatten();
    #[cfg(feature = "gpu")]
    let early_dehaze_ambient = (!provisional)
        .then(|| {
            reference_dehaze_ambient(
                session,
                max_dim,
                redlnx_render::param_hash::dehaze_input_params_hash(adjustments),
            )
        })
        .flatten();
    #[cfg(not(feature = "gpu"))]
    let early_dehaze_ambient = ();
    let budget_warning = (max_dim < requested_dim).then(|| {
        format!("Session RAM budget: requested {requested_dim}px, rendering at {max_dim}px")
    });
    if max_dim < requested_dim
        && session
            .current_base_max_dim
            .is_some_and(|dim| dim > max_dim)
    {
        // The old large base is pinned; deriving from it would retain the
        // allocation that forced this downshift in the first place.
        session.invalidate_checkpoint_context();
        session.preview_base = None;
        session.current_base_max_dim = None;
        session.derived_bases.clear();
        session.checkpoint.clear();
        session.economic.clear();
        session.tonescale.clear();
        session.sharpening_native.clear();
    }

    let base_work = select_work(
        request,
        session,
        max_dim,
        baked,
        denoise_placement,
        &mut timings.base_clone_us,
        &mut timings.derived_clone_us,
    );
    Ok(RenderOutput::Frame(BasePlan {
        max_dim,
        denoise_strength,
        base_work,
        base_context: CheckpointContext::from_session(session),
        budget_warning,
        early_reference,
        early_dehaze_ambient,
        prebuild_held,
    }))
}

pub(super) fn admit(
    request: &FrameRequest<'_>,
    plan: &BasePlan,
) -> Result<RenderOutput<redlnx_common::resource_budget::Permit>, String> {
    let edit = request.edit;
    let cancel = request.cancel;
    let max_dim = plan.max_dim;
    let base_work = &plan.base_work;
    let source = match &base_work {
        BaseWork::Ready(base, _, _) | BaseWork::Derive(base) => {
            (base.image.width as u64, base.image.height as u64)
        }
        BaseWork::Prebuilt(prebuilt) => (
            prebuilt.base.image.width as u64,
            prebuilt.base.image.height as u64,
        ),
        BaseWork::Build(build) => (build.frame.width as u64, build.frame.height as u64),
    };
    let long = source.0.max(source.1).max(1);
    let edge = u64::from(max_dim).min(long);
    let pixels = source
        .0
        .saturating_mul(source.1)
        .saturating_mul(edge)
        .saturating_mul(edge)
        / long.saturating_mul(long);
    // Plan against the selected tier, including reuse of a larger resident
    // drag base. Full-source decode/pre-base work has a separate allowance.
    let mut working_bytes = pixels.saturating_mul(need::WORKING);
    if matches!(base_work, BaseWork::Build(_)) {
        working_bytes = working_bytes.max(
            source
                .0
                .saturating_mul(source.1)
                .saturating_mul(need::DECODE),
        );
    }
    // A new base above the idle tier only raises detail: it starts when the
    // machine's free RAM holds it, and the screen keeps the tier below until
    // then. A prebuild does not wait for it.
    if max_dim > IDLE_MAX_DIM && matches!(base_work, BaseWork::Build(_) | BaseWork::Derive(_)) {
        use redlnx_common::resource_budget::{free_ram_holds, wait_for_free_ram};
        if edit.prebuild_base || edit.prebuild_warm {
            if !free_ram_holds(working_bytes) {
                return Ok(RenderOutput::CompletedWithoutFrame);
            }
        } else if !wait_for_free_ram(working_bytes, || cancel.is_stale()) {
            return Ok(RenderOutput::Superseded);
        }
    }
    let Some(memory) = preview_memory().acquire(working_bytes, || cancel.is_stale()) else {
        return Ok(RenderOutput::Superseded);
    };

    Ok(RenderOutput::Frame(memory))
}

fn select_work(
    request: &FrameRequest<'_>,
    session: &super::EditSession,
    max_dim: u32,
    baked: BakedIdentity,
    denoise_placement: &Option<redlnx_catalog::CollateralPlacement>,
    base_clone_us: &mut u128,
    derived_clone_us: &mut u128,
) -> BaseWork {
    let state = request.state;
    let edit = request.edit;
    let cancel = request.cancel;
    let provisional = request.provisional();
    let baked_matches = |base: &redlnx_render::PreviewBase| {
        baked.matches(base)
            && base.demosaic_intent == redlnx_render::operators::demosaic::DemosaicIntent::Reference
            && bayer_refine_base_reusable(cancel.kind(), base.bayer_refine_status)
    };

    // Cache hit: same max_dim AND a base already exists (same baked state).
    let cache_hit = session
        .current_base_max_dim
        .map(|m| m == max_dim)
        .unwrap_or(false)
        && session.preview_base.as_deref().is_some_and(baked_matches);

    let build_base = |denoise_plane: Option<redlnx_render::denoise_plane::DenoisePlaneStore>| {
        BaseWork::Build(Box::new(BaseBuild {
            frame: session.frame.clone(),
            ctx: RenderContext {
                exif_orientation: session.exif_orientation,
                max_dimension: Some(max_dim),
                denoise: false,
                lens_profile: session.lens_profile,
                denoise_plane: denoise_plane.clone(),
                nr_plan: Some(state.nr_plan()),
                source_path: Some(session.photo_path.clone()),
                nr_model: Some(edit.adjustments.ai_denoise.model),
                ..RenderContext::from_exif(&session.exif)
            },
            denoise_plane,
            session_id: session.session_id,
            revision: session.checkpoint_context_revision,
            photo_path: session.photo_path.clone(),
            baked,
            denoise_model: edit.adjustments.ai_denoise.model,
        }))
    };
    if provisional {
        match provisional_reference(
            session.preview_base.as_ref(),
            &session.derived_bases,
            max_dim,
        ) {
            Some(base) => BaseWork::Derive(base),
            None => build_base(None),
        }
    } else if cache_hit {
        BaseWork::Ready(
            timed_clone(session.preview_base.as_ref().unwrap(), base_clone_us),
            BASE_HIT,
            0,
        )
    } else if let Some(derived) = session
        .derived_bases
        .get(max_dim)
        .filter(|base| baked_matches(base))
    {
        BaseWork::Ready(timed_clone(derived, derived_clone_us), BASE_DERIVED_HIT, 0)
    } else if session
        .current_base_max_dim
        .map(|m| m > max_dim)
        .unwrap_or(false)
        && session.preview_base.as_deref().is_some_and(baked_matches)
    {
        // First visit to a tier below the cached one: downscale the main base
        // instead of preparing a new one; the main base stays, so the release
        // render is a cache hit (admission may drop a larger base under
        // pressure). `downscaled_to`, not a bare resize, so the pipe scale
        // composes to `max_dim / native`: the resolution-aware detail operators
        // need the derived buffer's real pixel density.
        BaseWork::Derive(timed_clone(
            session.preview_base.as_ref().unwrap(),
            base_clone_us,
        ))
    } else if let Some(prebuilt) = prebuild::take(session, max_dim, baked_matches) {
        BaseWork::Prebuilt(Box::new(prebuilt))
    } else {
        let denoise_plane = denoise_placement
            .as_ref()
            .and_then(|placement| {
                redlnx_app::collateral::denoise_plane_store(placement, &session.photo_path)
            })
            .map(|store| store.with_memory_cache(session.denoise_planes.clone()));
        build_base(denoise_plane)
    }
}
