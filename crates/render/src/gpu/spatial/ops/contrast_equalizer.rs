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
// Resident streaming port of the CPU contrast equalizer and shared a-trous primitive.
// Chroma precedes edge-aware luma; six B3 scales accumulate without retaining detail planes.
// One submission owns the operator up to four megapixels; past that its passes go out
// one by one, so a cancellation lands between them. Only the final passes write the
// resident frame.
// The CPU implementation remains the mathematical reference and fallback.

use bytemuck::{Pod, Zeroable};

use crate::color::{LUMA_B, LUMA_G, LUMA_R};
use crate::operators::basic::contrast_equalizer::{
    ACTIVE_EPS, ContrastEqualizerParams, EDGE_ACTIVITY, LUMA_EDGE_SIGMA, NUM_SCALES,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassStep, make_step_params, plane};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    params: ContrastEqualizerParams,
}

pub(crate) fn resolve(params: ContrastEqualizerParams) -> Option<Payload> {
    (!params.is_identity()).then_some(Payload { params })
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    luma: [f32; 4],
    gains: [f32; 4],
}

struct Pipelines {
    init_chroma: wgpu::ComputePipeline,
    chroma_horizontal: wgpu::ComputePipeline,
    chroma_vertical: wgpu::ComputePipeline,
    compose_chroma: wgpu::ComputePipeline,
    init_luma: wgpu::ComputePipeline,
    luma_horizontal: wgpu::ComputePipeline,
    luma_vertical: wgpu::ComputePipeline,
    compose_luma: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = super::colour_shader::module(
            &ctx.device,
            "redlnx-gpu-contrast-equalizer",
            include_str!("../shaders/contrast_equalizer.wgsl"),
        );
        let pipeline = |entry| plumbing::pipeline(&ctx.device, &module, entry);
        Pipelines {
            init_chroma: pipeline("init_chroma"),
            chroma_horizontal: pipeline("chroma_horizontal"),
            chroma_vertical: pipeline("chroma_vertical"),
            compose_chroma: pipeline("compose_chroma"),
            init_luma: pipeline("init_luma"),
            luma_horizontal: pipeline("luma_horizontal"),
            luma_vertical: pipeline("luma_vertical"),
            compose_luma: pipeline("compose_luma"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &ContrastEqualizerParams,
) -> Result<(), String> {
    let Some(payload) = resolve(*params) else {
        return Ok(());
    };
    if image.pixels.is_empty() {
        return Ok(());
    }
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident_payload(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}

pub fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &ContrastEqualizerParams,
) -> Result<(), String> {
    let Some(payload) = resolve(*params) else {
        return Ok(());
    };
    apply_resident_payload(ctx, frame, payload)
}

pub(crate) fn apply_resident_payload(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    let steps = build_steps(ctx, frame, payload)?;
    plumbing::submit_steps(ctx, &steps)
}

pub(crate) fn apply_resident_payload_cancellable(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<bool, String> {
    if should_abort() {
        return Ok(false);
    }
    let steps = build_steps(ctx, frame, payload)?;
    if steps.is_empty() {
        return Ok(!should_abort());
    }
    plumbing::submit_steps_cancellable(ctx, &steps, should_abort)
}

/// The regional support: each B3 scale reaches two taps of its step across
/// and down (clamped, no decimation), the scales chain within a family, and
/// the chroma family composes into the frame before the luma family reads it.
pub(crate) fn region_halo(payload: Payload) -> u32 {
    let family = 2 * ((1u32 << NUM_SCALES) - 1);
    let chroma = u32::from(band_active(&payload.params.chroma));
    let luma = u32::from(band_active(&payload.params.luma) || band_active(&payload.params.edge));
    family * (chroma + luma)
}

fn band_active(gains: &[f32; NUM_SCALES]) -> bool {
    gains.iter().any(|gain| (gain - 1.0).abs() > ACTIVE_EPS)
}

fn pass_params(frame: &GpuImage, step: u32, gains: [f32; 2], channel: u32) -> Params {
    Params {
        dims: [frame.width, frame.height, step, channel],
        luma: [
            LUMA_R,
            LUMA_G,
            LUMA_B,
            1.0 / (2.0 * LUMA_EDGE_SIGMA * LUMA_EDGE_SIGMA),
        ],
        gains: [gains[0], gains[1], EDGE_ACTIVITY, 0.0],
    }
}

fn build_steps(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<Vec<PassStep>, String> {
    let n = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .ok_or_else(|| "contrast_eq pixel count overflow".to_owned())?;
    if n == 0 {
        return Ok(Vec::new());
    }
    let rgba_len = n
        .checked_mul(4)
        .ok_or_else(|| "contrast_eq state size overflow".to_owned())?;
    let rg_len = n
        .checked_mul(2)
        .ok_or_else(|| "contrast_eq horizontal size overflow".to_owned())?;
    let state_a = plane(&ctx.device, rgba_len, "contrast-eq-state-a")?;
    let state_b = plane(&ctx.device, rgba_len, "contrast-eq-state-b")?;
    let horizontal = plane(&ctx.device, rg_len, "contrast-eq-horizontal")?;
    let own = pipelines(ctx);
    let mut steps = Vec::with_capacity(2 * (2 * NUM_SCALES + 2));

    if band_active(&payload.params.chroma) {
        // Cb, then Cr: each composes its own channel and keeps luma and the other.
        for channel in 0..2 {
            push_family(
                &mut steps,
                ctx,
                frame,
                &state_a,
                &state_b,
                &horizontal,
                FamilyPipelines {
                    init: &own.init_chroma,
                    horizontal: &own.chroma_horizontal,
                    vertical: &own.chroma_vertical,
                    compose: &own.compose_chroma,
                },
                &payload.params.chroma,
                &[1.0; NUM_SCALES],
                channel,
            )?;
        }
    }
    if band_active(&payload.params.luma) || band_active(&payload.params.edge) {
        push_family(
            &mut steps,
            ctx,
            frame,
            &state_a,
            &state_b,
            &horizontal,
            FamilyPipelines {
                init: &own.init_luma,
                horizontal: &own.luma_horizontal,
                vertical: &own.luma_vertical,
                compose: &own.compose_luma,
            },
            &payload.params.luma,
            &payload.params.edge,
            0,
        )?;
    }
    Ok(steps)
}

#[derive(Clone, Copy)]
struct FamilyPipelines {
    init: &'static wgpu::ComputePipeline,
    horizontal: &'static wgpu::ComputePipeline,
    vertical: &'static wgpu::ComputePipeline,
    compose: &'static wgpu::ComputePipeline,
}

#[allow(clippy::too_many_arguments)]
fn push_family(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    state_a: &wgpu::Buffer,
    state_b: &wgpu::Buffer,
    horizontal: &wgpu::Buffer,
    pipelines: FamilyPipelines,
    gains: &[f32; NUM_SCALES],
    edge_gains: &[f32; NUM_SCALES],
    channel: u32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    steps.push(make_step_params(
        &ctx.device,
        pipelines.init,
        &pass_params(frame, 0, [1.0, 1.0], channel),
        &[(1, &frame.buf), (3, state_a)],
        dims,
    )?);
    for scale in 0..NUM_SCALES {
        let (source, destination) = if scale % 2 == 0 {
            (state_a, state_b)
        } else {
            (state_b, state_a)
        };
        let params = pass_params(
            frame,
            1u32 << scale,
            [gains[scale], edge_gains[scale]],
            channel,
        );
        steps.push(make_step_params(
            &ctx.device,
            pipelines.horizontal,
            &params,
            &[(2, source), (4, horizontal)],
            dims,
        )?);
        steps.push(make_step_params(
            &ctx.device,
            pipelines.vertical,
            &params,
            &[(2, source), (3, destination), (5, horizontal)],
            dims,
        )?);
    }
    let final_state = if NUM_SCALES.is_multiple_of(2) {
        state_a
    } else {
        state_b
    };
    steps.push(make_step_params(
        &ctx.device,
        pipelines.compose,
        &pass_params(frame, 0, [1.0, 1.0], channel),
        &[(1, &frame.buf), (2, final_state)],
        dims,
    )?);
    Ok(())
}
