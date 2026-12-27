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
// GPU arm of the film-negative inversion. The CPU resolves the settings into
// the kernel; the shader only applies it to the resident frame.

use bytemuck::{Pod, Zeroable};

use crate::operators::basic::film_negative::Kernel;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FilmNegativeParams {
    scale: [f32; 4],
    exponent: [f32; 4],
    floor: [f32; 4],
    dims: [u32; 4],
}

// Built at the first inversion, not with the pipelines every photo needs.
static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-film-negative",
            include_str!("../shaders/film_negative.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "film_negative")
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    kernel: &Kernel,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let row = |values: [f32; 3], w: f32| [values[0], values[1], values[2], w];
    let params = FilmNegativeParams {
        scale: row(kernel.scale, kernel.gain),
        exponent: row(kernel.exponent, 0.0),
        floor: row(kernel.floor, 0.0),
        dims: [frame.width, frame.height, u32::from(kernel.monochrome), 0],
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
