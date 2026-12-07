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

#[cfg(feature = "gpu")]
use super::checkpoints::CachedTonescale;
use super::checkpoints::TonescaleCacheIdentity;
use super::{AppState, DevelopEditState, DevelopedTerminal, PreviewRegion};
use redlnx_common::DevelopSettings;
use redlnx_engine::render_session::RenderKind;
use std::sync::Arc;

/// Map the presenter's visible rectangle (expressed in the canvas the viewer
/// shows) onto the tier canvas this render developed. The fractions are
/// scale-invariant; the pixel edges round outward so the region never loses a
/// column the viewer can see.
fn map_region_to_canvas(
    request: crate::native_preview_presenter::ViewportRegionRequest,
    canvas: (u32, u32),
) -> Option<redlnx_render::frame_context::FrameRegion> {
    let (rw, rh) = request.canvas;
    if rw == 0 || rh == 0 || canvas.0 == 0 || canvas.1 == 0 {
        return None;
    }
    if request.region.x0 >= rw || request.region.y0 >= rh {
        return None;
    }
    // Integer ratios preserve exact pixel edges, including a native 1:1 map.
    let x0 = (u64::from(request.region.x0) * u64::from(canvas.0) / u64::from(rw)) as u32;
    let y0 = (u64::from(request.region.y0) * u64::from(canvas.1) / u64::from(rh)) as u32;
    let right = request
        .region
        .x0
        .saturating_add(request.region.width)
        .min(rw);
    let bottom = request
        .region
        .y0
        .saturating_add(request.region.height)
        .min(rh);
    let x1 = (u64::from(right) * u64::from(canvas.0)).div_ceil(u64::from(rw)) as u32;
    let y1 = (u64::from(bottom) * u64::from(canvas.1)).div_ceil(u64::from(rh)) as u32;
    let x1 = x1.clamp(x0 + 1, canvas.0);
    let y1 = y1.clamp(y0 + 1, canvas.1);
    let region = redlnx_render::frame_context::FrameRegion::new(x0, y0, x1 - x0, y1 - y0);
    if region.is_full_canvas(canvas) {
        return None;
    }
    region.validated(canvas).ok()
}

/// Develop `region` of the tonescale canvas alone. The whole-frame prefix (base
/// and every checkpoint up to `canvas`) is the declared non-regional cut: this
/// arm saves the per-pixel display tail, not the decode/demosaic/analysis.
/// `None` = the request cannot be served and the caller keeps the whole-frame
/// route; a cancellation is reported by `should_abort`, never as a refusal.
///
/// `analysis` is the canvas analysis a previous region request of this canvas
/// resolved, reused only while it serves this edit: the tonescale identity
/// ignores the tail levers, so exposure or chroma moves the analysis without
/// moving the canvas. Resolving it is this arm's one full-canvas cost, on the
/// device for a device run, else on the host. The third return value is the
/// analysis used, for the caller to cache on the canvas slot.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_viewport_region(
    edit: &DevelopEditState,
    kind: RenderKind,
    canvas: &redlnx_render::preview::PreviewCheckpoint,
    adjustments: &DevelopSettings,
    local_curves: Option<&redlnx_render::LocalCurveSelections>,
    #[cfg_attr(not(feature = "gpu"), allow(unused_variables))] post_luts: Option<
        &[redlnx_render::PostLut],
    >,
    odt: redlnx_render::color::OutputProfile,
    key: redlnx_render::presenter::PreviewFrameKey,
    analysis: Option<Arc<redlnx_render::pipeline::RegionAnalysis>>,
    #[cfg(feature = "gpu")] device_twin: Option<&redlnx_render::TonescaleDeviceCheckpoint>,
    operator_timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(
    DevelopedTerminal,
    PreviewRegion,
    Arc<redlnx_render::pipeline::RegionAnalysis>,
)> {
    let request = edit.refine_region?;
    // A region refines an already-presented canvas: an interactive pass has
    // no base for it to be composed on.
    if kind != RenderKind::Full || edit.crop_tool || edit.drag.is_some() {
        log_region_attempt("tonescale", "interactive", None, None, None);
        return None;
    }
    let canvas_extent = canvas.dimensions();
    let Some(region) = map_region_to_canvas(request, canvas_extent) else {
        log_region_attempt("tonescale", "request-outside-canvas", None, None, None);
        return None;
    };
    let key = key.with_region(canvas_extent, region);
    let provenance = PreviewRegion {
        canvas: canvas_extent,
        region,
    };
    let cached = analysis.filter(|analysis| analysis.serves_extent(canvas_extent, adjustments));
    #[cfg(feature = "gpu")]
    if let Some(post_luts) = post_luts {
        let analysis = match cached.clone() {
            Some(analysis) => Some(analysis),
            None => {
                let started = std::time::Instant::now();
                let resolved = redlnx_render::pipeline::resolve_region_analysis_on_device(
                    canvas,
                    device_twin,
                    adjustments,
                    should_abort,
                );
                if resolved.is_some() {
                    operator_timings.push(("region_analysis_gpu", started.elapsed().as_micros()));
                }
                resolved.map(Arc::new)
            }
        };
        if let Some(analysis) = analysis
            && let Some(regional) = redlnx_render::pipeline::render_display_terminal_region_resolved(
                canvas,
                device_twin,
                region,
                adjustments,
                &analysis,
                post_luts,
                odt,
                local_curves,
                key,
                should_abort,
            )
        {
            operator_timings.push(("display_ops_gpu", regional.display_ops_us));
            log_region_attempt("tonescale", "developed", Some(region), Some(region), None);
            return Some((
                DevelopedTerminal::Resident(regional.frame),
                provenance,
                analysis,
            ));
        }
    }
    if should_abort() {
        return None;
    }
    // The host arm crops the host full-frame tail: it needs host pixels (read
    // back from the twin when the checkpoint has none) and a host-resolved
    // analysis, never a device-resolved one.
    let canvas = canvas.read_host()?;
    let canvas = canvas.as_ref();
    let analysis = match cached
        .filter(|analysis| analysis.producer == redlnx_render::pipeline::AnalysisProducer::Host)
    {
        Some(analysis) => analysis,
        None => {
            let started = std::time::Instant::now();
            let analysis = redlnx_render::pipeline::resolve_region_analysis(
                canvas,
                adjustments,
                should_abort,
            )?;
            operator_timings.push(("region_analysis", started.elapsed().as_micros()));
            Arc::new(analysis)
        }
    };
    let Some(image) =
        redlnx_render::preview::render_tonescale_tail_region_resolved_timed_cancellable(
            canvas,
            region,
            adjustments,
            &analysis,
            odt,
            local_curves,
            operator_timings,
            should_abort,
        )
    else {
        log_region_attempt("tonescale", "host-tail-refused", Some(region), None, None);
        return None;
    };
    log_region_attempt(
        "tonescale",
        "developed-host",
        Some(region),
        Some(region),
        None,
    );
    Some((DevelopedTerminal::Host(image), provenance, analysis))
}

/// Keep the canvas analysis a region request just resolved on its tonescale
/// slot: one per slot, dropped with the checkpoint, its bytes counted in the
/// slot's for the session budget.
pub(super) fn cache_region_analysis(
    state: &AppState,
    identity: TonescaleCacheIdentity,
    analysis: &Arc<redlnx_render::pipeline::RegionAnalysis>,
) {
    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    if !identity.context.is_current(session) {
        return;
    }
    if let Some(slot) = session.tonescale.get_mut(identity.max_dim)
        && slot.params_hash == identity.params_hash
        && !slot
            .analysis
            .as_ref()
            .is_some_and(|resident| Arc::ptr_eq(resident, analysis))
    {
        slot.analysis = Some(Arc::clone(analysis));
        session.enforce_cache_budget();
    }
}

/// A regional tonescale input, the canvas rectangle it covers and, when its
/// display tail needs a full-canvas analysis, where it sits on the reference
/// that analysis is measured on.
#[cfg(feature = "gpu")]
pub(super) type RegionalTonescale = (
    redlnx_render::preview::TonescaleCheckpointOutput,
    PreviewRegion,
    Option<redlnx_render::gpu::spatial::tone_log_gpu::ReferencePlacement>,
);

/// The share of the start canvas beyond which a region is developed as the
/// whole frame. A large viewport at 1:1 (4K, 5K) with the wide supports of
/// noise reduction and auto CA develops most of the canvas: it costs about
/// the whole frame, which also leaves the checkpoints every later pan hits.
const REGION_MAX_DEVELOPED_SHARE: f64 = 0.6;

/// With native capture sharpening deferred, a region also skips building the
/// full sharpening planes, so it pays off over more of the canvas. The margin
/// covers copy, halo and planning costs.
const REGION_MAX_CAPTURE_DEVELOPED_SHARE: f64 = 0.7;

/// Whether developing `developed` of a `canvas` saves enough over the whole
/// frame (see [`REGION_MAX_DEVELOPED_SHARE`]).
fn region_pays_off(
    developed: redlnx_render::frame_context::FrameRegion,
    canvas: (u32, u32),
    sharpening_route: &redlnx_render::operators::detail::sharpening_native::NativeDetailRoute,
) -> bool {
    let area = |(width, height): (u32, u32)| f64::from(width) * f64::from(height);
    let max_share = if sharpening_route.capture().is_some() {
        REGION_MAX_CAPTURE_DEVELOPED_SHARE
    } else {
        REGION_MAX_DEVELOPED_SHARE
    };
    area(developed.extent()) <= max_share * area(canvas)
}

/// The region of the canvas developed from `start` alone — the base, or a
/// cut's checkpoint — with the halo and alignment every engaged row derives.
/// Valid for a Full refine with no crop tool, when every engaged row has a
/// regional support, plus a haze ambient the tier's spatial checkpoint
/// measured on the same input when haze removal runs on the region. A display
/// tail that needs a full-canvas analysis (the band levers, the scene-chroma
/// lever) takes it from `reference`, the same edit's tonescale canvas at a
/// lower tier: the third value places the region on it. The request maps onto
/// the tonescale canvas, which a geometry transition makes differ from the
/// start's. The result is a regional tonescale input.
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "gpu")]
pub(super) fn render_region_from(
    frame: super::frame::FrameRequest<'_>,
    start: redlnx_render::preview::RegionStart<'_>,
    base: &redlnx_render::PreviewBase,
    adjustments: &DevelopSettings,
    sharpening_route: &redlnx_render::operators::detail::sharpening_native::NativeDetailRoute,
    rasters: &dyn redlnx_render::operators::masks_semantic::MaskRasterSource,
    reference: Option<&CachedTonescale>,
    operator_timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionalTonescale> {
    use redlnx_render::frame_context::FrameRegion;

    let edit = frame.edit;
    let request = edit.refine_region?;
    let start_label = match start {
        redlnx_render::preview::RegionStart::Base { .. } => "base",
        redlnx_render::preview::RegionStart::Spatial(_) => "spatial",
        redlnx_render::preview::RegionStart::Economic { .. } => "economic",
    };
    let refuse =
        |reason: &'static str, region: Option<FrameRegion>, developed: Option<FrameRegion>| {
            log_region_attempt(start_label, reason, region, developed, None);
            None
        };
    if frame.cancel.kind() != RenderKind::Full {
        return refuse("interactive", None, None);
    }
    if edit.crop_tool {
        return refuse("crop-tool", None, None);
    }
    if edit.drag.is_some() {
        return refuse("drag", None, None);
    }
    // The masks' local tone statistics the reference kept, whatever the
    // display tail needs.
    let mask_tone = reference.and_then(|reference| reference.checkpoint.mask_tone());
    let needs_analysis = !redlnx_render::preview::display_tail_needs_no_analysis(adjustments);
    let reference = match (needs_analysis, reference) {
        (false, _) => None,
        (true, Some(reference)) => Some(reference),
        (true, None) => return refuse("analysis-without-reference", None, None),
    };
    let start_extent = match start {
        redlnx_render::preview::RegionStart::Base { .. } => (base.image.width, base.image.height),
        redlnx_render::preview::RegionStart::Spatial(checkpoint)
        | redlnx_render::preview::RegionStart::Economic { checkpoint, .. } => {
            checkpoint.dimensions()
        }
    };
    let Some(plan) = redlnx_render::preview::region_support_cancellable(
        &start,
        adjustments,
        base,
        sharpening_route,
        mask_tone,
        should_abort,
    ) else {
        return refuse("no-regional-support", None, None);
    };
    let canvas_extent = plan.canvas(start_extent);
    let Some(mut region) = map_region_to_canvas(request, canvas_extent) else {
        return refuse("request-outside-canvas", None, None);
    };
    let develop = |region| {
        redlnx_render::preview::region_development(&start, region, plan, base, adjustments)
    };
    let mut development = develop(region);
    if request.region != request.visible
        && !development.is_some_and(|d| {
            region_pays_off(d.developed, start_extent, sharpening_route)
                && crate::native_preview_presenter::region_chain_fits(
                    d.developed.width,
                    d.developed.height,
                )
        })
    {
        let mut visible = request;
        visible.region = request.visible;
        let Some(visible) = map_region_to_canvas(visible, canvas_extent) else {
            return refuse("request-outside-canvas", None, None);
        };
        region = visible;
        development = develop(region);
        frame
            .state
            .native_preview
            .use_visible_region(frame.cancel.generation());
    }
    let placement = match reference {
        None => None,
        Some(reference) => {
            let extent = reference.checkpoint.dimensions();
            if !same_canvas_shape(extent, canvas_extent) {
                return refuse("reference-shape", Some(region), None);
            }
            Some(
                redlnx_render::gpu::spatial::tone_log_gpu::ReferencePlacement {
                    canvas: canvas_extent,
                    origin: (region.x0, region.y0),
                    reference: extent,
                },
            )
        }
    };
    let Some(development) = development else {
        return refuse("no-bounded-source", Some(region), None);
    };
    if !region_pays_off(development.developed, start_extent, sharpening_route) {
        return refuse("developed-share", Some(region), Some(development.developed));
    }
    if !matches!(start, redlnx_render::preview::RegionStart::Spatial(_)) {
        let area = |(width, height): (u32, u32)| f64::from(width) * f64::from(height);
        frame.state.native_preview.note_uncached_region(
            frame.cancel.generation(),
            area(development.developed.extent()) / area(start_extent),
        );
    }
    let Some(tonescale) = redlnx_render::preview::render_region_checkpoint_with_rasters_timed(
        start,
        region,
        plan,
        base,
        adjustments,
        rasters,
        mask_tone,
        sharpening_route,
        should_abort,
        operator_timings,
    )
    .ok()
    .flatten() else {
        let reason = if should_abort() {
            "superseded"
        } else {
            "development-refused"
        };
        return refuse(reason, Some(region), Some(development.developed));
    };
    log_region_attempt(
        start_label,
        "developed",
        Some(region),
        Some(development.developed),
        placement.map(|placement| placement.reference),
    );
    Some((
        tonescale,
        PreviewRegion {
            canvas: canvas_extent,
            region,
        },
        placement,
    ))
}

/// Whether a reference canvas is the tonescale canvas at a smaller scale: the
/// tiers round each side on its own, so the two axes agree within two
/// reference pixels.
#[cfg(feature = "gpu")]
fn same_canvas_shape(reference: (u32, u32), canvas: (u32, u32)) -> bool {
    let scale = |reference: u32, canvas: u32| f64::from(reference) / f64::from(canvas);
    let (x, y) = (scale(reference.0, canvas.0), scale(reference.1, canvas.1));
    reference.0 > 0
        && reference.1 > 0
        && x < 1.0
        && (x - y).abs() <= 2.0 / f64::from(canvas.0.min(canvas.1))
}

/// One line per regional attempt of a refine: the cut it started from, the
/// outcome (`developed`, or why the whole frame keeps the request), the
/// requested and developed rectangles of the canvas, and the reference extent
/// the display analysis was measured on, if any.
fn log_region_attempt(
    start: &'static str,
    outcome: &'static str,
    region: Option<redlnx_render::frame_context::FrameRegion>,
    developed: Option<redlnx_render::frame_context::FrameRegion>,
    reference: Option<(u32, u32)>,
) {
    redlnx_common::trace_event!(
        "preview_region",
        "start={} outcome={} requested={:?} developed={:?} analysis_reference={:?}",
        start,
        outcome,
        region.map(|region| region.extent()),
        developed.map(|developed| developed.extent()),
        reference
    );
}

#[cfg(feature = "gpu")]
pub(super) type PrefixRegion = (
    PreviewRegion,
    Option<redlnx_render::gpu::spatial::tone_log_gpu::ReferencePlacement>,
);
