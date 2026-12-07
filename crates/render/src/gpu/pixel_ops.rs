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
// GPU dispatcher for the five pixel-wise operators of the `pixel_ops.wgsl`
// kernel: pack to padded RGBA32Float, upload, one compute pass, read back.
// Not used by the render pipeline.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use crate::gpu::spatial::plumbing;
use crate::pipeline::LinearImage;

use super::context::{self, GpuContext};

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct PixelOpsParams {
    pub ev_factor: f32,
    pub wb_r: f32,
    pub wb_g: f32,
    pub wb_b: f32,
    pub contrast: f32,
    pub whites: f32,
    pub blacks: f32,
    /// ACES pre-scale. Set to 0 to disable the tone map (caller may want
    /// a different final transform).
    pub tone_map_scale: f32,
}

impl Default for PixelOpsParams {
    fn default() -> Self {
        Self {
            ev_factor: 1.0,
            wb_r: 1.0,
            wb_g: 1.0,
            wb_b: 1.0,
            contrast: 0.0,
            whites: 0.0,
            blacks: 0.0,
            tone_map_scale: 0.6,
        }
    }
}

/// Returns true if the GPU pass ran; false if it bailed and the caller
/// should fall back to the CPU implementations.
pub fn run_pixel_passes(image: &mut LinearImage, params: &PixelOpsParams) -> bool {
    if context::try_init().is_none() {
        return false;
    }
    let Some(ctx) = context::current() else {
        return false;
    };
    match dispatch(&ctx, image, params) {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!("render gpu: pixel ops dispatch failed ({err}), falling back to CPU");
            false
        }
    }
}

fn dispatch(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &PixelOpsParams,
) -> Result<(), String> {
    let device = &ctx.device;
    let queue = &ctx.queue;

    // Pack RGB into padded RGBA (vec4<f32>) for std140-friendly storage
    // and to keep coalesced reads simple in the shader.
    let pixel_count = image.pixels.len();
    if pixel_count == 0 {
        return Ok(());
    }
    let mut packed: Vec<[f32; 4]> = Vec::with_capacity(pixel_count);
    for p in &image.pixels {
        packed.push([p[0], p[1], p[2], 1.0]);
    }
    let buffer_size = (packed.len() * std::mem::size_of::<[f32; 4]>()) as u64;

    let storage = plumbing::create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("redlnx-render-pixels"),
            contents: bytemuck::cast_slice(&packed),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        },
    )?;

    let uniforms = plumbing::create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("redlnx-render-params"),
            contents: bytemuck::bytes_of(params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        },
    )?;

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("redlnx-render-pixel-ops"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pixel_ops.wgsl").into()),
    });

    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("redlnx-render-pixel-ops-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redlnx-render-pixel-ops-bg"),
        layout: &bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: storage.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniforms.as_entire_binding(),
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("redlnx-render-pixel-ops-pl"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("redlnx-render-pixel-ops-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });

    // Readback staging buffer.
    let readback = plumbing::create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some("redlnx-render-pixels-readback"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        },
    )?;

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("redlnx-render-pixel-ops-encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("redlnx-render-pixel-ops-pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        // A 2D grid stays under the 65535-per-dimension limit.
        let total_workgroups = packed.len().div_ceil(64) as u32;
        let dim_x: u32 = 32_768;
        let dim_y = total_workgroups.div_ceil(dim_x);
        let dim_x = total_workgroups.min(dim_x);
        pass.dispatch_workgroups(dim_x, dim_y, 1);
    }
    encoder.copy_buffer_to_buffer(&storage, 0, &readback, 0, buffer_size);

    queue.submit(std::iter::once(encoder.finish()));

    // Map readback and copy values back into the LinearImage.
    let buffer_slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    context::wait_for_device(device)?;
    rx.recv()
        .map_err(|e| format!("readback channel closed: {e}"))?
        .map_err(|e| format!("readback map failed: {e}"))?;

    let mapped = buffer_slice
        .get_mapped_range()
        .map_err(|error| format!("readback range failed: {error}"))?;
    let result: &[[f32; 4]] = bytemuck::cast_slice(&mapped);
    for (dst, src) in image.pixels.iter_mut().zip(result.iter()) {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
    }
    drop(mapped);
    readback.unmap();

    // Stop unused-arg lint
    let _ = Arc::strong_count(device);
    Ok(())
}
