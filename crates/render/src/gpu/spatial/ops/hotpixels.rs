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
// Resident CFA hotpixel removal, in the caller's pre-demosaic order.
// darktable hotpixels.c (GPL-3.0+), darktable contributors; CPU remains the oracle.
// Detection reads an immutable plane; a separate dispatch publishes replacements.
// Only the fix counter crosses the bus, for the stage's diagnostics.

use std::time::{Duration, Instant};

use super::super::plumbing::{self, GpuPlane, PassParams, make_step_params, plane};
use crate::gpu::GpuContext;
use crate::operators::hotpixels::{STRENGTH, THRESHOLD};

struct Pipelines {
    detect: wgpu::ComputePipeline,
    apply: wgpu::ComputePipeline,
}

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES.get_or_init(ctx, || {
        let shader = plumbing::module(
            &ctx.device,
            "hotpixels",
            include_str!("../shaders/hotpixels.wgsl"),
        );
        Pipelines {
            detect: plumbing::pipeline(&ctx.device, &shader, "detect"),
            apply: plumbing::pipeline(&ctx.device, &shader, "apply"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

pub struct Outcome {
    pub fixes: usize,
    pub readback: Duration,
}

pub fn apply_resident(
    ctx: &GpuContext,
    input: &GpuPlane,
    cfa: &rawler::CFA,
) -> Result<Outcome, String> {
    if input.width < 5 || input.height < 5 {
        return Ok(Outcome {
            fixes: 0,
            readback: Duration::ZERO,
        });
    }
    let pl = pipelines(ctx);
    let offsets: Vec<[i32; 2]> = if cfa.width <= 2 && cfa.height <= 2 {
        vec![[-2, 0], [2, 0], [0, -2], [0, 2]]
    } else {
        crate::operators::hotpixels::same_colour_offsets(cfa)
            .ok_or("hotpixels: unsupported CFA neighbourhood")?
            .into_iter()
            .flatten()
            .flatten()
            .map(|(dx, dy)| [i32::from(dx), i32::from(dy)])
            .collect()
    };
    let offsets = plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("hotpixel-neighbours"),
            contents: bytemuck::cast_slice(&offsets),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let params = PassParams {
        w: input.width,
        h: input.height,
        s: cfa.width as u32,
        radius: cfa.height as u32,
        f0: THRESHOLD,
        f1: STRENGTH / 2.0,
        ..PassParams::default()
    };
    let fixes = plane(
        &ctx.device,
        input.width as usize * input.height as usize,
        "hotpixel-fixes",
    )?;
    let count = plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("hotpixel-count"),
            contents: bytemuck::bytes_of(&0_u32),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        },
    )?;
    let size = (input.width, input.height);
    let steps = [
        make_step_params(
            &ctx.device,
            &pl.detect,
            &params,
            &[(1, &input.buf), (2, &fixes), (3, &count), (4, &offsets)],
            size,
        )?,
        make_step_params(
            &ctx.device,
            &pl.apply,
            &params,
            &[(1, &input.buf), (2, &fixes)],
            size,
        )?,
    ];
    plumbing::submit_steps(ctx, &steps)?;
    let started = Instant::now();
    let tally = plumbing::download_plane(ctx, &count, 1)?;
    Ok(Outcome {
        fixes: tally[0].to_bits() as usize,
        readback: started.elapsed(),
    })
}

pub fn apply_plane(
    ctx: &GpuContext,
    values: &[f32],
    width: u32,
    height: u32,
    cfa: &rawler::CFA,
) -> Result<(Vec<f32>, Outcome), String> {
    let input = GpuPlane::upload(ctx, values, width, height)?;
    let outcome = apply_resident(ctx, &input, cfa)?;
    Ok((
        plumbing::download_plane(ctx, &input.buf, values.len())?,
        outcome,
    ))
}
