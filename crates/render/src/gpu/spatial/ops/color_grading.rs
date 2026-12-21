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
// GPU arm of Color Grading. CPU planning resolves wheel directions, strengths,
// and the zone tables; the shader interpolates them at each pixel's Oklab L.

use bytemuck::{Pod, Zeroable};

use crate::operators::colour::color_grading::{self, ColorGradingParams, GradingPlan, KNOTS};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

/// `ColorGradingParams` of `colour_ops.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct Tables {
    pushes: [[f32; 4]; 4],
    chroma: [[f32; 4]; KNOTS],
    luma_add: [[f32; 4]; KNOTS],
    luma_scale: [[f32; 4]; KNOTS],
    exposure: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    tables: Tables,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    tables: Tables,
}

impl Payload {
    pub(super) fn tables(self) -> Tables {
        self.tables
    }
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "redlnx-gpu-color-grading",
            include_str!("../shaders/color_grading.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "color_grading")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

/// `exposure_ev` is the Exposure slider, as `color_grading::apply_after_exposure`.
pub(crate) fn resolve(params: ColorGradingParams, exposure_ev: f32) -> Option<Payload> {
    resolve_with_skin(params, exposure_ev, 0.0)
}

/// Like [`resolve`], modulated by `skin_percent` (`ColoristSettings::skin` in `-100..=100`).
pub(crate) fn resolve_with_skin(
    params: ColorGradingParams,
    exposure_ev: f32,
    skin_percent: f32,
) -> Option<Payload> {
    if color_grading::is_identity(&params) {
        return None;
    }
    let plan = GradingPlan::resolve(&params)
        .after_exposure(exposure_ev)
        .with_skin_guard(skin_percent);
    Some(Payload {
        tables: Tables {
            pushes: plan.pushes,
            chroma: plan.chroma,
            luma_add: plan.luma_add,
            luma_scale: plan.luma_scale,
            exposure: plan.exposure,
        },
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let params = Params {
        dims: [frame.width, frame.height, 0, 0],
        tables: payload.tables,
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: ColorGradingParams,
) -> Result<(), String> {
    let Some(payload) = resolve(params, 0.0) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
