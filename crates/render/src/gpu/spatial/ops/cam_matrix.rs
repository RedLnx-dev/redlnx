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
// wgpu compute port of `operators::demosaic::apply_colour_matrix` — the tail of
// the resident CFA stage, and the only always-active develop row between the
// demosaic and the chain. Without it the stage would have to read the frame
// back for one per-pixel matrix and upload it again.
// The CPU operator stays the reference; shader in shaders/cam_matrix.wgsl.

use bytemuck::{Pod, Zeroable};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct CamParams {
    r0: [f32; 4],
    r1: [f32; 4],
    r2: [f32; 4],
    w: u32,
    h: u32,
    pad0: u32,
    pad1: u32,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-cam-matrix",
            include_str!("../shaders/cam_matrix.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "cam_to_working")
    })
}

/// In-place on the resident frame: camera RGB -> working space, then the
/// scene-grey gain. `cam_to_working` and `gain` are resolved by the CPU seam
/// and passed through unchanged — nothing about the camera is decided here.
pub fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    cam_to_working: &[[f32; 3]; 3],
    gain: f32,
) -> Result<(), String> {
    apply_resident_compressing(ctx, frame, cam_to_working, gain, true)
}

/// [`apply_resident`], with the reference gamut compression only when
/// `compress`: a rendered source is not compressed, as the CPU row leaves it
/// (`demosaic::apply_colour_matrix`).
pub(crate) fn apply_resident_compressing(
    ctx: &GpuContext,
    frame: &GpuImage,
    cam_to_working: &[[f32; 3]; 3],
    gain: f32,
    compress: bool,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let row = |r: usize, w: f32| {
        [
            cam_to_working[r][0],
            cam_to_working[r][1],
            cam_to_working[r][2],
            w,
        ]
    };
    let params = CamParams {
        r0: row(0, gain),
        r1: row(1, 0.0),
        r2: row(2, 0.0),
        w: frame.width,
        h: frame.height,
        pad0: u32::from(compress),
        pad1: 0,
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
