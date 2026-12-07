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
// GPU arm of `pipeline::resize_max_dim` (the area-averaging resize of
// `pipeline::axis_taps`) and the dispatch of the Transform (Lanczos3) and crop
// window (bilinear) gathers. Pixel-centre mapping, tap weights, clamp-to-edge
// sampling and dimension rounding come from the CPU reference.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};

use crate::gpu::context::GpuContext;
use crate::pipeline::{LinearImage, resize_dimensions};

use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ResampleParams {
    src_dims: [u32; 4],
    dst_dims: [u32; 4],
    window: [f32; 4],
    matrix0: [f32; 4],
    matrix1: [f32; 4],
    matrix2: [f32; 4],
    geometry: [f32; 4],
    flags: [u32; 4],
    origin: [u32; 4],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TransformDispatch {
    pub inverse: [[f32; 3]; 3],
    pub output_width: u32,
    pub output_height: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// A crop-to-fill window: a position past the source clamps to its edge
    /// instead of going black (see `transform::warp`).
    pub clamp_to_source: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ResampleTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

struct Pipelines {
    resample: wgpu::ComputePipeline,
    area: wgpu::ComputePipeline,
    area_rows: wgpu::ComputePipeline,
    area_columns: wgpu::ComputePipeline,
    transform: wgpu::ComputePipeline,
}

/// Source taps one invocation of the fused area resize may average. The fused
/// pass gives each output pixel its whole covered area, so a tiny target hands
/// one invocation most of the frame (a 1-px export of 40 MP is 40 M taps in one
/// submit, past the TDR watchdog). Above this the resize runs as rows then
/// columns, each invocation walking one axis; at 40 MP that only happens for a
/// long side under ~120 px, where the extra plane is a few MB.
const MAX_FUSED_AREA_TAPS: u64 = 4096;

/// Source taps per output pixel along one axis, as `pipeline::axis_taps` lays them.
fn axis_taps(src: u32, dst: u32) -> u64 {
    if src <= dst {
        2
    } else {
        u64::from(src.div_ceil(dst)) + 1
    }
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-resample",
            include_str!("../shaders/resample.wgsl"),
        );
        Pipelines {
            resample: plumbing::pipeline(&ctx.device, &module, "resample_bilinear"),
            area: plumbing::pipeline(&ctx.device, &module, "resample_area"),
            area_rows: plumbing::pipeline(&ctx.device, &module, "resample_area_rows"),
            area_columns: plumbing::pipeline(&ctx.device, &module, "resample_area_columns"),
            transform: plumbing::pipeline(&ctx.device, &module, "transform_lanczos3"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

fn identity_params(
    frame: &GpuImage,
    width: u32,
    height: u32,
    exact_resize_order: bool,
) -> ResampleParams {
    ResampleParams {
        src_dims: [frame.width, frame.height, frame.width, frame.height],
        dst_dims: [width, height, width, height],
        window: [0.0, 0.0, frame.width as f32, frame.height as f32],
        matrix0: [1.0, 0.0, 0.0, 0.0],
        matrix1: [0.0, 1.0, 0.0, 0.0],
        matrix2: [0.0, 0.0, 1.0, 0.0],
        geometry: [0.0; 4],
        flags: [1, 0, 0, u32::from(exact_resize_order)],
        origin: [0; 4],
    }
}

fn dispatch(
    ctx: &GpuContext,
    pipeline: &'static wgpu::ComputePipeline,
    frame: &GpuImage,
    params: &ResampleParams,
) -> Result<GpuImage, String> {
    let width = params.dst_dims[0];
    let height = params.dst_dims[1];
    let output = GpuImage::allocate(ctx, width, height)?;
    let step = make_step_params(
        &ctx.device,
        pipeline,
        params,
        &[(1, &frame.buf), (2, &output.buf)],
        (width, height),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    Ok(output)
}

pub(crate) fn resize_resident(
    ctx: &GpuContext,
    frame: GpuImage,
    max_dim: u32,
) -> Result<(GpuImage, Duration), String> {
    let Some((width, height)) = resize_dimensions(frame.width, frame.height, max_dim) else {
        return Ok((frame, Duration::ZERO));
    };
    let started = Instant::now();
    let pipelines = pipelines(ctx);
    let output =
        if axis_taps(frame.width, width) * axis_taps(frame.height, height) <= MAX_FUSED_AREA_TAPS {
            let params = identity_params(&frame, width, height, true);
            dispatch(ctx, &pipelines.area, &frame, &params)?
        } else {
            let params = identity_params(&frame, width, frame.height, true);
            let rows = dispatch(ctx, &pipelines.area_rows, &frame, &params)?;
            let params = identity_params(&rows, width, height, true);
            dispatch(ctx, &pipelines.area_columns, &rows, &params)?
        };
    Ok((output, started.elapsed()))
}

/// Where a resample's buffers sit in their canvases, for a regional run: the
/// source buffer at `source.1` of the `source.0` canvas, the destination at
/// `destination.1` of `destination.0`. Positions, bounds, steps and flips are
/// the canvases'; the gather reads the buffer shifted by its origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResampleRegion {
    pub source: ((u32, u32), (u32, u32)),
    pub destination: ((u32, u32), (u32, u32)),
}

fn place(params: &mut ResampleParams, region: Option<ResampleRegion>) {
    if let Some(region) = region {
        let ((source_w, source_h), (source_x, source_y)) = region.source;
        let ((dest_w, dest_h), (dest_x, dest_y)) = region.destination;
        params.src_dims[2] = source_w;
        params.src_dims[3] = source_h;
        params.dst_dims[2] = dest_w;
        params.dst_dims[3] = dest_h;
        params.origin = [source_x, source_y, dest_x, dest_y];
    }
}

pub(crate) fn window_resident(
    ctx: &GpuContext,
    frame: GpuImage,
    window: [f32; 4],
    width: u32,
    height: u32,
) -> Result<GpuImage, String> {
    window_resident_in(ctx, frame, window, width, height, None)
}

/// [`window_resident`] of a destination `width` x `height` region.
pub(crate) fn window_resident_in(
    ctx: &GpuContext,
    frame: GpuImage,
    window: [f32; 4],
    width: u32,
    height: u32,
    region: Option<ResampleRegion>,
) -> Result<GpuImage, String> {
    let mut params = identity_params(&frame, width, height, false);
    params.window = window;
    place(&mut params, region);
    dispatch(ctx, &pipelines(ctx).resample, &frame, &params)
}

pub(crate) fn transform_resident(
    ctx: &GpuContext,
    frame: GpuImage,
    plan: TransformDispatch,
) -> Result<GpuImage, String> {
    transform_resident_in(ctx, frame, plan, None)
}

/// [`transform_resident`] with the source and destination placed in their
/// canvases (`plan.output_*` is then the destination region's extent).
pub(crate) fn transform_resident_in(
    ctx: &GpuContext,
    frame: GpuImage,
    plan: TransformDispatch,
    region: Option<ResampleRegion>,
) -> Result<GpuImage, String> {
    let (canvas_w, canvas_h) = region.map_or((frame.width, frame.height), |region| region.source.0);
    let cx = (canvas_w as f32 - 1.0) * 0.5;
    let cy = (canvas_h as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let affine = plan.inverse[2][0].abs() < 1.0e-9
        && plan.inverse[2][1].abs() < 1.0e-9
        && (plan.inverse[2][2] - 1.0).abs() < 1.0e-9;
    let params = ResampleParams {
        src_dims: [frame.width, frame.height, 0, 0],
        dst_dims: [plan.output_width, plan.output_height, 0, 0],
        window: [plan.offset_x, plan.offset_y, 0.0, 0.0],
        matrix0: [
            plan.inverse[0][0],
            plan.inverse[0][1],
            plan.inverse[0][2],
            0.0,
        ],
        matrix1: [
            plan.inverse[1][0],
            plan.inverse[1][1],
            plan.inverse[1][2],
            0.0,
        ],
        matrix2: [
            plan.inverse[2][0],
            plan.inverse[2][1],
            plan.inverse[2][2],
            0.0,
        ],
        geometry: [cx, cy, half, 0.0],
        flags: [
            u32::from(affine),
            u32::from(plan.flip_horizontal),
            u32::from(plan.flip_vertical),
            u32::from(plan.clamp_to_source),
        ],
        origin: [0; 4],
    };
    let mut params = ResampleParams {
        src_dims: [frame.width, frame.height, frame.width, frame.height],
        dst_dims: [
            plan.output_width,
            plan.output_height,
            plan.output_width,
            plan.output_height,
        ],
        ..params
    };
    place(&mut params, region);
    dispatch(ctx, &pipelines(ctx).transform, &frame, &params)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    max_dim: u32,
) -> Result<ResampleTimings, String> {
    if resize_dimensions(image.width, image.height, max_dim).is_none() {
        return Ok(ResampleTimings::default());
    }
    let mut timings = ResampleTimings::default();
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let (output, submit) = resize_resident(ctx, frame, max_dim)?;
    timings.submit = submit;
    let mut result = LinearImage {
        width: output.width,
        height: output.height,
        pixels: vec![[0.0; 3]; (output.width as usize) * (output.height as usize)],
    };
    let started = Instant::now();
    output.download_into(ctx, &mut result)?;
    timings.readback = started.elapsed();
    *image = result;
    Ok(timings)
}
