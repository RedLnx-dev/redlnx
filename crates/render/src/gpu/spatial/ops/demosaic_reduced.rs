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
// wgpu compute port of `operators::demosaic::reduced` (the Bayer half-size and
// X-Trans third-size preview kernels), the FastPreview ingress of the shared RAW
// camera-RGB stage, and of the preview bridge's clip-to-white that follows it.
// The CPU kernels stay the reference and the fallback when the device is
// unavailable. Shader in shaders/demosaic_reduced.wgsl, licence there.

use bytemuck::{Pod, Zeroable};
use rawler::CFA;

use crate::operators::demosaic::reduced::{reduced_dim, rggb_offset};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, GpuPlane, make_step_params};

/// Mirrors the WGSL `Params` block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct ReducedParams {
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
    off_x: u32,
    off_y: u32,
    x_base_cap: u32,
    y_base_cap: u32,
    imax_cap: u32,
    jmax_cap: u32,
    cfa_w: u32,
    cfa_h: u32,
    wb: [f32; 4],
    pattern: [[u32; 4]; 9],
}

struct Pipelines {
    bayer_half: wgpu::ComputePipeline,
    xtrans_third: wgpu::ComputePipeline,
    bridge: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-demosaic-reduced",
            include_str!("../shaders/demosaic_reduced.wgsl"),
        );
        let p = |entry: &'static str| plumbing::pipeline(&ctx.device, &module, entry);
        Pipelines {
            bayer_half: p("bayer_half_size"),
            xtrans_third: p("xtrans_third_size"),
            bridge: p("bridge_clip_to_white"),
        }
    })
}

fn run(
    ctx: &GpuContext,
    pipeline: &'static wgpu::ComputePipeline,
    cfa_plane: &GpuPlane,
    params: ReducedParams,
) -> Result<GpuImage, String> {
    let out = GpuImage::allocate(ctx, params.out_w, params.out_h)?;
    let step = make_step_params(
        &ctx.device,
        pipeline,
        &params,
        &[(1, &cfa_plane.buf), (2, &out.buf)],
        (params.out_w, params.out_h),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    Ok(out)
}

/// CFA plane -> native/2 camera RGB, resident: [`reduced::bayer_half_size`]
/// with its alignment offset and block-origin clamps.
///
/// [`reduced::bayer_half_size`]: crate::operators::demosaic::reduced::bayer_half_size
pub fn bayer_half_size_resident(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
) -> Result<GpuImage, String> {
    let (win, hin) = (cfa_plane.width as usize, cfa_plane.height as usize);
    let (off_x, off_y) = rggb_offset(cfa);
    let params = ReducedParams {
        in_w: win as u32,
        in_h: hin as u32,
        out_w: reduced_dim(win, 0.5) as u32,
        out_h: reduced_dim(hin, 0.5) as u32,
        off_x: off_x as u32,
        off_y: off_y as u32,
        x_base_cap: (win.saturating_sub(6) & !1usize) as u32,
        y_base_cap: (hin.saturating_sub(6) & !1usize) as u32,
        imax_cap: ((win.saturating_sub(5) & !1usize) + off_x) as u32,
        jmax_cap: ((hin.saturating_sub(5) & !1usize) + off_y) as u32,
        ..ReducedParams::default()
    };
    run(ctx, &pipelines(ctx).bayer_half, cfa_plane, params)
}

/// CFA plane -> native/3 camera RGB, resident: [`reduced::xtrans_third_size`]
/// over the CFA's own colour table.
///
/// [`reduced::xtrans_third_size`]: crate::operators::demosaic::reduced::xtrans_third_size
pub fn xtrans_third_size_resident(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
) -> Result<GpuImage, String> {
    let (win, hin) = (cfa_plane.width as usize, cfa_plane.height as usize);
    if win < 3 || hin < 3 || cfa.width * cfa.height > 36 {
        return Err(format!(
            "xtrans third-size gpu: frame {win}x{hin}, CFA {}x{} out of range",
            cfa.width, cfa.height
        ));
    }
    let mut pattern = [[0u32; 4]; 9];
    for row in 0..cfa.height {
        for col in 0..cfa.width {
            let k = row * cfa.width + col;
            pattern[k / 4][k % 4] = cfa.color_at(row, col) as u32;
        }
    }
    let params = ReducedParams {
        in_w: win as u32,
        in_h: hin as u32,
        out_w: reduced_dim(win, 1.0 / 3.0) as u32,
        out_h: reduced_dim(hin, 1.0 / 3.0) as u32,
        cfa_w: cfa.width as u32,
        cfa_h: cfa.height as u32,
        pattern,
        ..ReducedParams::default()
    };
    run(ctx, &pipelines(ctx).xtrans_third, cfa_plane, params)
}

/// In-place on the resident camera RGB: [`highlights::bridge_clip_to_white`],
/// a no-op on a degenerate white balance as on the host.
///
/// [`highlights::bridge_clip_to_white`]: crate::operators::highlights::bridge_clip_to_white
pub fn bridge_clip_to_white_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    wb_coeffs: [f32; 4],
) -> Result<(), String> {
    use crate::operators::highlights::{BRIDGE_CLIP_FLOOR, green_normalised_wb3};
    let Some(wb) = green_normalised_wb3(wb_coeffs) else {
        return Ok(());
    };
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let params = ReducedParams {
        out_w: frame.width,
        out_h: frame.height,
        wb: [wb[0], wb[1], wb[2], BRIDGE_CLIP_FLOOR],
        ..ReducedParams::default()
    };
    let step = make_step_params(
        &ctx.device,
        &pipelines(ctx).bridge,
        &params,
        &[(2, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}
