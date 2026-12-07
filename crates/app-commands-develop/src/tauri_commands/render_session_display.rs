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

use super::DevelopedTerminal;
use super::chain::{ChainContext, ChainTimings, ChainTrace};
use super::checkpoints::{CachedTonescale, TonescaleCacheIdentity};
use super::frame::FrameRequest;
use super::output;
#[cfg(feature = "gpu")]
use super::preview_frame_key;
#[cfg(feature = "gpu")]
use super::region::{cache_region_analysis, render_viewport_region};
use super::timing::checkpoint_host;
use redlnx_engine::render_session::RenderOutput;
use redlnx_render::preview::PreviewCheckpoint;

pub(super) fn render_canvas(
    context: &ChainContext<'_>,
    ts: &PreviewCheckpoint,
    local_curves: Option<&redlnx_render::LocalCurveSelections>,
    #[cfg(feature = "gpu")] device_twin: Option<&redlnx_render::TonescaleDeviceCheckpoint>,
    trace: &mut ChainTrace,
    timings: &mut ChainTimings<'_>,
) -> Result<RenderOutput<DevelopedTerminal>, String> {
    let FrameRequest {
        cancel,
        adjustments,
        ..
    } = context.request;
    let photo_path = &context.snapshot.photo_path;
    let native_density = context.prepared.max_dim >= context.snapshot.native_long;
    #[cfg(feature = "gpu")]
    let base_long = context
        .prepared
        .base
        .image
        .width
        .max(context.prepared.base.image.height);
    let preview_odt = context.display.preview_odt;
    #[cfg(feature = "gpu")]
    let resident_post_luts = &context.display.resident_post_luts;
    let should_abort = || context.request.should_abort();
    #[cfg(feature = "gpu")]
    let terminal = if let Some(post_luts) = resident_post_luts.as_ref().and_then(Option::as_ref) {
        let key = preview_frame_key(
            photo_path,
            cancel,
            native_density,
            ts.dimensions().0,
            ts.dimensions().1,
            base_long,
        );
        let resident = device_twin.and_then(|checkpoint| {
            redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
                checkpoint,
                ts,
                adjustments,
                post_luts,
                preview_odt,
                local_curves,
                key.clone(),
                &should_abort,
            )
        });
        if let Some(resident) = resident {
            trace.checkpoint_source = "resident-checkpoint";
            trace.record_resident(&resident, timings);
            DevelopedTerminal::Resident(resident.frame)
        } else if let Some(frame) = ts.read_host().and_then(|host| {
            redlnx_render::pipeline::render_display_terminal(
                &host,
                adjustments,
                post_luts,
                preview_odt,
                local_curves,
                key,
                &should_abort,
            )
        }) {
            trace.host_upload = 1;
            DevelopedTerminal::Resident(frame)
        } else {
            let image = checkpoint_host(ts, timings.checkpoint_clone_us)?;
            let Some(terminal) = output::host_tail(
                image,
                adjustments,
                preview_odt,
                local_curves,
                timings.operator_timings,
                &should_abort,
            ) else {
                return Ok(RenderOutput::Superseded);
            };
            terminal
        }
    } else {
        let image = checkpoint_host(ts, timings.checkpoint_clone_us)?;
        let Some(terminal) = output::host_tail(
            image,
            adjustments,
            preview_odt,
            local_curves,
            timings.operator_timings,
            &should_abort,
        ) else {
            return Ok(RenderOutput::Superseded);
        };
        terminal
    };
    #[cfg(not(feature = "gpu"))]
    let terminal = {
        let image = checkpoint_host(ts, timings.checkpoint_clone_us)?;
        let Some(terminal) = output::host_tail(
            image,
            adjustments,
            preview_odt,
            local_curves,
            timings.operator_timings,
            &should_abort,
        ) else {
            return Ok(RenderOutput::Superseded);
        };
        terminal
    };
    Ok(RenderOutput::Frame(terminal))
}

pub(super) fn render_cached(
    context: &ChainContext<'_>,
    ts: CachedTonescale,
    trace: &mut ChainTrace,
    timings: &mut ChainTimings<'_>,
) -> Result<RenderOutput<DevelopedTerminal>, String> {
    let FrameRequest {
        state,
        edit,
        cancel,
        adjustments,
    } = context.request;
    let commits_checkpoints = context.request.commits_checkpoints();
    let max_dim = context.prepared.max_dim;
    let ts_hash = context.prepared.ts_hash;
    let checkpoint_context = context.snapshot.checkpoint_context;
    let photo_path = &context.snapshot.photo_path;
    let native_density = context.prepared.max_dim >= context.snapshot.native_long;
    #[cfg(feature = "gpu")]
    let base_long = context
        .prepared
        .base
        .image
        .width
        .max(context.prepared.base.image.height);
    let preview_odt = context.display.preview_odt;
    #[cfg(feature = "gpu")]
    let resident_post_luts = &context.display.resident_post_luts;
    let should_abort = || context.request.should_abort();
    let expected_tonescale = TonescaleCacheIdentity {
        params_hash: ts_hash,
        max_dim,
        context: checkpoint_context,
    };
    let terminal = {
        trace.ck_tier = "tonescale-hit";
        if should_abort() {
            return Ok(RenderOutput::Superseded);
        }
        #[cfg(feature = "gpu")]
        let regional = edit
            .refine_region
            .and_then(|_| resident_post_luts.as_ref().and_then(Option::as_ref))
            .and_then(|post_luts| {
                render_viewport_region(
                    edit,
                    cancel.kind(),
                    &ts.checkpoint,
                    adjustments,
                    ts.local_curves.as_deref(),
                    Some(post_luts),
                    preview_odt,
                    preview_frame_key(
                        photo_path,
                        cancel,
                        native_density,
                        ts.checkpoint.dimensions().0,
                        ts.checkpoint.dimensions().1,
                        base_long,
                    ),
                    ts.analysis.clone(),
                    ts.device_twin.as_ref(),
                    timings.operator_timings,
                    &should_abort,
                )
            });
        #[cfg(feature = "gpu")]
        if let Some((terminal, provenance, analysis)) = regional {
            if commits_checkpoints {
                cache_region_analysis(state, expected_tonescale, &analysis);
            }
            trace.checkpoint_source = "region";
            trace.frame_region = Some(provenance);
            terminal
        } else {
            #[cfg(feature = "gpu")]
            {
                if let Some(post_luts) = resident_post_luts.as_ref().and_then(Option::as_ref) {
                    let key = preview_frame_key(
                        photo_path,
                        cancel,
                        native_density,
                        ts.checkpoint.dimensions().0,
                        ts.checkpoint.dimensions().1,
                        base_long,
                    );
                    let local_curves = ts.local_curves.as_deref();
                    let resident = ts.device_twin.as_ref().and_then(|checkpoint| {
                        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
                            checkpoint,
                            &ts.checkpoint,
                            adjustments,
                            post_luts,
                            preview_odt,
                            local_curves,
                            key.clone(),
                            &should_abort,
                        )
                    });
                    if let Some(resident) = resident {
                        trace.checkpoint_source = "resident-checkpoint";
                        trace.record_resident(&resident, timings);
                        DevelopedTerminal::Resident(resident.frame)
                    } else {
                        let image = checkpoint_host(&ts.checkpoint, timings.checkpoint_clone_us)?;
                        if let Some(frame) = redlnx_render::pipeline::render_display_terminal(
                            &image,
                            adjustments,
                            post_luts,
                            preview_odt,
                            local_curves,
                            key,
                            &should_abort,
                        ) {
                            trace.host_upload = 1;
                            DevelopedTerminal::Resident(frame)
                        } else {
                            let Some(terminal) = output::host_tail(
                                image,
                                adjustments,
                                preview_odt,
                                local_curves,
                                timings.operator_timings,
                                &should_abort,
                            ) else {
                                return Ok(RenderOutput::Superseded);
                            };
                            terminal
                        }
                    }
                } else {
                    let image = checkpoint_host(&ts.checkpoint, timings.checkpoint_clone_us)?;
                    let Some(terminal) = output::host_tail(
                        image,
                        adjustments,
                        preview_odt,
                        ts.local_curves.as_deref(),
                        timings.operator_timings,
                        &should_abort,
                    ) else {
                        return Ok(RenderOutput::Superseded);
                    };
                    terminal
                }
            }
            #[cfg(not(feature = "gpu"))]
            {
                let image = checkpoint_host(&ts.checkpoint, timings.checkpoint_clone_us)?;
                let Some(terminal) = output::host_tail(
                    image,
                    adjustments,
                    preview_odt,
                    ts.local_curves.as_deref(),
                    timings.operator_timings,
                    &should_abort,
                ) else {
                    return Ok(RenderOutput::Superseded);
                };
                terminal
            }
        }
    };
    Ok(RenderOutput::Frame(terminal))
}
