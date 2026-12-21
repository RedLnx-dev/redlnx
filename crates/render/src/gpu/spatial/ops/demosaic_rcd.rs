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
// wgpu compute port of `operators::demosaic_bayer_rcd` (darktable RCD + its PPG
// border), the ingress of the shared RAW camera-RGB stage: it starts from the
// CFA plane, not from a frame, so the upload is 4 B/px instead of 16. Export
// may keep the result resident; AI-NR preview reads camera RGB back at this
// seam. The CPU operator stays the reference and atomic safety fallback.
// Shader in shaders/demosaic_rcd.wgsl, licence there.
//
// Geometry: full-frame, like darktable's own OpenCL path and unlike the CPU
// port's 112² cache tiling, or full-width bands when the device's room does
// not hold the stage. Same evaluation nonetheless: BORDER covers the halo each
// tile's write region reads, so the arms differ only by float order and the
// bands not at all.

use bytemuck::{Pod, Zeroable};
use rawler::CFA;

use crate::operators::demosaic_bayer_rcd::{BORDER, MARGIN, fc, pre_mul};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::band;
use super::super::plumbing::{self, GpuImage, GpuPlane, make_step_params, plane};

/// Mirrors the WGSL `Params` block. The four CFA colours replace darktable's
/// `filters` word: the shader needs one lookup per (row&1, col&1) and nothing
/// else of the pattern.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct RcdParams {
    w: i32,
    h: i32,
    ppg_margin: i32,
    write_margin: i32,
    cfa: [u32; 4],
    y0: i32,
    frame_h: i32,
    write_lo: i32,
    write_hi: i32,
    wb: [f32; 4],
}

struct Pipelines {
    ppg_ring: wgpu::ComputePipeline,
    ppg_green: wgpu::ComputePipeline,
    ppg_redblue: wgpu::ComputePipeline,
    ppg_unscale: wgpu::ComputePipeline,
    populate: wgpu::ComputePipeline,
    step_1_1: wgpu::ComputePipeline,
    step_1_2: wgpu::ComputePipeline,
    step_2_1: wgpu::ComputePipeline,
    step_3_1: wgpu::ComputePipeline,
    step_4_0: wgpu::ComputePipeline,
    step_4_1: wgpu::ComputePipeline,
    step_4_2: wgpu::ComputePipeline,
    step_4_3: wgpu::ComputePipeline,
    write_output: wgpu::ComputePipeline,
}

/// Its own cache, not `plumbing::pipelines`: thirteen entry points that only an
/// export with a Bayer frame ever needs stay uncompiled until one asks.
static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-demosaic-rcd",
            include_str!("../shaders/demosaic_rcd.wgsl"),
        );
        let p = |entry: &'static str| plumbing::pipeline(&ctx.device, &module, entry);
        Pipelines {
            ppg_ring: p("ppg_border_ring"),
            ppg_green: p("ppg_border_green"),
            ppg_redblue: p("ppg_border_redblue"),
            ppg_unscale: p("ppg_border_unscale"),
            populate: p("rcd_populate"),
            step_1_1: p("rcd_step_1_1"),
            step_1_2: p("rcd_step_1_2"),
            step_2_1: p("rcd_step_2_1"),
            step_3_1: p("rcd_step_3_1"),
            step_4_0: p("rcd_step_4_0"),
            step_4_1: p("rcd_step_4_1"),
            step_4_2: p("rcd_step_4_2"),
            step_4_3: p("rcd_step_4_3"),
            write_output: p("rcd_write_output"),
        }
    })
}

/// The eight full-res planes the kernels work in, held together so the whole
/// set is taken (or refused) before a single dispatch is recorded. Bytes:
/// 8 x 4 B/px, the scratch half of the stage's 52 B/px.
struct Scratch {
    cfa: wgpu::Buffer,
    rgb0: wgpu::Buffer,
    rgb1: wgpu::Buffer,
    rgb2: wgpu::Buffer,
    vh_dir: wgpu::Buffer,
    pq_dir: wgpu::Buffer,
    vp_diff: wgpu::Buffer,
    hq_diff: wgpu::Buffer,
}

impl Scratch {
    fn take(device: &wgpu::Device, n: usize) -> Result<Self, String> {
        Ok(Self {
            cfa: plane(device, n, "rcd-cfa")?.into_buffer(),
            rgb0: plane(device, n, "rcd-rgb0")?.into_buffer(),
            rgb1: plane(device, n, "rcd-rgb1")?.into_buffer(),
            rgb2: plane(device, n, "rcd-rgb2")?.into_buffer(),
            vh_dir: plane(device, n, "rcd-vh-dir")?.into_buffer(),
            pq_dir: plane(device, n, "rcd-pq-dir")?.into_buffer(),
            vp_diff: plane(device, n, "rcd-vp-diff")?.into_buffer(),
            hq_diff: plane(device, n, "rcd-hq-diff")?.into_buffer(),
        })
    }
}

/// Device bytes one pixel of this stage costs: the CFA plane in, the eight
/// scratch planes, the RGBA frame out. Under the frame peak the export
/// admission already budgets, which is why a CFA stage needs no new envelope.
pub const STAGE_BYTES_PER_PIXEL: u64 = FRAME_BYTES_PER_PIXEL + BAND_BYTES_PER_PIXEL;

/// What stays whole when the stage bands: the CFA plane in, the frame out.
const FRAME_BYTES_PER_PIXEL: u64 = 4 + 16;

/// The eight scratch planes, per band pixel.
const BAND_BYTES_PER_PIXEL: u64 = 8 * 4;

/// Frames this small keep the CPU operator: below two borders the Rust port
/// short-circuits to a PPG-only result whose geometry this arm does not carry.
fn dims_supported(width: u32, height: u32) -> bool {
    width as i32 >= 2 * BORDER && height as i32 >= 2 * BORDER
}

/// CFA plane -> camera-RGB, resident: whole when the device's room holds the
/// stage, otherwise in bands sized on that room. The returned frame is written
/// only by these dispatches: a refusal anywhere leaves the caller with nothing
/// to undo.
pub fn demosaic_resident(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
    wb_coeffs: [f32; 4],
) -> Result<GpuImage, String> {
    use redlnx_common::resource_budget::need;
    let (width, height) = (cfa_plane.width, cfa_plane.height);
    let stage = need::bytes(need::CFA_STAGE, width, height);
    let band_height = match crate::gpu::export_admission::room_for(stage) {
        Some(room) if room < stage => band::fit(
            room,
            width,
            height,
            FRAME_BYTES_PER_PIXEL,
            BAND_BYTES_PER_PIXEL,
            BORDER as u32,
        ),
        _ => height,
    };
    let wb = pre_mul(wb_coeffs);
    demosaic_resident_in_bands(ctx, cfa_plane, cfa, band_height, [wb[0], wb[1], wb[2], 1.0])
}

/// [`demosaic_resident`] on bands of `band_height` rows; the whole frame at
/// `height`. Each band computes the RCD body on its own rows, as darktable's
/// tiles do (rcd.c:132-140), and writes only the rows `BORDER` away from its
/// inner edges: the body reads no further than `BORDER` rows, so every
/// written row equals the whole frame's. The PPG ring runs once, first.
fn demosaic_resident_in_bands(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
    band_height: u32,
    wb: [f32; 4],
) -> Result<GpuImage, String> {
    let (width, height) = (cfa_plane.width, cfa_plane.height);
    if !dims_supported(width, height) {
        return Err(format!(
            "rcd gpu: frame {width}x{height} below the RCD border"
        ));
    }
    let device = &ctx.device;
    let pl = pipelines(ctx);
    let out = GpuImage::allocate(ctx, width, height)?;
    let overlap = BORDER as u32;
    let bands = if band_height >= height {
        vec![band::Band { y0: 0, height }]
    } else {
        band::bands(height, band_height, overlap)
    };
    let s = Scratch::take(device, (width as usize) * (bands[0].height as usize))?;
    let frame = RcdParams {
        w: width as i32,
        h: height as i32,
        ppg_margin: BORDER,
        write_margin: MARGIN,
        cfa: [
            fc(cfa, 0, 0) as u32,
            fc(cfa, 0, 1) as u32,
            fc(cfa, 1, 0) as u32,
            fc(cfa, 1, 1) as u32,
        ],
        y0: 0,
        frame_h: height as i32,
        write_lo: 0,
        write_hi: height as i32,
        wb,
    };
    let step = |pipeline: &'static wgpu::ComputePipeline,
                params: &RcdParams,
                storages: &[(u32, &wgpu::Buffer)],
                target: (u32, u32)| {
        make_step_params(device, pipeline, params, storages, target)
    };

    let full = (width, height);
    let mut steps = vec![
        step(
            &pl.ppg_ring,
            &frame,
            &[(1, &cfa_plane.buf), (2, &out.buf)],
            full,
        )?,
        step(
            &pl.ppg_green,
            &frame,
            &[(1, &cfa_plane.buf), (2, &out.buf)],
            full,
        )?,
        step(&pl.ppg_redblue, &frame, &[(2, &out.buf)], full)?,
        step(&pl.ppg_unscale, &frame, &[(2, &out.buf)], full)?,
    ];
    for b in bands {
        let params = RcdParams {
            h: b.height as i32,
            y0: b.y0 as i32,
            write_lo: if b.y0 == 0 {
                0
            } else {
                (b.y0 + overlap) as i32
            },
            write_hi: if b.y0 + b.height == height {
                height as i32
            } else {
                (b.y0 + b.height - overlap) as i32
            },
            ..frame
        };
        let p = &params;
        let full = (width, b.height);
        // The red/blue-only steps walk every other column, so their grid is
        // half as wide — the same shape darktable enqueues them with.
        let half = (width.div_ceil(2), b.height);
        steps.extend([
            step(
                &pl.populate,
                p,
                &[
                    (1, &cfa_plane.buf),
                    (3, &s.cfa),
                    (4, &s.rgb0),
                    (5, &s.rgb1),
                    (6, &s.rgb2),
                ],
                full,
            )?,
            step(
                &pl.step_1_1,
                p,
                &[(3, &s.cfa), (9, &s.vp_diff), (10, &s.hq_diff)],
                full,
            )?,
            step(
                &pl.step_1_2,
                p,
                &[(7, &s.vh_dir), (9, &s.vp_diff), (10, &s.hq_diff)],
                full,
            )?,
            step(&pl.step_2_1, p, &[(3, &s.cfa), (8, &s.pq_dir)], half)?,
            step(
                &pl.step_3_1,
                p,
                &[(3, &s.cfa), (5, &s.rgb1), (7, &s.vh_dir), (8, &s.pq_dir)],
                half,
            )?,
            step(
                &pl.step_4_0,
                p,
                &[(3, &s.cfa), (9, &s.vp_diff), (10, &s.hq_diff)],
                half,
            )?,
            step(
                &pl.step_4_1,
                p,
                &[(8, &s.pq_dir), (9, &s.vp_diff), (10, &s.hq_diff)],
                half,
            )?,
            step(
                &pl.step_4_2,
                p,
                &[(4, &s.rgb0), (5, &s.rgb1), (6, &s.rgb2), (8, &s.pq_dir)],
                half,
            )?,
            step(
                &pl.step_4_3,
                p,
                &[(4, &s.rgb0), (5, &s.rgb1), (6, &s.rgb2), (7, &s.vh_dir)],
                half,
            )?,
            step(
                &pl.write_output,
                p,
                &[(2, &out.buf), (4, &s.rgb0), (5, &s.rgb1), (6, &s.rgb2)],
                full,
            )?,
        ]);
        plumbing::submit_steps(ctx, &steps)?;
        steps.clear();
    }
    Ok(out)
}

/// Upload -> demosaic -> readback on one call: the harness and parity entry,
/// the shape `nr_gpu::apply_linear` has for the develop operators.
pub fn demosaic_image(
    ctx: &GpuContext,
    cfa_values: &[f32],
    width: u32,
    height: u32,
    cfa: &CFA,
    wb_coeffs: [f32; 4],
) -> Result<LinearImage, String> {
    let plane = GpuPlane::upload(ctx, cfa_values, width, height)?;
    let frame = demosaic_resident(ctx, &plane, cfa, wb_coeffs)?;
    let mut image = LinearImage {
        width,
        height,
        pixels: vec![[0.0_f32; 3]; (width as usize) * (height as usize)],
    };
    frame.download_into(ctx, &mut image)?;
    Ok(image)
}
