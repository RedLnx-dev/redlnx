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
//
// Mask selections and local edits stay on the resident device. The CPU owns
// selection semantics and slider resolution; a failed pass propagates to the
// chain's atomic recovery, never to an operator-local host fallback.

mod cache;
mod combined;
mod dehaze;
pub mod edge_refine;
mod haze;
mod local;
mod memory;
mod plan;
mod raster;
pub(crate) mod reduction;
mod skin;
mod sky_colour;
mod sky_people;
mod subject_share;
mod tone;
mod weights;

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::GpuImage;
use plan::MaskParameters;
pub(crate) use plan::{MaskGpuPlan, rotates_skin};
pub use tone::MaskToneCapture;

/// Where a mask row's local tone takes its EV statistics and anchor: its own
/// frame, its own frame with the measure kept, or the measure a whole frame of
/// the same edit kept, mapped onto a region.
#[derive(Clone, Default)]
pub(crate) enum ToneReference {
    #[default]
    Measure,
    Capture(std::sync::Arc<MaskToneCapture>),
    Mapped(std::sync::Arc<MaskToneCapture>),
}

impl std::fmt::Debug for ToneReference {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Measure => "Measure",
            Self::Capture(_) => "Capture",
            Self::Mapped(_) => "Mapped",
        })
    }
}

/// The depth raster sampled at each buffer pixel's position in the canvas
/// (`window`; `None` = the buffer is the canvas).
pub(crate) fn depth_weights(
    ctx: &GpuContext,
    frame: &GpuImage,
    depth: &crate::operators::masks_semantic::OwnedMaskRaster,
    window: crate::gpu::spatial::plumbing::CanvasWindow,
) -> Result<wgpu::Buffer, String> {
    let source = raster::upload(ctx, depth)?;
    let view = depth.data.view();
    let out = weights::plane(ctx, (frame.width, frame.height))?;
    weights::pass(
        ctx,
        4,
        weights::Params {
            dims: [frame.width, frame.height, view.width, view.height],
            a: [1.0, 0.0, 0.0, 0.0],
            c: [1.0, 0.0, 0.0, 0.0],
            place: window.map_or([0; 4], |(canvas, region)| {
                [region.x0, region.y0, canvas.0, canvas.1]
            }),
            ..Default::default()
        },
        &[(2, &out), (4, &source)],
    )?;
    Ok(out)
}

pub(super) fn warm(ctx: &GpuContext) {
    weights::warm(ctx);
    local::warm(ctx);
    tone::warm(ctx);
    skin::warm(ctx);
    haze::warm(ctx);
    reduction::warm(ctx);
}

/// `colours` is Point Color's output the run kept for the Range selections.
pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    plan: &MaskGpuPlan,
    colours: Option<&GpuImage>,
) -> Result<(), String> {
    if let Some(capture) = plan.local_curves.as_deref() {
        capture.begin();
    }
    if plan.keeps_colours && colours.is_none() {
        return Err("the masks' Range colours were not kept in this run".to_owned());
    }
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let place = match plan.window {
        Some((canvas, region)) => {
            if region.extent() != (frame.width, frame.height) {
                return Err("mask region changed after planning".to_owned());
            }
            weights::Place {
                canvas,
                origin: region.origin(),
            }
        }
        None => weights::Place::full((frame.width, frame.height)),
    };
    // Masks select and edit from the frozen pre-mask frame. A single mask
    // composites over an accumulator that still is that frame, so it reads the
    // frame in place instead of a copy.
    let frozen = match plan.masks.len() {
        1 => None,
        _ => Some(frame.copy_checked(ctx, frame.width, frame.height)?),
    };
    let base = frozen.as_ref().unwrap_or(frame);
    let colours = colours.unwrap_or(base);
    let mut candidate_plane = None;
    // The layers first, bottom to top; then Retouch's fixes on what they made,
    // those that match a skin after the others (`masks::ordered_fixes`).
    let adjustments = |index: &usize| plan.masks[*index].adjustments();
    let fix = |index: &usize| adjustments(index).retouch;
    let matches = |index: &usize| {
        crate::operators::colour::skin_match::resolve(adjustments(index).skin_match.as_ref())
            .is_some()
    };
    let indices = || (0..plan.masks.len()).rev();
    let order = indices()
        .filter(|index| !fix(index))
        .chain(indices().filter(|index| fix(index) && !matches(index)))
        .chain(indices().filter(|index| fix(index) && matches(index)));
    for (index, mask) in order.map(|index| (index, &plan.masks[index])) {
        let tone = match &plan.tone_reference {
            ToneReference::Measure => tone::ToneSource::Measure,
            ToneReference::Capture(capture) => tone::ToneSource::Capture(capture, index),
            ToneReference::Mapped(capture) => tone::ToneSource::Mapped(capture, index, place),
        };
        // An Auto Mask on a region crops the selection its whole frame kept.
        let kept = match tone {
            tone::ToneSource::Mapped(..) if plan::kept_selection(mask) => Some(
                tone.mapped(ctx, tone::Statistic::Selection)?
                    .ok_or("auto mask selection missing for a regional run")?,
            ),
            _ => None,
        };
        let weights = match kept {
            Some(kept) => Some(std::sync::Arc::new(
                crate::gpu::spatial::plumbing::crop_rows(
                    ctx,
                    &kept,
                    place.canvas.0,
                    crate::frame_context::FrameRegion::new(
                        place.origin.0,
                        place.origin.1,
                        frame.width,
                        frame.height,
                    ),
                    std::mem::size_of::<f32>() as u64,
                    "mask-auto-selection-region",
                )?,
            )),
            None => combined::evaluate(
                ctx,
                base,
                colours,
                mask,
                plan.orientation,
                &plan.rasters,
                place,
            )?,
        };
        if let Some(weights) = weights {
            if let Some(capture) = plan.local_curves.as_deref() {
                capture.push_device(
                    ctx,
                    mask.adjustments(),
                    weights.clone(),
                    frame.width as usize * frame.height as usize,
                );
            }
            if candidate_plane.is_none() {
                candidate_plane = Some(GpuImage::allocate(ctx, frame.width, frame.height)?);
            }
            let candidate = candidate_plane.as_ref().expect("candidate was allocated");
            // A layer edits the frozen pre-mask frame and covers the layers
            // under its selection; a fix edits the composed frame and covers
            // nothing.
            let retouch = mask.adjustments().retouch;
            let source = if retouch { frame } else { base };
            let skin_target = match plan.skin_target(mask.adjustments()) {
                Some(target) => skin_target(
                    ctx,
                    (base, source),
                    colours,
                    (mask.adjustments(), target),
                    plan,
                    place,
                )?,
                None => None,
            };
            edit(
                ctx,
                source,
                candidate,
                &weights,
                mask.adjustments(),
                plan,
                place,
                tone,
                skin_target.as_ref(),
            )?;
            match &frozen {
                _ if retouch => candidate.copy_into(ctx, frame)?,
                Some(base) => local::composite_layer(ctx, frame, base, candidate, &weights)?,
                None => local::composite_layer_over_itself(ctx, frame, candidate, &weights)?,
            }
        }
    }
    redlnx_common::trace_event!(
        "resident_masks_executed",
        "chain_op={} masks={}",
        "Masks",
        plan.masks.len()
    );
    Ok(())
}

/// Measure into `capture` the frame statistics the layers of `plan` read, as
/// a whole-frame run with `ToneReference::Capture` keeps them, for regions of
/// the frame to map them ([`MaskGpuPlan::measurable`]). Each layer that reads
/// one edits its own `upload` of the pre-mask frame in place (on a copy when
/// an edit reads that frame beside its result) through its last edit that
/// reads one; nothing composes and no other mask runs, as a layer reads only
/// the pre-mask frame. A fix reads the frame the layers composed: `Err`.
pub(crate) fn measure_resident(
    ctx: &GpuContext,
    upload: &dyn Fn() -> Result<GpuImage, String>,
    plan: &MaskGpuPlan,
    capture: &MaskToneCapture,
) -> Result<(), String> {
    for (index, mask) in plan.masks.iter().enumerate().rev() {
        let adjustments = mask.adjustments();
        let analysis = plan::analysis(adjustments);
        let selection = plan::kept_selection(mask);
        if analysis.is_none() && !selection {
            continue;
        }
        if adjustments.retouch && analysis.is_some() {
            return Err("a fix's statistics read the frame the layers composed".to_owned());
        }
        let frame = upload()?;
        if frame.width == 0 || frame.height == 0 {
            return Ok(());
        }
        let place = weights::Place::full((frame.width, frame.height));
        let Some(weights) = combined::evaluate(
            ctx,
            &frame,
            &frame,
            mask,
            plan.orientation,
            &plan.rasters,
            place,
        )?
        else {
            continue;
        };
        if selection {
            tone::ToneSource::Capture(capture, index).keep(
                ctx,
                tone::Statistic::Selection,
                (*weights).clone(),
                (frame.width, frame.height),
            );
        }
        let Some(analysis) = analysis else {
            continue;
        };
        let skin_target = match plan.skin_target(adjustments) {
            Some(target) => skin_target(
                ctx,
                (&frame, &frame),
                &frame,
                (adjustments, target),
                plan,
                place,
            )?,
            None => None,
        };
        let copy = analysis
            .reads_base
            .then(|| frame.copy_checked(ctx, frame.width, frame.height))
            .transpose()?;
        edit_through(
            ctx,
            &frame,
            copy.as_ref().unwrap_or(&frame),
            &weights,
            adjustments,
            plan,
            place,
            tone::ToneSource::Capture(capture, index),
            skin_target.as_ref(),
            analysis.ops,
        )?;
    }
    Ok(())
}

/// One mask's edits on `candidate`, a copy of `base`: its tone and local
/// edits, then its skin Point Colors.
#[allow(clippy::too_many_arguments)]
fn edit(
    ctx: &GpuContext,
    base: &GpuImage,
    candidate: &GpuImage,
    weights: &wgpu::Buffer,
    adjustments: &redlnx_common::MaskAdjustments,
    plan: &MaskGpuPlan,
    place: weights::Place,
    tone: tone::ToneSource<'_>,
    skin_target: Option<&SkinTarget>,
) -> Result<(), String> {
    base.copy_into(ctx, candidate)?;
    edit_through(
        ctx,
        base,
        candidate,
        weights,
        adjustments,
        plan,
        place,
        tone,
        skin_target,
        usize::MAX,
    )
}

/// [`edit`] on a `candidate` that holds `base` already, through its first
/// `ops` local edits, then its skin Point Colors, which read the result of
/// every edit (`plan::analysis` runs them all then). `candidate` may be
/// `base` itself when none of those reads `base` beside it.
#[allow(clippy::too_many_arguments)]
fn edit_through(
    ctx: &GpuContext,
    base: &GpuImage,
    candidate: &GpuImage,
    weights: &wgpu::Buffer,
    adjustments: &redlnx_common::MaskAdjustments,
    plan: &MaskGpuPlan,
    place: weights::Place,
    tone: tone::ToneSource<'_>,
    skin_target: Option<&SkinTarget>,
    ops: usize,
) -> Result<(), String> {
    local::apply(
        ctx,
        base,
        candidate,
        weights,
        adjustments,
        plan.scale,
        place,
        tone,
        skin_target,
        ops,
    )?;
    for (point, sample) in
        crate::operators::colour::native_point_color::resolve(&adjustments.native_point_colors)
            .into_iter()
            .filter(|sample| sample.skin_tone > 0.0)
            .enumerate()
    {
        let combined = weights::plane(ctx, (candidate.width, candidate.height))?;
        super::native_point_color::membership_weights(ctx, base, weights, &combined, sample)?;
        skin::apply(ctx, candidate, &combined, sample.skin_tone, tone, point + 1)?;
    }
    Ok(())
}

/// A skin match's target on the device: its target mask's selection, which
/// the match never moves, and the medians of its skin; none where a region
/// maps the plan a whole frame measured, target included.
pub(super) struct SkinTarget {
    pub medians: Option<wgpu::Buffer>,
    pub weights: std::sync::Arc<wgpu::Buffer>,
}

/// The skin match of `adjustments`' target: `target`'s selection on the
/// pre-mask `base` (Range on `colours`), and its skin's medians on `measured`
/// as that mask edits it (its own skin match aside), or as it stands when the
/// mask is off or a fix already made it there (`masks::target_applied`).
fn skin_target(
    ctx: &GpuContext,
    (base, measured): (&GpuImage, &GpuImage),
    colours: &GpuImage,
    (adjustments, target): (&redlnx_common::MaskAdjustments, &redlnx_common::Mask),
    plan: &MaskGpuPlan,
    place: weights::Place,
) -> Result<Option<SkinTarget>, String> {
    let Some(weights) = combined::evaluate(
        ctx,
        base,
        colours,
        target,
        plan.orientation,
        &plan.rasters,
        place,
    )?
    else {
        return Ok(None);
    };
    let medians = match &plan.tone_reference {
        ToneReference::Mapped(_) => None,
        _ if !crate::operators::masks::engages(target)
            || crate::operators::masks::target_applied(adjustments, target) =>
        {
            Some(skin::target(ctx, measured, &weights)?)
        }
        _ => {
            let edited = GpuImage::allocate(ctx, measured.width, measured.height)?;
            edit(
                ctx,
                measured,
                &edited,
                &weights,
                target.adjustments(),
                plan,
                place,
                tone::ToneSource::Measure,
                None,
            )?;
            Some(skin::target(ctx, &edited, &weights)?)
        }
    };
    Ok(Some(SkinTarget { medians, weights }))
}

pub(crate) fn selection_weights(
    ctx: &GpuContext,
    frame: &GpuImage,
    plan: &MaskGpuPlan,
) -> Result<Option<std::sync::Arc<wgpu::Buffer>>, String> {
    let Some(mask) = plan.masks.first() else {
        return Ok(None);
    };
    let (canvas, origin) = crate::gpu::spatial::plumbing::window_of(plan.window, frame);
    combined::evaluate(
        ctx,
        frame,
        frame,
        mask,
        plan.orientation,
        &plan.rasters,
        weights::Place { canvas, origin },
    )
}
