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

use super::super::plumbing::{self, GpuImage};
use crate::gpu::context::GpuContext;
use crate::operators::basic::auto_white_balance::{TILE_AXIS, TileStatistics, validate};
use crate::pipeline::LinearImage;

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

pub fn statistics(ctx: &GpuContext, image: &LinearImage) -> Result<Vec<TileStatistics>, String> {
    validate(image)?;
    let input = GpuImage::upload(ctx, image)?;
    statistics_resident(ctx, &input)
}

/// Observe a pre-develop working frame without downloading or modifying pixels.
/// The source remains available to the next resident operator.
pub fn statistics_resident(
    ctx: &GpuContext,
    input: &GpuImage,
) -> Result<Vec<TileStatistics>, String> {
    if input.width < 128 || input.height < 128 {
        return Err("Auto WB requires a preview at least 128 × 128 pixels".into());
    }
    let pipeline = PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-auto-wb",
            include_str!("../shaders/auto_white_balance.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "statistics")
    });
    // Four vec4 records per tile: only 16 KiB cross back to the host.
    let output = GpuImage::allocate(ctx, TILE_AXIS * 4, TILE_AXIS)?;
    let params = [input.width, input.height, 0_u32, 0_u32];
    let step = plumbing::make_step_params(
        &ctx.device,
        pipeline,
        &params,
        &[(1, &input.buf), (2, &output.buf)],
        (TILE_AXIS, TILE_AXIS),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    let mut result = LinearImage {
        width: TILE_AXIS * 4,
        height: TILE_AXIS,
        pixels: vec![[0.0; 3]; (TILE_AXIS * TILE_AXIS * 4) as usize],
    };
    output.download_into(ctx, &mut result)?;
    Ok(result
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|s| [s[0], s[1], s[2], s[3]])
        .collect())
}
