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

//! The Subject's edge pixels at the subject's share of their light, on the
//! device (`mask_subject_share.wgsl`), after the render stage's snap: the
//! model says where the subject is, the photo's light draws its last pixels.

use super::edge_refine::{self, FineKey};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;

/// How far an edge pixel looks for the sure subject and background, in
/// raster pixels, and at most in canvas pixels: across the snapped edge's
/// whole transition.
const RADIUS_RASTER_PX: f32 = 2.0;
const MAX_RADIUS: u32 = 16;
/// A sure subject pixel's least weight; a sure background pixel's most.
const SURE: f32 = 0.98;
const BACKGROUND: f32 = 0.05;
/// The tolerance at the subject's end of the line from its light to the
/// background's, in line lengths.
const EPS: f32 = 0.07;
const FLOOR: f32 = 1e-4;
/// Rows per submission of the share: each pixel reads its whole radius, so a
/// full frame in one would pass the submission ceiling on a large canvas.
const BAND_ROWS: u32 = 128;
/// The guided filter that eases the share's change onto the photo: window
/// radius (canvas pixels) and regularization (log2 luminance squared), as the
/// sky's band.
const GF_RADIUS: u32 = 2;
const GF_EPSILON: f32 = 1e-3;

/// Canvas pixels a region must be developed with around it for the share to
/// match the whole canvas's: the sure flags' 3x3, the radius, the 3x3, the
/// guided filter's two windows.
pub(super) fn halo() -> u32 {
    1 + MAX_RADIUS + 1 + 2 * GF_RADIUS
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct Params {
    fw: u32,
    fh: u32,
    pw: u32,
    qw: u32,
    radius: u32,
    sure: f32,
    background: f32,
    eps: f32,
    floor: f32,
    y0: u32,
    gf_radius: u32,
    gf_eps: f32,
}

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 4]> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 4] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-subject-share",
            include_str!("../../shaders/mask_subject_share.wgsl"),
        );
        ["sure", "share", "gf_coefficients", "gf_apply"]
            .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

fn words(ctx: &GpuContext, count: u64, label: &'static str) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size: count.max(1) * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )
}

/// The packed Subject plane `snapped` (the render stage's result for `key`)
/// on `frame`, its edge pixels at the subject's share of their light; the
/// render stage scaled the raster up by `scale`. Packed, kept with the render
/// stage's planes so the sliders never run it again.
pub(super) fn edge(
    ctx: &GpuContext,
    frame: &GpuImage,
    snapped: &wgpu::Buffer,
    key: FineKey,
    scale: f32,
) -> Result<Arc<wgpu::Buffer>, String> {
    let plane = FineKey {
        content_id: format!("{}+share", key.content_id),
        ..key
    };
    edge_refine::cached_plane(ctx, plane, || {
        let dims = (frame.width, frame.height);
        let params = Params {
            fw: dims.0,
            fh: dims.1,
            pw: dims.0.div_ceil(2),
            qw: dims.0.div_ceil(16),
            radius: ((RADIUS_RASTER_PX * scale).ceil() as u32).clamp(1, MAX_RADIUS),
            sure: SURE,
            background: BACKGROUND,
            eps: EPS,
            floor: FLOOR,
            gf_radius: GF_RADIUS,
            gf_eps: GF_EPSILON,
            ..Params::default()
        };
        let flags = words(
            ctx,
            u64::from(params.qw) * u64::from(dims.1),
            "mask-subject-share-flags",
        )?;
        let out = words(
            ctx,
            u64::from(params.pw) * u64::from(dims.1),
            "mask-subject-share-out",
        )?;
        let pipelines = pipelines(ctx);
        plumbing::submit_steps(
            ctx,
            &[plumbing::make_step_params(
                &ctx.device,
                &pipelines[0],
                &params,
                &[(2, snapped), (3, &flags)],
                (params.qw, dims.1),
            )?],
        )?;
        for y0 in (0..dims.1).step_by(BAND_ROWS as usize) {
            plumbing::submit_steps(
                ctx,
                &[plumbing::make_step_params(
                    &ctx.device,
                    &pipelines[1],
                    &Params { y0, ..params },
                    &[(1, &frame.buf), (2, snapped), (4, &flags), (5, &out)],
                    (params.pw, BAND_ROWS.min(dims.1 - y0)),
                )?],
            )?;
        }
        // The change eased by the guided filter, written over the share.
        let coefficients = words(
            ctx,
            u64::from(dims.0) * u64::from(dims.1),
            "mask-subject-share-coefficients",
        )?;
        plumbing::submit_steps(
            ctx,
            &[
                plumbing::make_step_params(
                    &ctx.device,
                    &pipelines[2],
                    &params,
                    &[(1, &frame.buf), (2, snapped), (6, &coefficients), (7, &out)],
                    dims,
                )?,
                plumbing::make_step_params(
                    &ctx.device,
                    &pipelines[3],
                    &params,
                    &[(1, &frame.buf), (2, snapped), (5, &out), (6, &coefficients)],
                    (params.pw, dims.1),
                )?,
            ],
        )?;
        Ok(out)
    })
}
