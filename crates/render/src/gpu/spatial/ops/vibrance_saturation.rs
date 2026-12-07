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
// GPU arm of scene-linear Vibrance + Saturation. CPU planning resolves the
// coupled chroma multipliers; the shader applies the reference Oklab formula.

use bytemuck::{Pod, Zeroable};

use crate::operators::basic::vibrance_saturation::{self, VibranceSaturationParams};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    saturation_scale: f32,
    vibrance_extra: f32,
}

impl Payload {
    pub(super) fn values(self) -> [f32; 4] {
        [self.saturation_scale, self.vibrance_extra, 0.0, 0.0]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    values: [f32; 4],
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "redlnx-gpu-vibrance-saturation",
            include_str!("../shaders/vibrance_saturation.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "vibrance_saturation")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(params: VibranceSaturationParams) -> Option<Payload> {
    if vibrance_saturation::is_identity(&params) {
        return None;
    }
    let multipliers = vibrance_saturation::chroma_multipliers(&params);
    Some(Payload {
        saturation_scale: multipliers.saturation_scale,
        vibrance_extra: multipliers.vibrance_extra,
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
        values: payload.values(),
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
    params: VibranceSaturationParams,
) -> Result<(), String> {
    let Some(payload) = resolve(params) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
