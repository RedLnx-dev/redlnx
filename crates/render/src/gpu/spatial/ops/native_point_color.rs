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

use crate::{
    gpu::{
        context::GpuContext,
        spatial::{GpuImage, plumbing},
    },
    operators::colour::native_point_color::{
        NativePointColorParams, PointColorSelection, SelectionShape,
    },
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SampleParams {
    sample_radius: [f32; 4],
    edit: [f32; 4],
    /// Variance scale, active, shape (0 sphere, 1 bars).
    variance: [f32; 4],
    hue_bars: [f32; 4],
    chroma_bars: [f32; 4],
    lightness_bars: [f32; 4],
    /// Hue, chroma and lightness scales after the variance, active.
    axes: [f32; 4],
}

impl SampleParams {
    fn new(
        selection: PointColorSelection,
        edit: [f32; 4],
        variance_scale: f32,
        axes: [f32; 3],
    ) -> Self {
        let [l, a, b] = selection.sample_lab;
        let (radius, shape, hue, chroma, lightness) = match selection.shape {
            SelectionShape::Sphere { radius } => (radius, 0.0, [0.0; 4], [0.0; 4], [0.0; 4]),
            SelectionShape::Bars {
                hue,
                chroma,
                lightness,
            } => (0.0, 1.0, hue, chroma, lightness),
        };
        Self {
            sample_radius: [l, a, b, radius],
            edit,
            variance: [variance_scale, 1.0, shape, 0.0],
            hue_bars: hue,
            chroma_bars: chroma,
            lightness_bars: lightness,
            axes: [
                axes[0],
                axes[1],
                axes[2],
                f32::from(u8::from(axes != [1.0; 3])),
            ],
        }
    }
}

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 3]> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 3] {
    PIPELINES.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "native-point-color",
            include_str!("../shaders/native_point_color.wgsl"),
        );
        [
            "native_point_color",
            "native_point_color_weights",
            "native_point_color_inplace",
        ]
        .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

pub fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

fn sample_buffer(
    ctx: &GpuContext,
    plan: &[NativePointColorParams],
) -> Result<Option<(wgpu::Buffer, u32)>, String> {
    let samples = plan
        .iter()
        .filter(|p| p.color_active)
        .map(|p| {
            SampleParams::new(
                p.selection,
                [p.hue_sin, p.hue_cos, p.saturation, p.brightness_scale],
                p.variance_scale,
                p.axis_scales,
            )
        })
        .collect::<Vec<_>>();
    if samples.is_empty() {
        return Ok(None);
    }
    let count = u32::try_from(samples.len())
        .map_err(|_| "native point color sample count exceeds GPU indexing".to_string())?;
    let buffer = plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("native-point-color-samples"),
            contents: bytemuck::cast_slice(&samples),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    Ok(Some((buffer, count)))
}

pub fn apply_resident(
    ctx: &GpuContext,
    source: &GpuImage,
    candidate: &GpuImage,
    plan: &[NativePointColorParams],
) -> Result<(), String> {
    if source.width != candidate.width || source.height != candidate.height {
        return Err("native point color source/candidate geometry mismatch".into());
    }
    let Some((sample_buffer, sample_count)) = sample_buffer(ctx, plan)? else {
        return Ok(());
    };
    let params = Params {
        dims: [candidate.width, candidate.height, sample_count, 0],
    };
    let step = plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[0],
        &params,
        &[(1, &source.buf), (2, &candidate.buf), (3, &sample_buffer)],
        (candidate.width, candidate.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

/// The frame-wide row: membership on each pixel as it enters the row.
pub fn apply_in_place_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    plan: &[NativePointColorParams],
) -> Result<(), String> {
    let Some((sample_buffer, sample_count)) = sample_buffer(ctx, plan)? else {
        return Ok(());
    };
    let params = Params {
        dims: [frame.width, frame.height, sample_count, 0],
    };
    let step = plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[2],
        &params,
        &[(2, &frame.buf), (3, &sample_buffer)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub fn membership_weights(
    ctx: &GpuContext,
    source: &GpuImage,
    parent: &wgpu::Buffer,
    output: &wgpu::Buffer,
    sample: NativePointColorParams,
) -> Result<(), String> {
    let params = Params {
        dims: [source.width, source.height, 1, 0],
    };
    let selection = plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("native-point-color-selection"),
            contents: bytemuck::bytes_of(&SampleParams::new(
                sample.selection,
                [0.0; 4],
                1.0,
                [1.0; 3],
            )),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let step = plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[1],
        &params,
        &[(1, &source.buf), (3, &selection), (4, parent), (5, output)],
        (source.width, source.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}
