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

use super::base_build::PreparedBase;
use super::checkpoints::{
    TonescaleCacheIdentity, cache_completed_tonescale_checkpoint, cache_native_detail_capture,
};
use super::events::record_edit_cost_context;
use super::frame::FrameRequest;
use super::looks::FrameLooks;
#[cfg(feature = "gpu")]
use super::looks::preview_post_luts;
use super::snapshot::CheckpointSnapshot;
use super::timing::ElapsedTimer;
#[cfg(not(feature = "gpu"))]
use super::timing::TransferTrace;
use super::{DevelopedTerminal, PreviewRegion, refine_for_viewport_demand};
use crate::tauri_commands::develop_frame_payload::RoutingReason;
use redlnx_engine::render_session::{BackendTimings, RenderOutput};
use redlnx_render::preview::PreviewCheckpoint;
use std::sync::Arc;

pub(super) struct DisplayPlan {
    pub(super) native_route: Result<(), RoutingReason>,
    pub(super) preview_odt: redlnx_render::color::OutputProfile,
    #[cfg(feature = "gpu")]
    pub(super) resident_post_luts: Option<Option<Vec<redlnx_render::PostLut>>>,
}

pub(super) struct ChainContext<'a> {
    pub(super) request: FrameRequest<'a>,
    pub(super) prepared: &'a PreparedBase,
    pub(super) snapshot: &'a CheckpointSnapshot,
    pub(super) display: &'a DisplayPlan,
    #[cfg(feature = "gpu")]
    pub(super) spatial_dehaze_ambient:
        Option<redlnx_render::operators::basic::dehaze::DehazeAmbient>,
}

pub(super) struct ChainTrace {
    pub(super) ck_tier: &'static str,
    pub(super) checkpoint_source: &'static str,
    pub(super) host_upload: u8,
    pub(super) device_copy_us: u128,
    pub(super) sharpening: &'static str,
    pub(super) frame_region: Option<PreviewRegion>,
}

pub(super) struct ChainTimings<'a> {
    pub(super) operator_timings: &'a mut Vec<(&'static str, u128)>,
    pub(super) checkpoint_clone_us: &'a mut u128,
}

pub(super) struct ChainFrame {
    pub(super) terminal: DevelopedTerminal,
    pub(super) region: Option<PreviewRegion>,
    pub(super) display: DisplayPlan,
}

pub(super) fn render_chain(
    request: &FrameRequest<'_>,
    prepared: &PreparedBase,
    snapshot: &mut CheckpointSnapshot,
    looks: &FrameLooks,
    timings: &mut BackendTimings,
) -> Result<RenderOutput<ChainFrame>, String> {
    let FrameRequest {
        state,
        cancel,
        adjustments,
        ..
    } = *request;
    let max_dim = prepared.max_dim;
    let ts_hash = prepared.ts_hash;
    let base_prep_us = prepared.base_prep_us;
    let base_tier = prepared.base_tier;
    let early_dehaze_ambient = prepared.early_dehaze_ambient;
    let cached_checkpoint = snapshot.cached_checkpoint.take();
    let cached_economic = snapshot.cached_economic.take();
    let cached_tonescale = snapshot.cached_tonescale.take();
    let sharpening_native = &snapshot.sharpening_native;
    let native_long = snapshot.native_long;
    let checkpoint_context = snapshot.checkpoint_context;
    let ck_hash = snapshot.ck_hash;
    let econ_hash = snapshot.econ_hash;
    let sharpening_source_hash = snapshot.sharpening_source_hash;
    let sharpening_params = &snapshot.sharpening_params;
    timings.base = base_tier;
    timings.max_dim = max_dim;
    redlnx_common::trace_event!(
        "base",
        "generation={} source={base_tier} ms={:.1} max_dim={max_dim}",
        cancel.generation(),
        base_prep_us as f64 / 1e3
    );

    let cached_scene = &snapshot.cached_scene;
    // 2. Render the develop chain (tone-mapped output), hashed on the
    //    effective adjustments the chain consumes. Four tiers: a tonescale hit
    //    runs only the exact tail (a lever drag); otherwise the spatial path
    //    (full, economic or miss) produces the spatial checkpoint, the
    //    tonescale checkpoint is derived and handed back for the slot, and the
    //    exact tail runs. Every checkpoint is bit-identical to the full render.
    let native_density = max_dim >= native_long;
    let t_render = std::time::Instant::now();
    // Per-operator sink for the `edit-cost` line, with the export breakdown's
    // `timed!` rows so interactive and export costs compare directly. Seeded
    // with the base tier's own cost (0 on a hit).
    timings.operator_timings.reserve(48);
    if base_prep_us > 0 {
        timings
            .operator_timings
            .push(("preview_base", base_prep_us));
    }
    let expected_tonescale = TonescaleCacheIdentity {
        params_hash: ts_hash,
        max_dim,
        context: checkpoint_context,
    };
    let cached_ts_image = cached_tonescale
        .filter(|cached| cached.matches(expected_tonescale) && cached.checkpoint.is_available())
        .filter(|_| {
            sharpening_params.amount <= 0.0
                || !native_density
                || sharpening_native.has_source(sharpening_source_hash)
        });
    // The haze ambient the tier's spatial checkpoint measured, whatever edit it
    // was cut for: a region of an edit with the same dehaze input takes it. A
    // tier never developed whole takes the lower tier's, as the display
    // analysis does: the region then approximates the crop of the full frame.
    #[cfg(feature = "gpu")]
    let spatial_dehaze_ambient = cached_checkpoint
        .as_ref()
        .and_then(|(_, checkpoint)| {
            checkpoint.dehaze_ambient_for(redlnx_render::param_hash::dehaze_input_params_hash(
                adjustments,
            ))
        })
        .or(early_dehaze_ambient);
    #[cfg(not(feature = "gpu"))]
    let () = early_dehaze_ambient;
    let cached_ck_image = cached_checkpoint.and_then(|(h, img)| (h == ck_hash).then_some(img));
    let cached_econ_image = cached_economic.and_then(|(h, img)| (h == econ_hash).then_some(img));
    let display = DisplayPlan::resolve(request, looks, cached_scene.as_ref());
    let native_route = display.native_route;
    // Which boundaries this render's chain crossed, and with how many bytes:
    // the develop chain owns the render device while it runs.
    #[cfg(feature = "gpu")]
    let transfers_before = redlnx_render::gpu::spatial::transfer_snapshot();
    let context = ChainContext {
        request: *request,
        prepared,
        snapshot,
        display: &display,
        #[cfg(feature = "gpu")]
        spatial_dehaze_ambient,
    };
    let mut trace = ChainTrace {
        ck_tier: "unknown",
        checkpoint_source: "host",
        host_upload: 0,
        device_copy_us: 0,
        sharpening: "standard",
        frame_region: None,
    };
    let chain_timer = ElapsedTimer::start(&mut timings.develop_chain_us);
    let mut chain_timings = ChainTimings {
        operator_timings: &mut timings.operator_timings,
        checkpoint_clone_us: &mut timings.checkpoint_clone_us,
    };
    let terminal = match cached_ts_image {
        Some(ts) => super::display::render_cached(&context, ts, &mut trace, &mut chain_timings)?,
        None => render_fresh(
            &context,
            cached_ck_image,
            cached_econ_image,
            &mut trace,
            &mut chain_timings,
        )?,
    };
    drop(chain_timer);
    let terminal = match terminal {
        RenderOutput::Frame(terminal) => terminal,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => {
            timings.cut = trace.ck_tier;
            record_edit_cost_context(state, adjustments, cancel, timings);
            log_warm(&context, &trace, timings);
            return Ok(RenderOutput::CompletedWithoutFrame);
        }
    };
    // The render cost of this frame: the chain only. The client's crossfade
    // runs after the event and stays out of this and of the cost line's `dt_ms`.
    let render_ms = t_render.elapsed().as_millis() as u64;
    #[cfg(feature = "gpu")]
    if native_route.is_ok() && matches!(&terminal, DevelopedTerminal::Host(_)) {
        trace.host_upload = 1;
    }
    #[cfg(feature = "gpu")]
    let transfers = redlnx_render::gpu::spatial::transfer_snapshot().since(&transfers_before);
    #[cfg(not(feature = "gpu"))]
    let transfers = TransferTrace::default();
    redlnx_common::trace_event!(
        "preview_chain",
        "generation={} checkpoint={} source={} host_upload={} device_copy_us={} render_ms={} max_dim={} h2d_count={} h2d_bytes={} d2h_count={} d2h_bytes={} d2d_count={} d2d_bytes={}",
        cancel.generation(),
        trace.ck_tier,
        trace.checkpoint_source,
        trace.host_upload,
        trace.device_copy_us,
        render_ms,
        max_dim,
        transfers.host_to_device.count,
        transfers.host_to_device.bytes,
        transfers.device_to_host.count,
        transfers.device_to_host.bytes,
        transfers.device_to_device.count,
        transfers.device_to_device.bytes
    );
    timings.cut = trace.ck_tier;
    record_edit_cost_context(state, adjustments, cancel, timings);

    Ok(RenderOutput::Frame(ChainFrame {
        terminal,
        region: trace.frame_region,
        display,
    }))
}

fn log_warm(context: &ChainContext<'_>, trace: &ChainTrace, timings: &BackendTimings) {
    let FrameRequest {
        state,
        edit,
        cancel,
        adjustments,
    } = context.request;
    let max_dim = context.prepared.max_dim;
    let sharpening_native = &context.snapshot.sharpening_native;
    let sharpening_source_hash = context.snapshot.sharpening_source_hash;
    redlnx_common::trace_event!(
        "preview_chain",
        "generation={} checkpoint={} max_dim={} develop_chain_us={} sharpening={} capture_live={}",
        cancel.generation(),
        trace.ck_tier,
        max_dim,
        timings.develop_chain_us,
        trace.sharpening,
        sharpening_native.has_source(sharpening_source_hash)
    );
    // The region before this warm rotated skin with a lower tier's
    // medians: the view is refined again from the exact canvas.
    #[cfg(feature = "gpu")]
    if !edit.prebuild_warm && redlnx_render::preview::masks_rotate_skin(adjustments) {
        refine_for_viewport_demand(state);
    }
}

fn render_fresh(
    context: &ChainContext<'_>,
    cached_ck_image: Option<PreviewCheckpoint>,
    cached_econ_image: Option<PreviewCheckpoint>,
    trace: &mut ChainTrace,
    timings: &mut ChainTimings<'_>,
) -> Result<RenderOutput<DevelopedTerminal>, String> {
    let FrameRequest {
        state,
        edit,
        adjustments,
        ..
    } = context.request;
    let provisional = context.request.provisional();
    let commits_checkpoints = context.request.commits_checkpoints();
    let max_dim = context.prepared.max_dim;
    let ts_hash = context.prepared.ts_hash;
    let sharpening_source_hash = context.snapshot.sharpening_source_hash;
    let checkpoint_context = context.snapshot.checkpoint_context;
    let should_abort = || context.request.should_abort();
    let super::prefix::PrefixFrame {
        rendered_tonescale,
        sharpening_route,
        #[cfg(feature = "gpu")]
        prefix_region,
    } = match super::prefix::render_prefix(
        context,
        cached_ck_image,
        cached_econ_image,
        trace,
        timings,
    )? {
        RenderOutput::Frame(prefix) => prefix,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
    };
    #[cfg(feature = "gpu")]
    let (ts, device_twin, local_curves) = rendered_tonescale;
    #[cfg(not(feature = "gpu"))]
    let (ts, local_curves) = rendered_tonescale;
    if let redlnx_render::operators::detail::sharpening_native::NativeDetailRoute::Capture(capture) =
        &sharpening_route
        && !provisional
    {
        cache_native_detail_capture(state, checkpoint_context, sharpening_source_hash, capture);
    }
    if should_abort() {
        return Ok(RenderOutput::Superseded);
    }
    // A silent warm pass: the canvas checkpoints are built and cached
    // for the pans that follow a region developed without them;
    // nothing is developed for the screen.
    if edit.warm_checkpoints {
        trace.sharpening = match &sharpening_route {
            redlnx_render::operators::detail::sharpening_native::NativeDetailRoute::Standard => {
                "standard"
            }
            redlnx_render::operators::detail::sharpening_native::NativeDetailRoute::Capture(_) => {
                "capture"
            }
            redlnx_render::operators::detail::sharpening_native::NativeDetailRoute::Material(_) => {
                "material"
            }
        };
        // The rest also resolves the canvas's display analysis, the one
        // full-canvas cost a region of it otherwise pays first.
        #[cfg(feature = "gpu")]
        let analysis = (edit.prebuild_warm
            && !redlnx_render::preview::display_tail_needs_no_analysis(adjustments))
        .then(|| {
            redlnx_render::pipeline::resolve_region_analysis_on_device(
                &ts,
                device_twin.as_ref(),
                adjustments,
                &should_abort,
            )
        })
        .flatten()
        .map(Arc::new);
        if !provisional {
            cache_completed_tonescale_checkpoint(
                state,
                checkpoint_context,
                max_dim,
                ts_hash,
                ts,
                local_curves,
                #[cfg(feature = "gpu")]
                analysis,
                #[cfg(feature = "gpu")]
                device_twin,
            );
        }
        return Ok(RenderOutput::CompletedWithoutFrame);
    }
    #[cfg(feature = "gpu")]
    let regional = match super::display_region::render_display_region(
        context,
        &ts,
        device_twin.as_ref(),
        local_curves.as_ref(),
        prefix_region,
        trace,
        timings,
    )? {
        RenderOutput::Frame(regional) => regional,
        RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
        RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
    };
    // The analysis a region of this fresh canvas resolved rides into its
    // slot with the checkpoint itself: the slot does not exist yet.
    #[cfg(feature = "gpu")]
    let mut region_analysis = None;
    #[cfg(feature = "gpu")]
    let terminal = if let Some((terminal, provenance, analysis)) = regional {
        region_analysis = analysis;
        trace.checkpoint_source = if prefix_region.is_some() {
            "region-middle"
        } else {
            "region"
        };
        trace.frame_region = Some(provenance);
        terminal
    } else {
        match super::display::render_canvas(
            context,
            &ts,
            local_curves.as_ref(),
            device_twin.as_ref(),
            trace,
            timings,
        )? {
            RenderOutput::Frame(terminal) => terminal,
            RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
            RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
        }
    };
    #[cfg(not(feature = "gpu"))]
    let terminal =
        match super::display::render_canvas(context, &ts, local_curves.as_ref(), trace, timings)? {
            RenderOutput::Frame(terminal) => terminal,
            RenderOutput::Superseded => return Ok(RenderOutput::Superseded),
            RenderOutput::CompletedWithoutFrame => return Ok(RenderOutput::CompletedWithoutFrame),
        };
    // A regional prefix never produced the canvas tonescale checkpoint:
    // caching the region as one would hand the next full-frame pass a
    // crop.
    #[cfg(feature = "gpu")]
    let prefix_region_cached = prefix_region.is_some();
    #[cfg(not(feature = "gpu"))]
    let prefix_region_cached = false;
    if commits_checkpoints && !prefix_region_cached {
        cache_completed_tonescale_checkpoint(
            state,
            checkpoint_context,
            max_dim,
            ts_hash,
            ts,
            local_curves,
            #[cfg(feature = "gpu")]
            region_analysis,
            #[cfg(feature = "gpu")]
            device_twin,
        );
    }
    Ok(RenderOutput::Frame(terminal))
}

#[cfg(feature = "gpu")]
impl ChainTrace {
    pub(super) fn record_resident(
        &mut self,
        resident: &redlnx_render::pipeline::ResidentCheckpointDisplay,
        timings: &mut ChainTimings<'_>,
    ) {
        self.device_copy_us = resident.device_copy_us;
        timings
            .operator_timings
            .push(("device_copy", resident.device_copy_us));
        timings
            .operator_timings
            .push(("display_ops_gpu", resident.display_ops_us));
    }
}

impl DisplayPlan {
    fn resolve(
        request: &FrameRequest<'_>,
        looks: &FrameLooks,
        cached_scene: Option<&(String, Option<String>)>,
    ) -> Self {
        let FrameRequest {
            state,
            edit,
            adjustments,
            ..
        } = *request;
        let camera_look = &looks.camera_look;
        let look = &looks.look;
        let active_pack = &looks.active_pack;
        #[cfg(feature = "gpu")]
        let native_route = state.native_preview.route();
        #[cfg(not(feature = "gpu"))]
        let native_route: Result<(), RoutingReason> = Err(RoutingReason::UnsupportedPlatform);
        #[cfg(feature = "gpu")]
        let session_luts = (native_route.is_ok() || edit.display_cm)
            .then(|| {
                preview_post_luts(
                    camera_look.as_ref(),
                    look.as_ref(),
                    cached_scene,
                    active_pack.as_ref(),
                )
            })
            .flatten();
        // One limit gamut for every arm of this render: the monitor's profile with
        // display CM on, sRGB while the look is unclassified or a LUT is engaged.
        #[cfg(feature = "gpu")]
        let preview_odt = match &session_luts {
            Some(luts) if edit.display_cm => {
                redlnx_render::pipeline::preview_display_target(
                    crate::display_cm::resolve().preview_profile(),
                    adjustments,
                    luts,
                )
                .odt
            }
            _ => redlnx_render::color::OutputProfile::Srgb,
        };
        #[cfg(not(feature = "gpu"))]
        let preview_odt = redlnx_render::color::OutputProfile::Srgb;
        #[cfg(feature = "gpu")]
        let resident_post_luts = native_route.is_ok().then_some(session_luts);
        DisplayPlan {
            native_route,
            preview_odt,
            #[cfg(feature = "gpu")]
            resident_post_luts,
        }
    }
}
