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
// Reference parity and GPU-completion timing for the vertical box kernels.
// Product routing and hardware policy remain outside this audit-only module.

use std::time::Instant;

use wgpu::util::BufferInitDescriptor;

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing::{self, GpuPlane, PassParams};

const WARMUP_SAMPLES: usize = 3;

const SIZES: [BoxVSize; 5] = [
    BoxVSize {
        label: "640",
        width: 640,
        height: 426,
    },
    BoxVSize {
        label: "1280",
        width: 1280,
        height: 853,
    },
    BoxVSize {
        label: "2048",
        width: 2048,
        height: 1365,
    },
    BoxVSize {
        label: "24MP",
        width: 6000,
        height: 4000,
    },
    BoxVSize {
        label: "45MP",
        width: 8256,
        height: 5504,
    },
];

#[derive(Clone, Copy, Debug)]
pub struct BoxVSize {
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct BoxVMeasurement {
    pub size: BoxVSize,
    pub radius: u32,
    pub samples: usize,
    pub tap_p50_ms: f64,
    pub running_p50_ms: f64,
}

impl BoxVMeasurement {
    pub fn speedup(&self) -> f64 {
        self.tap_p50_ms / self.running_p50_ms
    }
}

pub fn measure(
    ctx: &GpuContext,
    radius: u32,
    samples: usize,
) -> Result<Vec<BoxVMeasurement>, String> {
    if samples == 0 {
        return Err("box-v audit requires at least one sample".to_owned());
    }
    let mut measurements = Vec::with_capacity(SIZES.len());
    for size in SIZES {
        let source = GpuPlane::allocate(ctx, size.width, size.height)?;
        let destination = GpuPlane::allocate(ctx, size.width, size.height)?;
        let params = PassParams {
            radius,
            ..PassParams::plane(size.width, size.height)
        };
        let pipelines = plumbing::pipelines(ctx);
        let tap = BenchPass::new(
            ctx,
            &pipelines.box_v,
            &params,
            &source.buf,
            &destination.buf,
            (size.width.div_ceil(16), size.height.div_ceil(16)),
        )?;
        let running = BenchPass::new(
            ctx,
            &pipelines.box_v_running,
            &params,
            &source.buf,
            &destination.buf,
            (size.width.div_ceil(64), size.height.div_ceil(64)),
        )?;
        measurements.push(BoxVMeasurement {
            size,
            radius,
            samples,
            tap_p50_ms: median(timed(ctx, &tap, samples)?),
            running_p50_ms: median(timed(ctx, &running, samples)?),
        });
    }
    Ok(measurements)
}

struct BenchPass<'a> {
    pipeline: &'a wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    groups: (u32, u32),
}

impl<'a> BenchPass<'a> {
    fn new(
        ctx: &GpuContext,
        pipeline: &'a wgpu::ComputePipeline,
        params: &PassParams,
        source: &wgpu::Buffer,
        destination: &wgpu::Buffer,
        groups: (u32, u32),
    ) -> Result<Self, String> {
        let uniform = plumbing::create_buffer_init_checked(
            &ctx.device,
            &BufferInitDescriptor {
                label: Some("redlnx-box-v-audit-params"),
                contents: bytemuck::bytes_of(params),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        )?;
        let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("redlnx-box-v-audit-bind"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: destination.as_entire_binding(),
                },
            ],
        });
        Ok(Self {
            pipeline,
            bind,
            groups,
        })
    }
}

fn timed(ctx: &GpuContext, pass: &BenchPass<'_>, samples: usize) -> Result<Vec<f64>, String> {
    for _ in 0..WARMUP_SAMPLES {
        submit(ctx, pass);
        crate::gpu::context::wait_for_device(&ctx.device)?;
    }
    let samples = (0..samples)
        .map(|_| {
            let started = Instant::now();
            submit(ctx, pass);
            crate::gpu::context::wait_for_device(&ctx.device)
                .map(|()| started.elapsed().as_secs_f64() * 1000.0)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(samples)
}

fn submit(ctx: &GpuContext, step: &BenchPass<'_>) {
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-box-v-audit-encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("redlnx-box-v-audit-pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(step.pipeline);
        pass.set_bind_group(0, &step.bind, &[]);
        pass.dispatch_workgroups(step.groups.0, step.groups.1, 1);
    }
    ctx.queue.submit(std::iter::once(encoder.finish()));
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}
