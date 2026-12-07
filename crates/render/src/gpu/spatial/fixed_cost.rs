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
// Fixed cost of a dispatch and of a submit: the term `chain_cost` declares it
// does not model, and the one that decides a run's verdict at the interactive
// tiers, where the frame is 0.27-2.80 MP and the per-pixel side is small.
// Measured is the host side — uniform allocation and its error-scope
// round-trips per step, encoder and submit per batch. The kernel writes
// nothing, so no number here is a throughput. Harness only (`render-audit`).

use std::time::Instant;

use super::plumbing::{PassParams, make_step, module, pipeline, plane, submit_steps};
use crate::gpu::context::{self, GpuContext};

/// Reads the uniform and writes only under a condition the host never sets, so
/// both bindings stay in the entry point's auto-derived layout while the
/// dispatch does no memory traffic.
const NOOP_WGSL: &str = r#"
struct Params {
    w: u32, h: u32, dw: u32, dh: u32,
    s: u32, radius: u32, pad0: u32, pad1: u32,
    f0: f32, f1: f32, f2: f32, f3: f32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> data: array<f32>;

@compute @workgroup_size(16, 16)
fn noop(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (params.s == 0xffffffffu) {
        data[gid.x] = params.f0;
    }
}
"#;

static NOOP: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn noop_pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    NOOP.get_or_init(ctx, || {
        let module = module(&ctx.device, "redlnx-fixed-cost", NOOP_WGSL);
        pipeline(&ctx.device, &module, "noop")
    })
}

/// One point of the sweep: a dispatch grid and a run length.
#[derive(Clone, Copy)]
pub struct Cell {
    pub width: u32,
    pub height: u32,
    pub steps: usize,
}

/// Medians, not means: one scheduler pre-emption moves a mean by more than the
/// quantity measured. `total_p90_us` carries the tail, so a stable median is
/// never read as a stable cost.
pub struct FixedCostSample {
    pub cell: Cell,
    pub build_us: f64,
    pub submit_us: f64,
    pub total_p90_us: f64,
}

/// Sample every cell `iters` times. A cell inherits what its predecessor left
/// on the device, and a fixed walk order — a plain rotation included — pins the
/// same predecessor on it forever; a per-iteration co-prime stride permutes it.
pub fn sweep(
    ctx: &GpuContext,
    cells: &[Cell],
    iters: usize,
) -> Result<Vec<FixedCostSample>, String> {
    /// Un-sampled leading iterations: shader compilation and first-touch
    /// allocation are not per-dispatch costs.
    const WARMUP: usize = 8;

    let pipeline = noop_pipeline(ctx);
    let mut planes: Vec<((u32, u32), wgpu::Buffer)> = Vec::new();
    for cell in cells {
        let key = (cell.width, cell.height);
        if planes.iter().any(|(dims, _)| *dims == key) {
            continue;
        }
        let buffer = plane(
            &ctx.device,
            (cell.width as usize) * (cell.height as usize),
            "redlnx-fixed-cost-plane",
        )?;
        planes.push((key, buffer.into_buffer()));
    }

    let mut build: Vec<Vec<f64>> = vec![Vec::with_capacity(iters); cells.len()];
    let mut submit: Vec<Vec<f64>> = vec![Vec::with_capacity(iters); cells.len()];
    let strides = coprime_strides(cells.len());
    for iteration in 0..(WARMUP + iters) {
        let stride = strides[iteration % strides.len()];
        for position in 0..cells.len() {
            let index = (iteration + position * stride) % cells.len();
            let cell = &cells[index];
            let buffer = &planes
                .iter()
                .find(|(dims, _)| *dims == (cell.width, cell.height))
                .expect("every cell has its plane")
                .1;
            let (built, submitted) = sample(ctx, pipeline, cell, buffer)?;
            if iteration >= WARMUP {
                build[index].push(built);
                submit[index].push(submitted);
            }
        }
    }

    Ok(cells
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let totals: Vec<f64> = build[index]
                .iter()
                .zip(&submit[index])
                .map(|(build, submit)| build + submit)
                .collect();
            FixedCostSample {
                cell: *cell,
                build_us: quantile(std::mem::take(&mut build[index]), 0.5),
                submit_us: quantile(std::mem::take(&mut submit[index]), 0.5),
                total_p90_us: quantile(totals, 0.9),
            }
        })
        .collect())
}

/// One (build, submit) pair in microseconds. The queue drains outside both
/// timed regions: a loop that never waits builds a backlog whose back-pressure
/// lands on a later submit — the render meets the card at the readback instead.
fn sample(
    ctx: &GpuContext,
    pipeline: &'static wgpu::ComputePipeline,
    cell: &Cell,
    buffer: &wgpu::Buffer,
) -> Result<(f64, f64), String> {
    let params = PassParams::plane(cell.width, cell.height);
    let started = Instant::now();
    let mut batch = Vec::with_capacity(cell.steps);
    for _ in 0..cell.steps {
        batch.push(make_step(
            &ctx.device,
            pipeline,
            params,
            &[(1, buffer)],
            (cell.width, cell.height),
        )?);
    }
    let built = started.elapsed().as_secs_f64() * 1e6;
    let started = Instant::now();
    submit_steps(ctx, &batch)?;
    let submitted = started.elapsed().as_secs_f64() * 1e6;
    context::wait_for_device(&ctx.device)?;
    Ok((built, submitted))
}

/// Strides that generate a full permutation of `len` cells, in ascending order.
fn coprime_strides(len: usize) -> Vec<usize> {
    let strides: Vec<usize> = (1..len.max(2)).filter(|s| gcd(*s, len) == 1).collect();
    if strides.is_empty() { vec![1] } else { strides }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn quantile(mut samples: Vec<f64>, q: f64) -> f64 {
    samples.sort_by(f64::total_cmp);
    let index = ((samples.len() - 1) as f64 * q).round() as usize;
    samples[index]
}
