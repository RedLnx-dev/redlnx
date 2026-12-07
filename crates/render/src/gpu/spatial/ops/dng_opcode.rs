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
// Device twin of operators::pipeline_core::dng_opcode. The CPU oracle owns
// opcode admission and the warp's valid crop; pixels remain on the device.

use bytemuck::{Pod, Zeroable};
use redlnx_core::{DngOpcodeKind, RawLinearFrame};

use crate::gpu::GpuContext;
use crate::operators::pipeline_core::dng_opcode::{should_apply, warp_fit_rect};

use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct Params {
    src: [u32; 4],
    dst: [u32; 4],
    bounds: [u32; 4],
    planes: [u32; 4],
    map: [u32; 4],
    grid: [f32; 4],
    geometry: [f32; 4],
    coefficients: [[f32; 4]; 6],
}

struct Pipelines {
    gain: wgpu::ComputePipeline,
    vignette: wgpu::ComputePipeline,
    warp: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-dng-list3",
            include_str!("../shaders/dng_opcode.wgsl"),
        );
        Pipelines {
            gain: plumbing::pipeline(&ctx.device, &module, "gain_map"),
            vignette: plumbing::pipeline(&ctx.device, &module, "fix_vignette"),
            warp: plumbing::pipeline(&ctx.device, &module, "warp_rectilinear"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

fn geometry(width: u32, height: u32, x: f64, y: f64) -> [f32; 4] {
    let cx = f64::from(width) * x;
    let cy = f64::from(height) * y;
    let rx = cx.abs().max((f64::from(width) - cx).abs());
    let ry = cy.abs().max((f64::from(height) - cy).abs());
    [
        cx as f32,
        cy as f32,
        rx.hypot(ry).max(f64::EPSILON) as f32,
        0.0,
    ]
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    mut frame: GpuImage,
    raw: &RawLinearFrame,
    preview_quality: bool,
) -> Result<GpuImage, String> {
    for opcode in &raw.dng_opcodes().list3 {
        if !should_apply(opcode, preview_quality) || frame.width == 0 || frame.height == 0 {
            continue;
        }
        let mut params = Params {
            src: [
                frame.width,
                frame.height,
                raw.width as u32,
                raw.height as u32,
            ],
            dst: [frame.width, frame.height, 0, 0],
            ..Params::default()
        };
        match &opcode.kind {
            DngOpcodeKind::GainMap(map) => {
                params.bounds = [map.left, map.top, map.right, map.bottom];
                params.planes = [map.plane, map.planes, map.row_pitch, map.col_pitch];
                params.map = [map.map_points_h, map.map_points_v, map.map_planes, 0];
                params.grid = [
                    map.map_spacing_h as f32,
                    map.map_spacing_v as f32,
                    map.map_origin_h as f32,
                    map.map_origin_v as f32,
                ];
                let gains = plumbing::create_buffer_init_checked(
                    &ctx.device,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("redlnx-dng-gains"),
                        contents: bytemuck::cast_slice(&map.gains),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                )?;
                let step = make_step_params(
                    &ctx.device,
                    &pipelines(ctx).gain,
                    &params,
                    &[(2, &frame.buf), (3, &gains)],
                    (frame.width, frame.height),
                )?;
                plumbing::submit_steps(ctx, &[step])?;
            }
            DngOpcodeKind::FixVignetteRadial(vignette) => {
                params.geometry = geometry(
                    frame.width,
                    frame.height,
                    vignette.center_x,
                    vignette.center_y,
                );
                for (i, coefficient) in vignette.coefficients.iter().enumerate() {
                    params.coefficients[i / 4][i % 4] = *coefficient as f32;
                }
                let step = make_step_params(
                    &ctx.device,
                    &pipelines(ctx).vignette,
                    &params,
                    &[(2, &frame.buf)],
                    (frame.width, frame.height),
                )?;
                plumbing::submit_steps(ctx, &[step])?;
            }
            DngOpcodeKind::WarpRectilinear(warp) if frame.width >= 2 && frame.height >= 2 => {
                if let Some(fit) = warp_fit_rect(frame.width as usize, frame.height as usize, warp)
                {
                    params.dst = [
                        fit.width() as u32,
                        fit.height() as u32,
                        fit.x0 as u32,
                        fit.y0 as u32,
                    ];
                }
                params.geometry = geometry(frame.width, frame.height, warp.center_x, warp.center_y);
                for plane in 0..3 {
                    let c = warp.coefficients[plane.min(warp.coefficients.len() - 1)];
                    params.coefficients[2 * plane] =
                        [c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32];
                    params.coefficients[2 * plane + 1] = [c[4] as f32, c[5] as f32, 0.0, 0.0];
                }
                let output = GpuImage::allocate(ctx, params.dst[0], params.dst[1])?;
                let step = make_step_params(
                    &ctx.device,
                    &pipelines(ctx).warp,
                    &params,
                    &[(1, &frame.buf), (2, &output.buf)],
                    (output.width, output.height),
                )?;
                plumbing::submit_steps(ctx, &[step])?;
                frame = output;
            }
            _ => {}
        }
    }
    Ok(frame)
}
