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
// Local spatial edits reuse global device operators on scratch, then blend.
// Each blend sees the preceding edit's result while selection stays frozen.

use super::weights::{Params, Place};
use crate::gpu::{
    context::GpuContext,
    spatial::{GpuImage, ops, plumbing},
};
use crate::operators::{
    detail::DetailScale,
    masks_local_ops::{self, LocalOp},
};
use redlnx_common::MaskAdjustments;
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 4]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 4] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-local",
            include_str!("../../shaders/masks_local.wgsl"),
        );
        ["point", "blend", "layer", "layer_over_itself"]
            .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
/// The pointwise pass of `adj` on `frame`, then its first `ops` local edits.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply(
    ctx: &GpuContext,
    source: &GpuImage,
    frame: &GpuImage,
    weights: &wgpu::Buffer,
    adj: &MaskAdjustments,
    scale: DetailScale,
    place: Place,
    tone: super::tone::ToneSource<'_>,
    skin_target: Option<&super::SkinTarget>,
    ops: usize,
) -> Result<(), String> {
    // Temp and Tint ride as the CPU consumer's balance matrix, rows in b..d.
    let balance = crate::operators::basic::white_balance::local_matrix(adj.temperature, adj.tint);
    let row =
        |index: usize| balance.map_or([0.0; 4], |m| [m[index][0], m[index][1], m[index][2], 0.0]);
    let params = Params {
        dims: [frame.width, frame.height, 0, 0],
        a: [
            adj.exposure,
            adj.contrast,
            f32::from(u8::from(balance.is_some())),
            0.0,
        ],
        b: row(0),
        c: row(1),
        d: row(2),
        ..Params::default()
    };
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[0],
            &params,
            &[(1, &frame.buf), (2, weights)],
            (frame.width, frame.height),
        )?],
    )?;
    let mut scratch = None;
    for op in masks_local_ops::resolve(adj).into_iter().take(ops) {
        match op {
            LocalOp::Skin(amount) => {
                super::skin::apply(ctx, frame, weights, amount, tone, 0)?;
                continue;
            }
            LocalOp::SkinMatch(shares) => {
                if let Some(target) = skin_target {
                    let dims = (frame.width, frame.height);
                    let moved = super::weights::exclude(ctx, weights, &target.weights, dims)?;
                    let medians = target.medians.as_ref();
                    super::skin::apply_match(ctx, source, frame, &moved, shares, medians, tone)?;
                }
                continue;
            }
            _ => {}
        }
        let scratch = match &scratch {
            Some(scratch) => scratch,
            None => {
                scratch = Some(GpuImage::allocate(ctx, frame.width, frame.height)?);
                scratch.as_ref().expect("scratch was allocated")
            }
        };
        frame.copy_into(ctx, scratch)?;
        apply_op(ctx, source, scratch, op, scale, place, tone)?;
        plumbing::submit_steps(
            ctx,
            &[plumbing::make_step_params(
                &ctx.device,
                &pipelines(ctx)[1],
                &params,
                &[(1, &frame.buf), (2, weights), (3, &scratch.buf)],
                (frame.width, frame.height),
            )?],
        )?;
    }
    Ok(())
}
pub(super) fn composite_layer(
    ctx: &GpuContext,
    accumulator: &GpuImage,
    base: &GpuImage,
    candidate: &GpuImage,
    weights: &wgpu::Buffer,
) -> Result<(), String> {
    let params = Params {
        dims: [accumulator.width, accumulator.height, 0, 0],
        ..Params::default()
    };
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[2],
            &params,
            &[
                (1, &accumulator.buf),
                (2, weights),
                (3, &candidate.buf),
                (4, &base.buf),
            ],
            (accumulator.width, accumulator.height),
        )?],
    )
}
/// [`composite_layer`] for an accumulator that is still the frozen base: the
/// same arithmetic, the base read from the accumulator itself.
pub(super) fn composite_layer_over_itself(
    ctx: &GpuContext,
    accumulator: &GpuImage,
    candidate: &GpuImage,
    weights: &wgpu::Buffer,
) -> Result<(), String> {
    let params = Params {
        dims: [accumulator.width, accumulator.height, 0, 0],
        ..Params::default()
    };
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[3],
            &params,
            &[(1, &accumulator.buf), (2, weights), (3, &candidate.buf)],
            (accumulator.width, accumulator.height),
        )?],
    )
}
fn apply_op(
    ctx: &GpuContext,
    source: &GpuImage,
    frame: &GpuImage,
    op: LocalOp,
    scale: DetailScale,
    place: Place,
    tone: super::tone::ToneSource<'_>,
) -> Result<(), String> {
    match op {
        LocalOp::Tone(p) => super::tone::apply(ctx, frame, p, tone)?,
        // `masks_local_ops::resolve` normalized both sliders; the CPU arm
        // reads them as they are.
        LocalOp::Clarity(p) => match masks_local_ops::clarity_mode(&p) {
            redlnx_common::ClarityMode::HybridGate => tone.clarity(
                ctx,
                frame,
                &crate::operators::basic::clarity_hybrid::params(p.texture, p.clarity),
                scale,
                place,
            )?,
            _ => ops::clarity::apply_bands_resident(ctx, frame, &p, scale, place.origin)?,
        },
        LocalOp::Dehaze(p) => {
            super::dehaze::apply(ctx, frame, &p, scale, place, tone)?;
        }
        LocalOp::Vibrance(p) => {
            if let Some(p) = ops::vibrance_saturation::resolve(p) {
                ops::vibrance_saturation::apply_resident(ctx, frame, p)?;
            }
        }
        LocalOp::NativePointColor(ref p) => {
            ops::native_point_color::apply_resident(ctx, source, frame, p)?;
        }
        LocalOp::Sharpen(p) => ops::sharpen::apply_resident(ctx, frame, &p, scale)?,
        LocalOp::Nr(l, c) => ops::nr::apply_resident(
            ctx,
            frame,
            &l,
            &c,
            scale,
            crate::operators::detail::noise_reduction::SensorNoise::fallback(),
        )?,
        LocalOp::Moire(p) => ops::moire::apply_resident(ctx, frame, p)?,
        LocalOp::Defringe(p) => {
            let statistic = super::tone::Statistic::Defringe;
            let mapped = tone.mapped(ctx, statistic)?;
            let (_, measured) =
                ops::defringe::apply_resident_mapped(ctx, frame, &p, scale, mapped.as_ref())?;
            if let Some(measured) = measured {
                tone.keep(ctx, statistic, measured, place.canvas);
            }
        }
        LocalOp::Hsl(p) => {
            if let Some(p) = ops::hsl::resolve(&p, scale, 0.0) {
                ops::hsl::apply_resident(ctx, frame, &p)?;
            }
        }
        LocalOp::Grading(p) => {
            if let Some(p) = ops::color_grading::resolve(p, 0.0) {
                ops::color_grading::apply_resident(ctx, frame, p)?;
            }
        }
        LocalOp::Grain(p) => {
            if let Some(p) = ops::grain::resolve(&p, 0.0) {
                let region = crate::frame_context::FrameRegion::new(
                    place.origin.0,
                    place.origin.1,
                    frame.width,
                    frame.height,
                );
                ops::grain::apply_resident(ctx, frame, &p.in_window(place.canvas, region))?;
            }
        }
        LocalOp::Skin(_) | LocalOp::SkinMatch(_) => unreachable!(),
    }
    Ok(())
}
