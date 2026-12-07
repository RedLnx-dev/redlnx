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
// Pairwise device reductions bound each invocation's work independently of
// image size. Consumers receive a scalar buffer without a host synchronization.

use super::weights::Params;
use crate::gpu::{context::GpuContext, spatial::plumbing};
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 2]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 2] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-reduction",
            include_str!("../../shaders/masks_reduction.wgsl"),
        );
        ["edge", "sum"].map(|name| plumbing::pipeline(&ctx.device, &module, name))
    })
}
pub(crate) fn inverse_mean_edge(
    ctx: &GpuContext,
    a: &wgpu::Buffer,
    n: usize,
    k: f32,
) -> Result<wgpu::Buffer, String> {
    let mut count = u32::try_from(n).map_err(|_| "reduction count overflow")?;
    let mut current = plumbing::plane(&ctx.device, n.div_ceil(256), "mask-reduction")?;
    let mut p = Params {
        dims: [count, 0, 0, 0],
        a: [k, n as f32, 0.0, 0.0],
        ..Params::default()
    };
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[0],
            &p,
            &[(1, a), (3, &current)],
            (count.div_ceil(256), 1),
        )?],
    )?;
    count = count.div_ceil(256);
    loop {
        let next = plumbing::plane(&ctx.device, count.div_ceil(256) as usize, "mask-reduction")?;
        p.dims[0] = count;
        p.dims[1] = u32::from(count <= 256);
        plumbing::submit_steps(
            ctx,
            &[plumbing::make_step_params(
                &ctx.device,
                &pipelines(ctx)[1],
                &p,
                &[(1, &current), (3, &next)],
                (count.div_ceil(256), 1),
            )?],
        )?;
        if count <= 256 {
            return Ok(next.into_buffer());
        }
        current = next;
        count = count.div_ceil(256);
    }
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
