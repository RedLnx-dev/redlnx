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
// Resident Bayer CA from darktable cacorrect.c (GPL-3.0+), Martinec/Weyrich/RawTherapee.
// Only tile estimates cross the bus; the CPU oracle owns the f64 fit and evaluation.
// WGSL lacks f64: compensated tile sums retain low bits until the final f32 shifts.
// The two iterations retain all image planes on the device, ahead of hotpixels.
// The correction and the final scaling write the working mosaic in place.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

use super::super::plumbing::{self, GpuPlane, make_step_params, plane};
use crate::gpu::GpuContext;
use crate::operators::pipeline_core::bayer_ca::{self as cpu, ITERATIONS, TILE_CORE, TileEstimate};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    w: u32,
    h: u32,
    tiles_x: u32,
    tiles_y: u32,
    pattern: [u32; 4],
    wb: [f32; 4],
}

struct Pipelines {
    normalize: wgpu::ComputePipeline,
    green: wgpu::ComputePipeline,
    estimate: wgpu::ComputePipeline,
    optical: wgpu::ComputePipeline,
    correct: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
}

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES.get_or_init(ctx, || {
        let source = concat!(
            include_str!("../shaders/bayer_ca.wgsl"),
            "\n",
            include_str!("../shaders/bayer_ca_estimate.wgsl")
        );
        let shader = plumbing::module(&ctx.device, "bayer-ca", source);
        let p = |entry| plumbing::pipeline(&ctx.device, &shader, entry);
        Pipelines {
            normalize: p("normalize"),
            green: p("interpolate_green"),
            estimate: plumbing::pipeline_written_workgroup(&ctx.device, &shader, "estimate"),
            optical: p("optical"),
            correct: p("correct"),
            finish: p("finish"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

#[derive(Default)]
pub struct Metrics {
    pub readbacks: Vec<Duration>,
    pub fit: Duration,
    pub applied: usize,
    pub transfer_bytes: usize,
}

pub fn apply_resident(
    ctx: &GpuContext,
    input: &GpuPlane,
    raw: &RawLinearFrame,
) -> Result<(Option<GpuPlane>, Metrics), String> {
    let mut metrics = Metrics::default();
    if input.width as usize != raw.width || input.height as usize != raw.height {
        return Err("bayer CA plane/frame dimensions differ".into());
    }
    if !cpu::is_bayer(raw) || raw.width == 0 || raw.height == 0 {
        return Ok((None, metrics));
    }
    let Some(wb) = cpu::green_normalised_wb(raw.wb_coeffs()) else {
        return Ok((None, metrics));
    };
    let pattern: Vec<u32> = raw
        .cfa_pattern
        .as_deref()
        .unwrap()
        .bytes()
        .map(|c| match c {
            b'R' => 0,
            b'B' => 2,
            _ => 1,
        })
        .collect();
    let params = Params {
        w: input.width,
        h: input.height,
        tiles_x: input.width.div_ceil(TILE_CORE as u32),
        tiles_y: input.height.div_ceil(TILE_CORE as u32),
        pattern: pattern.try_into().unwrap(),
        wb: [wb[0], wb[1], wb[2], 1.0],
    };
    let tiles = params.tiles_x as usize * params.tiles_y as usize;
    let n = raw.width * raw.height;
    let full = (input.width, input.height);
    let pl = pipelines(ctx);
    let mosaic = GpuPlane::allocate(ctx, input.width, input.height)?;
    let green = plane(&ctx.device, n, "ca-green")?;
    let optical = plane(&ctx.device, n * 2, "ca-optical")?;
    let estimates = plane(&ctx.device, tiles * 5, "ca-estimates")?;
    let step = |p, buffers: &[(u32, &wgpu::Buffer)], size| {
        make_step_params(&ctx.device, p, &params, buffers, size)
    };
    plumbing::submit_steps(
        ctx,
        &[step(
            &pl.normalize,
            &[(1, &input.buf), (2, &mosaic.buf)],
            full,
        )?],
    )?;
    for _ in 0..ITERATIONS {
        plumbing::submit_steps(
            ctx,
            &[
                step(&pl.green, &[(1, &mosaic.buf), (3, &green)], full)?,
                step(
                    &pl.estimate,
                    &[(1, &mosaic.buf), (3, &green), (5, &estimates)],
                    (params.tiles_x * 16, params.tiles_y * 16),
                )?,
            ],
        )?;
        let started = Instant::now();
        let values = plumbing::download_plane(ctx, &estimates, tiles * 5)?;
        metrics.readbacks.push(started.elapsed());
        metrics.transfer_bytes += tiles * 5 * 4;
        let started = Instant::now();
        let estimates: Vec<_> = values
            .as_chunks::<5>()
            .0
            .iter()
            .map(|v| TileEstimate {
                shifts: [[v[0], v[1]], [v[2], v[3]]],
                weight: v[4],
            })
            .collect();
        let model =
            cpu::fit_estimates(&estimates, params.tiles_x as usize, params.tiles_y as usize);
        let Some(model) = model else {
            metrics.fit += started.elapsed();
            break;
        };
        let shifts: Vec<[f32; 4]> = (0..tiles)
            .into_par_iter()
            .map(|tile| {
                let y = tile / params.tiles_x as usize * TILE_CORE;
                let x = tile % params.tiles_x as usize * TILE_CORE;
                [
                    cpu::evaluate(&model, 0, 0, y, x),
                    cpu::evaluate(&model, 0, 1, y, x),
                    cpu::evaluate(&model, 1, 0, y, x),
                    cpu::evaluate(&model, 1, 1, y, x),
                ]
            })
            .collect();
        metrics.fit += started.elapsed();
        let shifts = plumbing::create_buffer_init_checked(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("ca-fitted-shifts"),
                contents: bytemuck::cast_slice(&shifts),
                usage: wgpu::BufferUsages::STORAGE,
            },
        )?;
        plumbing::submit_steps(
            ctx,
            &[
                step(
                    &pl.optical,
                    &[(1, &mosaic.buf), (3, &green), (4, &optical), (6, &shifts)],
                    full,
                )?,
                step(
                    &pl.correct,
                    &[(2, &mosaic.buf), (3, &green), (4, &optical), (6, &shifts)],
                    full,
                )?,
            ],
        )?;
        metrics.applied += 1;
    }
    if metrics.applied == 0 {
        return Ok((None, metrics));
    }
    plumbing::submit_steps(ctx, &[step(&pl.finish, &[(2, &mosaic.buf)], full)?])?;
    Ok((Some(mosaic), metrics))
}

pub fn apply_plane(
    ctx: &GpuContext,
    values: &[f32],
    raw: &RawLinearFrame,
) -> Result<(Vec<f32>, Metrics), String> {
    let input = GpuPlane::upload(ctx, values, raw.width as u32, raw.height as u32)?;
    let (output, metrics) = apply_resident(ctx, &input, raw)?;
    let output = output.as_ref().unwrap_or(&input);
    Ok((
        plumbing::download_plane(ctx, &output.buf, values.len())?,
        metrics,
    ))
}
