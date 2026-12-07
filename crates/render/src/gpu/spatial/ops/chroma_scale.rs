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
// GPU translation of the chroma-lever EV-to-scale map. It consumes ToneLog's
// resident EV plane and produces the CAM/ODT chroma plane without host traffic.
// The CPU chroma-lever operator remains the mathematical reference.

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use crate::operators::colour::chroma_contrast;
use crate::operators::colour::chroma_lever::{ChromaScaleParams, TonalZoneTable};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, make_step_params, plane};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct KernelParams {
    width: u32,
    height: u32,
    zone_active: u32,
    axis_active: u32,
    zone_count: u32,
    anchor: f32,
    delta_budget: f32,
    gamma_minus_one: f32,
}

#[derive(Clone, Copy, Debug)]
struct Payload {
    zone_active: bool,
    axis_active: bool,
    gamma_minus_one: f32,
    zones: TonalZoneTable,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-chroma-scale",
            &[
                include_str!("../shaders/cam_jmh.wgsl"),
                "\n",
                include_str!("../shaders/chroma_scale.wgsl"),
            ]
            .concat(),
        );
        plumbing::pipeline(&ctx.device, &module, "chroma_scale")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

fn resolve(params: ChromaScaleParams) -> Option<Payload> {
    if !params.is_active() {
        return None;
    }
    let chroma_contrast_amount = params.chroma_contrast.clamp(-1.0, 1.0);
    Some(Payload {
        zone_active: params.zone_active(),
        axis_active: params.chroma_contrast_active(),
        // Resolved here from the same Rust constant the CPU arm uses, so the two
        // arms cannot drift over a transcribed slope.
        gamma_minus_one: chroma_contrast::slope(chroma_contrast_amount) - 1.0,
        zones: params.zones,
    })
}

/// A one-element buffer for a binding the kernel will not index. The layout
/// demands every binding be bound; the guard in the shader means the stub is
/// never read.
fn stub(ctx: &GpuContext, label: &str) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&[0.0_f32; 4]),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

fn generate(
    ctx: &GpuContext,
    ev: Option<&wgpu::Buffer>,
    rgba: Option<&wgpu::Buffer>,
    width: u32,
    height: u32,
    payload: Payload,
) -> Result<wgpu::Buffer, String> {
    let scales = plane(
        &ctx.device,
        (width as usize) * (height as usize),
        "redlnx-chroma-scale",
    )?;
    let ev_stub;
    let ev = match ev {
        Some(buffer) => buffer,
        None => {
            ev_stub = stub(ctx, "redlnx-chroma-scale-ev-stub")?;
            &ev_stub
        }
    };
    let rgba_stub;
    let rgba = match rgba {
        Some(buffer) => buffer,
        None => {
            rgba_stub = stub(ctx, "redlnx-chroma-scale-rgba-stub")?;
            &rgba_stub
        }
    };
    let zone_values: Vec<f32> = payload
        .zones
        .zones()
        .iter()
        .flat_map(|zone| {
            [
                zone.center_ev,
                zone.half_width_ev,
                zone.transition_ev,
                zone.chroma,
            ]
        })
        .collect();
    let zone_stub;
    let zone_buffer = if zone_values.is_empty() {
        zone_stub = stub(ctx, "redlnx-chroma-scale-zone-stub")?;
        &zone_stub
    } else {
        zone_stub = plumbing::create_buffer_init_checked(
            &ctx.device,
            &BufferInitDescriptor {
                label: Some("redlnx-chroma-scale-zones"),
                contents: bytemuck::cast_slice(&zone_values),
                usage: wgpu::BufferUsages::STORAGE,
            },
        )?;
        &zone_stub
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &KernelParams {
            width,
            height,
            zone_active: u32::from(payload.zone_active),
            axis_active: u32::from(payload.axis_active),
            zone_count: payload.zones.zones().len() as u32,
            anchor: chroma_contrast::ANCHOR,
            delta_budget: chroma_contrast::DELTA_BUDGET,
            gamma_minus_one: payload.gamma_minus_one,
        },
        &[(1, ev), (2, &scales), (3, rgba), (4, zone_buffer)],
        (width, height),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    Ok(scales.into_buffer())
}

/// `ev` is `None` when no zone term is live; `rgba` must be the resident frame
/// at the stage the CPU reads, before ToneLog's gain.
pub(crate) fn generate_if_active(
    ctx: &GpuContext,
    ev: Option<&wgpu::Buffer>,
    rgba: &wgpu::Buffer,
    width: u32,
    height: u32,
    params: ChromaScaleParams,
) -> Result<Option<wgpu::Buffer>, String> {
    resolve(params)
        .map(|payload| {
            generate(
                ctx,
                payload.zone_active.then_some(ev).flatten(),
                payload.axis_active.then_some(rgba),
                width,
                height,
                payload,
            )
        })
        .transpose()
}

/// Host-fed entry for the gates. `rgba` carries the reference pixels the axis
/// classifies on, padded to 4 floats each like the resident frame; empty when
/// only the zone terms are under test.
pub fn apply_planes(
    ctx: &GpuContext,
    ev_map: &[f32],
    rgba: &[[f32; 4]],
    width: u32,
    height: u32,
    params: ChromaScaleParams,
) -> Result<Option<Vec<f32>>, String> {
    let pixels = (width as usize) * (height as usize);
    if !ev_map.is_empty() && ev_map.len() != pixels {
        return Err("chroma scale EV plane size does not match its dimensions".to_owned());
    }
    if !rgba.is_empty() && rgba.len() != pixels {
        return Err("chroma scale RGB plane size does not match its dimensions".to_owned());
    }
    let Some(payload) = resolve(params) else {
        return Ok(None);
    };
    if pixels == 0 {
        return Ok(Some(Vec::new()));
    }
    let ev = (!ev_map.is_empty())
        .then(|| {
            plumbing::create_buffer_init_checked(
                &ctx.device,
                &BufferInitDescriptor {
                    label: Some("redlnx-chroma-scale-ev-input"),
                    contents: bytemuck::cast_slice(ev_map),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )
        })
        .transpose()?;
    let rgba = (!rgba.is_empty())
        .then(|| {
            plumbing::create_buffer_init_checked(
                &ctx.device,
                &BufferInitDescriptor {
                    label: Some("redlnx-chroma-scale-rgba-input"),
                    contents: bytemuck::cast_slice(rgba),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )
        })
        .transpose()?;
    let scales = generate(ctx, ev.as_ref(), rgba.as_ref(), width, height, payload)?;
    plumbing::download_plane(ctx, &scales, pixels).map(Some)
}
