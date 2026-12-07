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
// wgpu compute port of the display-referred curve stack between the CAM ODT
// and the post-develop LUTs: `curve::profile_curve`, the hue-preserving tone
// curve and `curve::point_curves`. On the device they keep the display run
// whole through the look LUTs.
//
// Only the per-pixel application is here. The tables are baked by the CPU
// operators (`curve::display_curve_tables`) and travel as the run's payload, so
// the curve math has one home. Shader in shaders/curves.wgsl.

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, create_buffer_init_checked, make_step_params};

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct CurveParams {
    w: u32,
    h: u32,
    n: u32,
    preserve_headroom: u32,
    remap: [[f32; 4]; 3],
}

struct Pipelines {
    channel_lut: wgpu::ComputePipeline,
    tone_lut: wgpu::ComputePipeline,
    primary_remap: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-curves",
            include_str!("../shaders/curves.wgsl"),
        );
        Pipelines {
            channel_lut: plumbing::pipeline(&ctx.device, &module, "channel_lut"),
            tone_lut: plumbing::pipeline(&ctx.device, &module, "tone_lut"),
            primary_remap: plumbing::pipeline(&ctx.device, &module, "primary_remap"),
        }
    })
}

pub fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

/// The three per-channel tables flattened R,G,B for the shader's one binding.
/// Every table is `n + 1` entries and they must all agree on `n`, which the CPU
/// baker guarantees by construction — a mismatch here is a wiring bug, so it is
/// an `Err` and not a silent reshape.
fn flatten_channels(tables: &[Vec<f32>; 3]) -> Result<(Vec<f32>, u32), String> {
    let entries = tables[0].len();
    if entries < 2 || tables.iter().any(|t| t.len() != entries) {
        return Err(format!(
            "curve gpu: channel tables of {} / {} / {} entries",
            tables[0].len(),
            tables[1].len(),
            tables[2].len()
        ));
    }
    let mut flat = Vec::with_capacity(entries * 3);
    for table in tables {
        flat.extend_from_slice(table);
    }
    Ok((flat, (entries - 1) as u32))
}

fn table_buffer(ctx: &GpuContext, values: &[f32]) -> Result<wgpu::Buffer, String> {
    create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("redlnx-gpu-curve-table"),
            contents: bytemuck::cast_slice(values),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

fn dispatch(
    ctx: &GpuContext,
    frame: &GpuImage,
    pipeline: &'static wgpu::ComputePipeline,
    table: &[f32],
    n: u32,
    preserve_headroom: bool,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let buffer = table_buffer(ctx, table)?;
    let params = CurveParams {
        w: frame.width,
        h: frame.height,
        n,
        preserve_headroom: u32::from(preserve_headroom),
        remap: [[0.0; 4]; 3],
    };
    let step = make_step_params(
        &ctx.device,
        pipeline,
        &params,
        &[(1, &frame.buf), (2, &buffer)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub(crate) fn apply_primary_remap_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    matrix: [[f32; 3]; 3],
) -> Result<(), String> {
    let params = CurveParams {
        w: frame.width,
        h: frame.height,
        remap: matrix.map(|[r, g, b]| [r, g, b, 0.0]),
        ..CurveParams::default()
    };
    let step = make_step_params(
        &ctx.device,
        &pipelines(ctx).primary_remap,
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

/// `point_curves::apply` on the resident frame — the row itself, and the
/// profile baseline, which is the same operator over a different table.
pub fn apply_channel_luts_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    tables: &[Vec<f32>; 3],
    preserve_headroom: bool,
) -> Result<(), String> {
    let (flat, n) = flatten_channels(tables)?;
    dispatch(
        ctx,
        frame,
        &pipelines(ctx).channel_lut,
        &flat,
        n,
        preserve_headroom,
    )
}

/// `point_curves::apply_tone_table` on the resident frame: the encode, tone
/// and decode tables laid end to end, `n + 1` entries each.
pub fn apply_tone_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    table: &[f32],
) -> Result<(), String> {
    if table.len() < 6 || !table.len().is_multiple_of(3) {
        return Err(format!("curve gpu: tone table of {} entries", table.len()));
    }
    let n = (table.len() / 3 - 1) as u32;
    dispatch(ctx, frame, &pipelines(ctx).tone_lut, table, n, false)
}

/// Upload -> apply -> readback on one call: the parity harness's entry, the
/// shape every op in this directory has for its golden.
pub fn apply_channel_luts(
    ctx: &GpuContext,
    image: &mut crate::pipeline::LinearImage,
    tables: &[Vec<f32>; 3],
    preserve_headroom: bool,
) -> Result<(), String> {
    let frame = GpuImage::upload(ctx, image)?;
    apply_channel_luts_resident(ctx, &frame, tables, preserve_headroom)?;
    frame.download_into(ctx, image)?;
    Ok(())
}

pub fn apply_tone(
    ctx: &GpuContext,
    image: &mut crate::pipeline::LinearImage,
    table: &[f32],
) -> Result<(), String> {
    let frame = GpuImage::upload(ctx, image)?;
    apply_tone_resident(ctx, &frame, table)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
