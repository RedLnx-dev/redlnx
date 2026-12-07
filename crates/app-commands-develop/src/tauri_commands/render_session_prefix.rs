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

use super::chain::{ChainContext, ChainTimings, ChainTrace};
#[cfg(feature = "gpu")]
use super::checkpoints::want_checkpoint_warm;
use super::checkpoints::{CheckpointTier, cache_completed_checkpoint, forget_revoked_checkpoints};
use super::frame::FrameRequest;
#[cfg(feature = "gpu")]
use super::region::render_region_from;
use redlnx_engine::render_session::RenderOutput;
use redlnx_render::preview::{CutOutcome, PreviewCheckpoint};

pub(super) struct PrefixFrame {
    pub(super) rendered_tonescale: redlnx_render::preview::TonescaleCheckpointOutput,
    pub(super) sharpening_route:
        redlnx_render::operators::detail::sharpening_native::NativeDetailRoute,
    #[cfg(feature = "gpu")]
    pub(super) prefix_region: Option<super::region::PrefixRegion>,
}

pub(super) fn render_prefix(
    context: &ChainContext<'_>,
    cached_ck_image: Option<PreviewCheckpoint>,
    cached_econ_image: Option<PreviewCheckpoint>,
    trace: &mut ChainTrace,
    timings: &mut ChainTimings<'_>,
) -> Result<RenderOutput<PrefixFrame>, String> {
    let FrameRequest {
        state, adjustments, ..
    } = context.request;
    let commits_checkpoints = context.request.commits_checkpoints();
    let max_dim = context.prepared.max_dim;
    let base = &context.prepared.base;
    let sharpening_native = &context.snapshot.sharpening_native;
    let sharpening_source_hash = context.snapshot.sharpening_source_hash;
    let sharpening_params = &context.snapshot.sharpening_params;
    let checkpoint_context = context.snapshot.checkpoint_context;
    let mask_rasters = &context.snapshot.mask_rasters;
    let native_density = context.prepared.max_dim >= context.snapshot.native_long;
    let should_abort = || context.request.should_abort();
    // Produce the spatial checkpoint: a full hit is reused; an economic hit
    // runs clarity-LL and dehaze on the economic buffer; a miss runs the whole
    // spatial segment. Each checkpoint stays where its cut left it; the cache
    // and the next cut share it by handle.
    //
    // A device-only checkpoint revoked between two cuts (an external-compute
    // pause) ends the attempt as DeviceLost: the revoked slots are dropped and
    // the chain reruns once from the base.
    let mut cached_ck_image = cached_ck_image;
    let mut cached_econ_image = cached_econ_image;
    let mut recovered = false;
    macro_rules! lost {
        () => {{
            if recovered {
                return Err("render failed: device frames lost twice".to_string());
            }
            recovered = true;
            tracing::warn!(
                target: "redlnx_app::preview",
                max_dim,
                "device checkpoint lost mid-chain; re-running from the base"
            );
            forget_revoked_checkpoints(state, checkpoint_context, max_dim);
            continue;
        }};
    }
    #[cfg(feature = "gpu")]
    let mut prefix_region = None;
    // A region whose display tail needs a full-canvas analysis measures
    // it on the reference; only the resident display tail consumes it.
    let (rendered_tonescale, sharpening_route) = loop {
        let Some(sharpening_route) = sharpening_native.route(
            sharpening_source_hash,
            sharpening_params,
            max_dim,
            native_density,
            &should_abort,
        ) else {
            return Ok(RenderOutput::Superseded);
        };
        let ck = match cached_ck_image.take() {
            Some(ck) => {
                trace.ck_tier = "full-hit";
                ck
            }
            None => {
                let economic = match cached_econ_image.take() {
                    Some(econ) => {
                        trace.ck_tier = "econ-hit";
                        econ
                    }
                    None => {
                        trace.ck_tier = if recovered { "miss-recovered" } else { "miss" };
                        // A viewport region whose rows all have a
                        // regional support from the base is developed
                        // from it: every cut runs on the region alone.
                        #[cfg(feature = "gpu")]
                        if let Some((image, provenance, placement)) = try_region(
                            context,
                            redlnx_render::preview::RegionStart::Base {
                                dehaze_ambient: context.spatial_dehaze_ambient,
                            },
                            &sharpening_route,
                            timings,
                        ) {
                            prefix_region = Some((provenance, placement));
                            if commits_checkpoints {
                                want_checkpoint_warm(state, checkpoint_context);
                            }
                            break (image, sharpening_route);
                        }
                        match economic(context, timings)? {
                            CutOutcome::Ready(econ) => econ,
                            CutOutcome::Superseded => return Ok(RenderOutput::Superseded),
                            CutOutcome::DeviceLost => lost!(),
                        }
                    }
                };
                // A viewport region whose rows all have a regional
                // support from here is developed from the economic
                // checkpoint: the spatial cut and the middle tail run
                // on the region alone, never cached as a canvas.
                #[cfg(feature = "gpu")]
                if let Some((image, provenance, placement)) = try_region(
                    context,
                    redlnx_render::preview::RegionStart::Economic {
                        checkpoint: &economic,
                        dehaze_ambient: context.spatial_dehaze_ambient,
                    },
                    &sharpening_route,
                    timings,
                ) {
                    prefix_region = Some((provenance, placement));
                    if commits_checkpoints {
                        want_checkpoint_warm(state, checkpoint_context);
                    }
                    break (image, sharpening_route);
                }
                match spatial(context, &economic, timings)? {
                    CutOutcome::Ready(checkpoint) => checkpoint,
                    CutOutcome::Superseded => return Ok(RenderOutput::Superseded),
                    CutOutcome::DeviceLost => lost!(),
                }
            }
        };
        // Derive the tonescale checkpoint (middle tail), cache it, then run
        // the exact tail, bit-identical to a render without checkpoints. A
        // viewport region whose middle tail is pointwise and needs no
        // full-canvas analysis is cut from the spatial checkpoint: the middle
        // tail runs on the region alone, never cached as a canvas checkpoint.
        #[cfg(feature = "gpu")]
        let regional_prefix = try_region(
            context,
            redlnx_render::preview::RegionStart::Spatial(&ck),
            &sharpening_route,
            timings,
        );
        #[cfg(feature = "gpu")]
        if let Some((image, provenance, placement)) = regional_prefix {
            prefix_region = Some((provenance, placement));
            if commits_checkpoints
                && (sharpening_route.capture().is_some()
                    || redlnx_render::preview::masks_rotate_skin(adjustments))
            {
                want_checkpoint_warm(state, checkpoint_context);
            }
            break (image, sharpening_route);
        }
        if should_abort() {
            return Ok(RenderOutput::Superseded);
        }
        match redlnx_render::preview::render_to_tonescale_preview_checkpoint_timed(
            &ck,
            base,
            adjustments,
            &should_abort,
            mask_rasters,
            &sharpening_route,
            timings.operator_timings,
        )
        .map_err(|e| format!("render failed: {e}"))?
        {
            CutOutcome::Ready(rendered) => break (rendered, sharpening_route),
            CutOutcome::Superseded => return Ok(RenderOutput::Superseded),
            CutOutcome::DeviceLost => lost!(),
        }
    };
    Ok(RenderOutput::Frame(PrefixFrame {
        rendered_tonescale,
        sharpening_route,
        #[cfg(feature = "gpu")]
        prefix_region,
    }))
}

#[cfg(feature = "gpu")]
fn try_region(
    context: &ChainContext<'_>,
    start: redlnx_render::preview::RegionStart<'_>,
    sharpening_route: &redlnx_render::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut ChainTimings<'_>,
) -> Option<super::region::RegionalTonescale> {
    let request = context.request;
    request
        .edit
        .refine_region
        .filter(|_| !request.should_abort())
        .and_then(|_| {
            let reference = context.snapshot.reference_tonescale.as_ref().filter(|_| {
                context
                    .display
                    .resident_post_luts
                    .as_ref()
                    .is_some_and(Option::is_some)
            });
            render_region_from(
                request,
                start,
                &context.prepared.base,
                request.adjustments,
                sharpening_route,
                &context.snapshot.mask_rasters,
                reference,
                timings.operator_timings,
                &|| request.should_abort(),
            )
        })
}

fn economic(
    context: &ChainContext<'_>,
    timings: &mut ChainTimings<'_>,
) -> Result<CutOutcome<PreviewCheckpoint>, String> {
    let request = context.request;
    let base = &context.prepared.base;
    let adjustments = request.adjustments;
    let should_abort = || request.should_abort();
    let outcome = redlnx_render::preview::render_to_economic_preview_checkpoint_timed(
        base,
        adjustments,
        &should_abort,
        timings.operator_timings,
    )
    .map_err(|e| format!("render failed: {e}"))?;
    if let CutOutcome::Ready(econ) = &outcome
        && request.commits_checkpoints()
    {
        cache_completed_checkpoint(
            request.state,
            context.snapshot.checkpoint_context,
            CheckpointTier::Economic,
            context.prepared.max_dim,
            context.snapshot.econ_hash,
            econ.clone(),
        );
    }
    Ok(outcome)
}

fn spatial(
    context: &ChainContext<'_>,
    economic: &PreviewCheckpoint,
    timings: &mut ChainTimings<'_>,
) -> Result<CutOutcome<PreviewCheckpoint>, String> {
    let request = context.request;
    let base = &context.prepared.base;
    let adjustments = request.adjustments;
    let tier_dehaze_ambient = context.snapshot.tier_dehaze_ambient;
    let should_abort = || request.should_abort();
    let outcome = redlnx_render::preview::render_economic_to_preview_checkpoint_with_ambient_timed(
        economic,
        base,
        adjustments,
        tier_dehaze_ambient,
        &should_abort,
        timings.operator_timings,
    )
    .map_err(|e| format!("render failed: {e}"))?;
    if let CutOutcome::Ready(checkpoint) = &outcome
        && request.commits_checkpoints()
    {
        cache_completed_checkpoint(
            request.state,
            context.snapshot.checkpoint_context,
            CheckpointTier::Spatial,
            context.prepared.max_dim,
            context.snapshot.ck_hash,
            checkpoint.clone(),
        );
    }
    Ok(outcome)
}
