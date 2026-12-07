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

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::curve::local::{Stack, Weights};

// One vec4 pair: a bare `vec3` would sit at offset 32 in WGSL and at 20 here.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    /// `xyz` = display-linear luminance coefficients, `w` = refine amount.
    luma_refine: [f32; 4],
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();
static WIDEN: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();
static NARROW: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn entry(
    ctx: &GpuContext,
    slot: &'static crate::gpu::context::DeviceCell<wgpu::ComputePipeline>,
    entry: &'static str,
) -> &'static wgpu::ComputePipeline {
    slot.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-local-curves",
            include_str!("../shaders/local_curves.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, entry)
    })
}

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    entry(ctx, &PIPELINE, "composite")
}

/// A host selection plane on the device, read by the seam's kernels.
fn upload_plane(ctx: &GpuContext, weights: &[f32]) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("redlnx-gpu-local-curve-selection"),
            contents: bytemuck::cast_slice(weights),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

/// Carries a selection plane of `extent` through the geometry `runs` the
/// frame took, on the device: widened to four channels as an upload widens a
/// host plane, through the same kernels, its first channel kept. Returns the
/// plane and its new extent.
pub(crate) fn transport_plane(
    ctx: &GpuContext,
    weights: &Weights,
    (width, height): (u32, u32),
    runs: &[crate::gpu::spatial::chain::ChainRun],
) -> Result<(std::sync::Arc<wgpu::Buffer>, (u32, u32)), String> {
    if weights.lost() {
        return Err("local curve selection on a lost device".into());
    }
    let uploaded;
    let plane = match weights {
        Weights::Device { plane, .. } => plane.as_ref(),
        Weights::Host(host) => {
            uploaded = upload_plane(ctx, host)?;
            &uploaded
        }
    };
    let params = |(width, height): (u32, u32)| Params {
        dims: [width, height, 0, 0],
        luma_refine: [0.0; 4],
    };
    let mut frame = GpuImage::allocate(ctx, width, height)?;
    let widen = plumbing::make_step_params(
        &ctx.device,
        entry(ctx, &WIDEN, "widen"),
        &params((width, height)),
        &[(1, &frame.buf), (4, plane)],
        (width, height),
    )?;
    plumbing::submit_steps(ctx, &[widen])?;
    for run in runs {
        frame = crate::gpu::spatial::chain::execute_resident(ctx, run, frame, &|| false)?
            .ok_or("selection transport cancelled")?
            .0;
    }
    let extent = (frame.width, frame.height);
    let narrowed = plumbing::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("redlnx-gpu-local-curve-selection"),
            size: u64::from(extent.0) * u64::from(extent.1) * std::mem::size_of::<f32>() as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    let narrow = plumbing::make_step_params(
        &ctx.device,
        entry(ctx, &NARROW, "narrow"),
        &params(extent),
        &[(2, &frame.buf), (5, &narrowed)],
        extent,
    )?;
    plumbing::submit_steps(ctx, &[narrow])?;
    Ok((std::sync::Arc::new(narrowed), extent))
}

pub fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub fn apply_resident(ctx: &GpuContext, frame: &GpuImage, stack: &Stack) -> Result<(), String> {
    if !stack.is_active() {
        return Ok(());
    }
    // A selection that does not match the frame is a transport bug. Refusing
    // here propagates to the chain's atomic recovery, so the CPU seam owns the
    // whole row instead of the run silently reporting the curve as applied.
    let count = frame.width as usize * frame.height as usize;
    if (frame.width, frame.height) != (stack.width, stack.height)
        || stack
            .layers
            .iter()
            .any(|layer| layer.weights.len() != count)
    {
        return Err("local curve selection dimensions do not match frame".into());
    }
    let base = frame.copy_checked(ctx, frame.width, frame.height)?;
    for layer in &stack.layers {
        // A neutral layer needs no curved buffer: the shader reads none, and
        // the compositor still lets it occlude what is under it.
        let candidate = match &layer.tables {
            Some(tables) => {
                let candidate = base.copy_checked(ctx, frame.width, frame.height)?;
                super::curves::apply_channel_luts_resident(ctx, &candidate, tables, false)?;
                Some(candidate)
            }
            None => None,
        };
        let curved = candidate.as_ref().unwrap_or(&base);
        if layer.weights.lost() {
            return Err("local curve selection on a lost device".into());
        }
        let uploaded;
        let weights = match &layer.weights {
            Weights::Device { plane, .. } => plane.as_ref(),
            Weights::Host(host) => {
                uploaded = upload_plane(ctx, host)?;
                &uploaded
            }
        };
        let step = plumbing::make_step_params(
            &ctx.device,
            pipeline(ctx),
            &Params {
                dims: [
                    frame.width,
                    frame.height,
                    u32::from(layer.tables.is_some()),
                    0,
                ],
                luma_refine: [
                    stack.luma[0],
                    stack.luma[1],
                    stack.luma[2],
                    layer.refine_saturation / 100.0,
                ],
            },
            &[
                (1, &frame.buf),
                (2, &base.buf),
                (3, &curved.buf),
                (4, weights),
            ],
            (frame.width, frame.height),
        )?;
        plumbing::submit_steps(ctx, &[step])?;
    }
    Ok(())
}
