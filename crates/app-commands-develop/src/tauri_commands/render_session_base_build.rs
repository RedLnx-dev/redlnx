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

use super::base_selection::{BasePlan, BaseWork, admit, select_base_plan};
use super::checkpoints::{
    BASE_DERIVED_NEW, BASE_PREBUILT, BASE_REBUILD, CachedTonescale, CheckpointContext,
    commit_built_base,
};
use super::frame::FrameRequest;
use super::interaction::BaseBuild;
use super::{base_selection, prebuild};
use redlnx_engine::render_session::{BackendTimings, RenderKind, RenderOutput};
use redlnx_render::{
    prepare_fast_preview_base_adjusted_cancellable,
    prepare_preview_base_adjusted_with_denoise_cancellable,
};
use std::sync::Arc;

pub(super) struct PreparedBase {
    pub(super) base: Arc<redlnx_render::PreviewBase>,
    pub(super) max_dim: u32,
    pub(super) denoise_strength: f32,
    pub(super) base_context: CheckpointContext,
    pub(super) budget_warning: Option<String>,
    pub(super) early_reference: Option<CachedTonescale>,
    #[cfg(feature = "gpu")]
    pub(super) early_dehaze_ambient: Option<redlnx_render::operators::basic::dehaze::DehazeAmbient>,
    #[cfg(not(feature = "gpu"))]
    pub(super) early_dehaze_ambient: (),
    pub(super) ts_hash: u64,
    pub(super) base_tier: &'static str,
    pub(super) base_prep_us: u128,
    pub(super) denoise_unavailable: bool,
    pub(super) fresh_collateral:
        Option<Arc<redlnx_render::denoise_plane::PendingDenoiseCollateral>>,
    _memory: redlnx_common::resource_budget::Permit,
}

pub(super) fn prepare_base(
    request: &FrameRequest<'_>,
    edit_context: CheckpointContext,
    denoise_placement: &Option<redlnx_catalog::CollateralPlacement>,
    timings: &mut BackendTimings,
) -> Result<RenderOutput<PreparedBase>, String> {
    let plan = match select_base_plan(request, edit_context, denoise_placement, timings)? {
        RenderOutput::Frame(plan) => plan,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
    };
    let memory = match admit(request, &plan)? {
        RenderOutput::Frame(memory) => memory,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
    };
    let BasePlan {
        max_dim,
        denoise_strength,
        base_work,
        base_context,
        budget_warning,
        early_reference,
        early_dehaze_ambient,
        prebuild_held,
    } = plan;
    let FrameRequest {
        state,
        cancel,
        adjustments,
        ..
    } = *request;
    let provisional = request.provisional();
    let ts_hash = redlnx_render::param_hash::tonescale_checkpoint_params_hash(adjustments);
    // Shader/readback, ONNX, gain and collateral I/O run without the
    // manual-edit mutex. The completed base is committed through the
    // source/session/baked-state gate; only frame delivery needs the generation.
    let (base, base_tier, base_prep_us, denoise_unavailable, fresh_collateral) = match base_work {
        BaseWork::Ready(base, tier, micros) => (base, tier, micros, false, None),
        BaseWork::Derive(source) => {
            let Some((base, base_prep_us)) =
                base_selection::derive(state, source, max_dim, base_context, cancel, timings)?
            else {
                return Ok(RenderOutput::Superseded);
            };
            let tier = if provisional {
                "provisional-reference-derived"
            } else {
                BASE_DERIVED_NEW
            };
            (base, tier, base_prep_us, false, None)
        }
        BaseWork::Build(build) => match build_pixels(
            request,
            build,
            max_dim,
            denoise_strength,
            ts_hash,
            prebuild_held,
            timings,
        )? {
            RenderOutput::Frame(pixels) => pixels,
            RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
            RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
        },
        BaseWork::Prebuilt(prebuilt) => {
            let prebuild::Prebuilt { build, base, .. } = *prebuilt;
            if !commit_built_base(state, &build, &base, max_dim, ts_hash, cancel, timings)? {
                return Ok(RenderOutput::Superseded);
            }
            (base, BASE_PREBUILT, 0, false, None)
        }
    };

    Ok(RenderOutput::Frame(PreparedBase {
        base,
        max_dim,
        denoise_strength,
        base_context,
        budget_warning,
        early_reference,
        early_dehaze_ambient,
        ts_hash,
        base_tier,
        base_prep_us,
        denoise_unavailable,
        fresh_collateral,
        _memory: memory,
    }))
}

type BasePixels = (
    Arc<redlnx_render::PreviewBase>,
    &'static str,
    u128,
    bool,
    Option<Arc<redlnx_render::denoise_plane::PendingDenoiseCollateral>>,
);

fn build_pixels(
    request: &FrameRequest<'_>,
    build: Box<BaseBuild>,
    max_dim: u32,
    denoise_strength: f32,
    ts_hash: u64,
    prebuild_held: Option<redlnx_common::resource_budget::Permit>,
    timings: &mut BackendTimings,
) -> Result<RenderOutput<BasePixels>, String> {
    let state = request.state;
    let edit = request.edit;
    let cancel = request.cancel;
    let provisional = request.provisional();
    let started = std::time::Instant::now();
    // A prebuild stops at any input and for an interactive device waiter.
    let should_abort = || {
        cancel.is_closed()
            || (cancel.is_stale()
                && (provisional
                    || edit.prebuild_base
                    || edit.prebuild_warm
                    || !build.still_needed(state, false)))
            || ((edit.prebuild_base || edit.prebuild_warm)
                && redlnx_app::governor::governor()
                    .status()
                    .interactive_waiting
                    > 0)
    };
    let denoise_should_abort =
        || cancel.is_closed() || (cancel.is_stale() && !build.still_needed(state, true));
    let mut denoise_unavailable = false;
    let prepared = if provisional {
        prepare_fast_preview_base_adjusted_cancellable(
            build.frame.as_ref(),
            &build.ctx,
            &edit.adjustments,
            &should_abort,
        )
    } else {
        prepare_preview_base_adjusted_with_denoise_cancellable(
            build.frame.as_ref(),
            &build.ctx,
            &edit.adjustments,
            denoise_strength,
            match cancel.kind() {
                RenderKind::Provisional => unreachable!(),
                RenderKind::Interactive | RenderKind::Reference => {
                    redlnx_render::operators::ai_denoise_bayer::BayerExecutionMode::ReuseOnly
                }
                RenderKind::Full | RenderKind::DenoisePlane => {
                    redlnx_render::operators::ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse
                }
            },
            &should_abort,
            &denoise_should_abort,
        )
    };
    let base = match prepared {
        Ok(None) => return Ok(RenderOutput::Superseded),
        Ok(Some(base)) => base,
        Err(redlnx_render::RenderError::AiDenoise(error)) if denoise_strength > 0.0 => {
            denoise_unavailable = true;
            tracing::error!(
                target: "redlnx_app::render_session",
                %error,
                "AI denoise failed; continuing the interactive frame without denoise"
            );
            match prepare_preview_base_adjusted_with_denoise_cancellable(
                build.frame.as_ref(),
                &build.ctx,
                &edit.adjustments,
                0.0,
                redlnx_render::operators::ai_denoise_bayer::BayerExecutionMode::ReuseOnly,
                &should_abort,
                &should_abort,
            )
            .map_err(|fallback| format!("preview base prep failed: {fallback}"))?
            {
                Some(base) => base,
                None => return Ok(RenderOutput::Superseded),
            }
        }
        Err(error) => return Err(format!("preview base prep failed: {error}")),
    };
    if should_abort() {
        return Ok(RenderOutput::Superseded);
    }
    // Take the fresh plane off the base so cached and derived copies carry
    // nothing pending and a cache hit never reschedules a persisted plane. A
    // refine persists it now: waiting for a delivered frame would lose it when
    // the photo changes or the frame is superseded first.
    let mut base = base;
    let mut fresh_collateral = base.pending_collateral.take();
    if !provisional && let Some(pending) = fresh_collateral.take() {
        redlnx_app::collateral_jobs::schedule(&pending);
    }
    let base = Arc::new(base);
    if let Some(outcome) = build
        .denoise_plane
        .as_ref()
        .and_then(redlnx_render::denoise_plane::DenoisePlaneStore::outcome)
    {
        tauri::async_runtime::spawn(crate::tauri_commands::denoise_census::record(vec![(
            build.photo_path.display().to_string(),
            outcome,
        )]));
    }
    if let Some(held) = prebuild_held {
        redlnx_common::trace_event!(
            "prebuild",
            "max_dim={} build_us={} held_mb={}",
            max_dim,
            started.elapsed().as_micros() as u64,
            held.bytes() >> 20
        );
        prebuild::keep(build, max_dim, base, held);
        return Ok(RenderOutput::CompletedWithoutFrame);
    }
    let output = if provisional {
        (
            base,
            "provisional-fast-cold",
            started.elapsed().as_micros(),
            denoise_unavailable,
            fresh_collateral,
        )
    } else {
        if !commit_built_base(state, &build, &base, max_dim, ts_hash, cancel, timings)? {
            return Ok(RenderOutput::Superseded);
        }
        (
            base,
            BASE_REBUILD,
            started.elapsed().as_micros(),
            denoise_unavailable,
            fresh_collateral,
        )
    };
    Ok(RenderOutput::Frame(output))
}
