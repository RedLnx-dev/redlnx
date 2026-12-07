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
// Shared GPU gather for bloom and halation. It mirrors
// `operators::effect::glow_common`: encoded luma past the Levels black point
// is gathered before the common Gaussian low-pass, with optional pre-blur
// source weighting for halation.
// The composition module is shared, with thin entry points for its two layouts.

use bytemuck::{Pod, Zeroable};

use crate::color::{LUMA_B, LUMA_G, LUMA_R};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlowParams {
    dims: [u32; 4],
    controls: [f32; 4],
    luma: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ComposeParams {
    dims: [u32; 4],
    factors: [f32; 4],
    scale: [f32; 4],
}

struct GatherPipelines {
    gather: wgpu::ComputePipeline,
    gather_rgb: wgpu::ComputePipeline,
    spill: wgpu::ComputePipeline,
}

static GATHER_PIPELINES: crate::gpu::context::DeviceCell<GatherPipelines> =
    crate::gpu::context::DeviceCell::new();

struct ComposePipelines {
    screen: wgpu::ComputePipeline,
    screen_rgb: wgpu::ComputePipeline,
    soften: wgpu::ComputePipeline,
}

static COMPOSE_PIPELINES: crate::gpu::context::DeviceCell<ComposePipelines> =
    crate::gpu::context::DeviceCell::new();

fn gather_pipelines(ctx: &GpuContext) -> &'static GatherPipelines {
    GATHER_PIPELINES.get_or_init(ctx, || {
        let source = [
            include_str!("../shaders/effect_recipe.wgsl"),
            "\n",
            include_str!("../shaders/glow.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "redlnx-gpu-glow-gather", &source);
        GatherPipelines {
            gather: plumbing::pipeline(&ctx.device, &module, "gather"),
            gather_rgb: plumbing::pipeline(&ctx.device, &module, "gather_rgb"),
            spill: plumbing::pipeline(&ctx.device, &module, "spill"),
        }
    })
}

fn compose_pipelines(ctx: &GpuContext) -> &'static ComposePipelines {
    COMPOSE_PIPELINES.get_or_init(ctx, || {
        let source = [
            include_str!("../shaders/effect_recipe.wgsl"),
            "\n",
            include_str!("../shaders/glow_compose.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "redlnx-gpu-glow-compose", &source);
        ComposePipelines {
            screen: plumbing::pipeline(&ctx.device, &module, "compose_screen"),
            screen_rgb: plumbing::pipeline(&ctx.device, &module, "compose_screen_rgb"),
            soften: plumbing::pipeline(&ctx.device, &module, "compose_soften"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = gather_pipelines(ctx);
    let _ = compose_pipelines(ctx);
}

/// Screen `plane` over the frame at opacity `gain`, tinted per channel, in
/// exposure-shifted opRGB for `exposure_ev`.
pub(super) fn push_screen_compose(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    plane: &wgpu::Buffer,
    gain: f32,
    tint: [f32; 3],
    exposure_ev: f32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let ev = crate::operators::effect::recipe::ev_gain(exposure_ev);
    let params = ComposeParams {
        dims: [dims.0, dims.1, 0, 0],
        factors: [gain, tint[1], tint[2], tint[0]],
        scale: [ev, 1.0 / ev, 0.0, 0.0],
    };
    steps.push(make_step_params(
        &ctx.device,
        &compose_pipelines(ctx).screen,
        &params,
        &[(1, &frame.buf), (2, plane)],
        dims,
    )?);
    Ok(())
}

/// Screen a three-plane chromatic glow over the frame at opacity `gain`, in
/// exposure-shifted opRGB for `exposure_ev`.
pub(super) fn push_screen_rgb_compose(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    planes: &wgpu::Buffer,
    gain: f32,
    exposure_ev: f32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let ev = crate::operators::effect::recipe::ev_gain(exposure_ev);
    let params = ComposeParams {
        dims: [dims.0, dims.1, 0, 0],
        factors: [gain, 1.0, 1.0, 1.0],
        scale: [ev, 1.0 / ev, 0.0, 0.0],
    };
    steps.push(make_step_params(
        &ctx.device,
        &compose_pipelines(ctx).screen_rgb,
        &params,
        &[(1, &frame.buf), (3, planes)],
        dims,
    )?);
    Ok(())
}

pub(super) fn push_soften_compose(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    planes: &wgpu::Buffer,
    mix: f32,
    exposure_ev: f32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let ev = crate::operators::effect::recipe::ev_gain(exposure_ev);
    let params = ComposeParams {
        dims: [dims.0, dims.1, 0, 0],
        factors: [mix, 0.0, 0.0, 0.0],
        scale: [ev, 1.0 / ev, 0.0, 0.0],
    };
    steps.push(make_step_params(
        &ctx.device,
        &compose_pipelines(ctx).soften,
        &params,
        &[(1, &frame.buf), (3, planes)],
        dims,
    )?);
    Ok(())
}

/// The CPU reference's glow sigma on `canvas` (one formula for both arms).
pub(super) fn sigma(canvas: (u32, u32), size: f32) -> f32 {
    crate::operators::effect::glow_common::glow_sigma(canvas, size)
}

pub(super) fn push_luma(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    luma: &wgpu::Buffer,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    steps.push(make_step(
        &ctx.device,
        &plumbing::pipelines(ctx).luma_from_rgba,
        PassParams {
            f0: LUMA_R,
            f1: LUMA_G,
            f2: LUMA_B,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &frame.buf), (4, luma)],
        dims,
    )?);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_gather(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    dims: (u32, u32),
    luma: &wgpu::Buffer,
    weight: Option<&wgpu::Buffer>,
    source: &wgpu::Buffer,
    threshold: f32,
    exposure_ev: f32,
) -> Result<(), String> {
    let has_weight = weight.is_some();
    let weight = weight.unwrap_or(luma);
    let ev = crate::operators::effect::recipe::ev_gain(exposure_ev);
    let params = GlowParams {
        dims: [dims.0, dims.1, u32::from(has_weight), 0],
        controls: [
            threshold.clamp(0.0, 100.0) * 0.01,
            crate::operators::effect::halation::LIVE_HIGHLIGHT_WEIGHT,
            0.0,
            ev,
        ],
        luma: [LUMA_R, LUMA_G, LUMA_B, 0.0],
    };
    steps.push(make_step_params(
        &ctx.device,
        &gather_pipelines(ctx).gather,
        &params,
        &[(1, luma), (2, weight), (3, source)],
        dims,
    )?);
    Ok(())
}

/// Chromatic RGB highlight gather into a three-plane packed buffer for Bloom.
pub(super) fn push_gather_rgb(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    frame: &GpuImage,
    planes: &wgpu::Buffer,
    threshold: f32,
    chroma_keep: f32,
    exposure_ev: f32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let ev = crate::operators::effect::recipe::ev_gain(exposure_ev);
    let params = GlowParams {
        dims: [dims.0, dims.1, 0, 0],
        controls: [threshold.clamp(0.0, 100.0) * 0.01, 0.0, 0.0, ev],
        luma: [LUMA_R, LUMA_G, LUMA_B, chroma_keep],
    };
    steps.push(make_step_params(
        &ctx.device,
        &gather_pipelines(ctx).gather_rgb,
        &params,
        &[(3, planes), (4, &frame.buf)],
        dims,
    )?);
    Ok(())
}

/// `out` = the gathered `light` less its blurred `glow`, at `gain`.
pub(super) fn push_spill(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    dims: (u32, u32),
    light: &wgpu::Buffer,
    glow: &wgpu::Buffer,
    out: &wgpu::Buffer,
    gain: f32,
) -> Result<(), String> {
    let params = GlowParams {
        dims: [dims.0, dims.1, 0, 0],
        controls: [0.0, 0.0, gain, 0.0],
        luma: [LUMA_R, LUMA_G, LUMA_B, 0.0],
    };
    steps.push(make_step_params(
        &ctx.device,
        &gather_pipelines(ctx).spill,
        &params,
        &[(1, light), (2, glow), (3, out)],
        dims,
    )?);
    Ok(())
}
