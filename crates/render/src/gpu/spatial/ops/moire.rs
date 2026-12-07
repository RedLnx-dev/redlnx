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
use crate::gpu::{
    context::GpuContext,
    spatial::{GpuImage, plumbing},
};
use crate::operators::detail::moire::MoireParams;
use bytemuck::{Pod, Zeroable};
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    controls: [f32; 4],
}
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 2]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 2] {
    PIPELINES.get_or_init(ctx, || {
        let m = plumbing::module(&ctx.device, "moire", include_str!("../shaders/moire.wgsl"));
        ["median_chroma", "mean_reconstruct"].map(|e| plumbing::pipeline(&ctx.device, &m, e))
    })
}
pub fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
pub fn scratch_bytes(width: u32, height: u32) -> u64 {
    u64::from(width) * u64::from(height) * 8
}
pub fn apply_resident(ctx: &GpuContext, frame: &GpuImage, p: MoireParams) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let chroma = plumbing::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("moire-chroma-median"),
            size: scratch_bytes(frame.width, frame.height),
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        },
    )?;
    let params = Params {
        dims: [frame.width, frame.height, 0, 0],
        controls: [p.strength, p.luma[0], p.luma[1], p.luma[2]],
    };
    let dims = (frame.width, frame.height);
    let steps = [
        plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[0],
            &params,
            &[(1, &frame.buf), (2, &chroma)],
            dims,
        )?,
        plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[1],
            &params,
            &[(1, &frame.buf), (2, &chroma)],
            dims,
        )?,
    ];
    plumbing::submit_steps(ctx, &steps)
}
