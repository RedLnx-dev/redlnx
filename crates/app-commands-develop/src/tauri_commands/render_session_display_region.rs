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

#![cfg(feature = "gpu")]

use super::chain::{ChainContext, ChainTimings, ChainTrace};
use super::frame::FrameRequest;
use super::output;
#[cfg(feature = "gpu")]
use super::preview_frame_key;
#[cfg(feature = "gpu")]
use super::region::render_viewport_region;
use super::timing::checkpoint_host;
use super::{DevelopedTerminal, PreviewRegion};
use redlnx_engine::render_session::RenderOutput;
use redlnx_render::preview::PreviewCheckpoint;
use std::sync::Arc;

pub(super) type RegionalTerminal = (
    DevelopedTerminal,
    PreviewRegion,
    Option<Arc<redlnx_render::pipeline::RegionAnalysis>>,
);

pub(super) fn render_display_region(
    context: &ChainContext<'_>,
    ts: &PreviewCheckpoint,
    device_twin: Option<&redlnx_render::TonescaleDeviceCheckpoint>,
    local_curves: Option<&redlnx_render::LocalCurveSelections>,
    prefix_region: Option<super::region::PrefixRegion>,
    trace: &mut ChainTrace,
    timings: &mut ChainTimings<'_>,
) -> Result<RenderOutput<Option<RegionalTerminal>>, String> {
    let FrameRequest {
        edit,
        cancel,
        adjustments,
        ..
    } = context.request;
    let photo_path = &context.snapshot.photo_path;
    let reference_tonescale = &context.snapshot.reference_tonescale;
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
    let region_reference = reference_tonescale
        .as_ref()
        .filter(|_| resident_post_luts.as_ref().is_some_and(Option::is_some));
    #[cfg(feature = "gpu")]
    let regional = if let Some((provenance, Some(placement))) = prefix_region {
        // The region's display tail needs a full-canvas analysis of a
        // canvas that was never developed whole: it is measured on the
        // reference, mapped onto the region, and the region is
        // displayed whole as its own canvas.
        let key = preview_frame_key(
            photo_path,
            cancel,
            native_density,
            provenance.canvas.0,
            provenance.canvas.1,
            base_long,
        )
        .with_region(provenance.canvas, provenance.region);
        let started = std::time::Instant::now();
        let post_luts = resident_post_luts.as_ref().and_then(Option::as_ref);
        let terminal = region_reference
            .zip(post_luts)
            .and_then(|(reference, luts)| {
                let analysis = redlnx_render::pipeline::resolve_region_analysis_from_reference(
                    ts,
                    device_twin,
                    &reference.checkpoint,
                    reference.device_twin.as_ref(),
                    placement,
                    adjustments,
                    &should_abort,
                )?;
                timings.operator_timings.push((
                    "region_analysis_reference_gpu",
                    started.elapsed().as_micros(),
                ));
                let (width, height) = ts.dimensions();
                redlnx_render::pipeline::render_display_terminal_region_resolved(
                    ts,
                    device_twin,
                    redlnx_render::frame_context::FrameRegion::new(0, 0, width, height),
                    adjustments,
                    &analysis,
                    luts,
                    preview_odt,
                    None,
                    key,
                    &should_abort,
                )
            });
        match terminal {
            Some(terminal) => {
                timings
                    .operator_timings
                    .push(("display_ops_gpu", terminal.display_ops_us));
                Some((
                    DevelopedTerminal::Resident(terminal.frame),
                    provenance,
                    None,
                ))
            }
            None if should_abort() => return Ok(RenderOutput::Superseded),
            None => {
                return Err(
                    "render failed: the zoom region's display analysis was refused".to_string(),
                );
            }
        }
    } else if let Some((provenance, None)) = prefix_region {
        // The buffer already is the region's tonescale input: the
        // display tail runs on it whole under a key that carries the
        // canvas and the region. The levers and the chroma lever are
        // neutral, so no analysis is resolved here.
        let key = preview_frame_key(
            photo_path,
            cancel,
            native_density,
            provenance.canvas.0,
            provenance.canvas.1,
            base_long,
        )
        .with_region(provenance.canvas, provenance.region);
        let post_luts = resident_post_luts.as_ref().and_then(Option::as_ref);
        let resident = post_luts.zip(device_twin).and_then(|(luts, twin)| {
            redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
                twin,
                ts,
                adjustments,
                luts,
                preview_odt,
                None,
                key.clone(),
                &should_abort,
            )
        });
        if let Some(resident) = resident {
            trace.record_resident(&resident, timings);
            Some((
                DevelopedTerminal::Resident(resident.frame),
                provenance,
                None,
            ))
        } else if should_abort() {
            return Ok(RenderOutput::Superseded);
        } else if let Some(frame) = post_luts.and_then(|luts| {
            ts.read_host().and_then(|host| {
                redlnx_render::pipeline::render_display_terminal(
                    &host,
                    adjustments,
                    luts,
                    preview_odt,
                    None,
                    key,
                    &should_abort,
                )
            })
        }) {
            trace.host_upload = 1;
            Some((DevelopedTerminal::Resident(frame), provenance, None))
        } else if should_abort() {
            return Ok(RenderOutput::Superseded);
        } else {
            let image = checkpoint_host(ts, timings.checkpoint_clone_us)?;
            let Some(terminal) = output::host_tail(
                image,
                adjustments,
                preview_odt,
                None,
                timings.operator_timings,
                &should_abort,
            ) else {
                return Ok(RenderOutput::Superseded);
            };
            Some((terminal, provenance, None))
        }
    } else {
        edit.refine_region
            .and_then(|_| resident_post_luts.as_ref().and_then(Option::as_ref))
            .and_then(|post_luts| {
                render_viewport_region(
                    edit,
                    cancel.kind(),
                    ts,
                    adjustments,
                    local_curves,
                    Some(post_luts),
                    preview_odt,
                    preview_frame_key(
                        photo_path,
                        cancel,
                        native_density,
                        ts.dimensions().0,
                        ts.dimensions().1,
                        base_long,
                    ),
                    None,
                    device_twin,
                    timings.operator_timings,
                    &should_abort,
                )
            })
            .map(|(terminal, provenance, analysis)| (terminal, provenance, Some(analysis)))
    };
    Ok(RenderOutput::Frame(regional))
}
