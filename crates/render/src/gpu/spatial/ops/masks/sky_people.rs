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

//! The Sky's edge against the people the hair matting drew, at the photo's
//! own size, on the device (`mask_sky_people.wgsl`), after the Sky's own edge
//! stages: the landscape model keeps the ridges and the leaves, the matte
//! draws the hair.

use super::{
    raster,
    weights::{self, Params as WeightParams, Place},
};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::masks_semantic::OwnedMaskRaster;
use bytemuck::{Pod, Zeroable};

/// The least matte weight that is part of a person at the sky's edge, as
/// the producer's `PEOPLE_EDGE`.
const EDGE: f32 = 0.02;
/// How far past a person, as a fraction of the sky raster's long side, the
/// landscape model's sky is read as the sky behind them: past its halo round
/// a head (3-5 px on a 4928 px frame, 2 px of its 2048 raster), short of
/// the rocks and the sea under the horizon.
const BEHIND: f32 = 0.002;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    fw: u32,
    fh: u32,
    pw: u32,
    edge: f32,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

/// The sky behind the people: the sky raster dilated by [`BEHIND`] on its own
/// grid (the separable max of `extreme`), sampled on `frame`.
fn sky_behind(
    ctx: &GpuContext,
    dims: (u32, u32),
    sky_raster: &OwnedMaskRaster,
    place: Place,
) -> Result<wgpu::Buffer, String> {
    let view = sky_raster.data.view();
    let grid = (view.width, view.height);
    let reach = (BEHIND * grid.0.max(grid.1) as f32).round().max(1.0) as u32;
    let source = raster::upload(ctx, sky_raster)?;
    let across = weights::plane(ctx, grid)?;
    let dilated = weights::plane(ctx, grid)?;
    for (direction, input, output) in [(0, &*source, &across), (1, &across, &dilated)] {
        weights::pass(
            ctx,
            2,
            WeightParams {
                dims: [grid.0, grid.1, reach, direction],
                a: [1.0, 0.0, 0.0, 0.0],
                ..WeightParams::default()
            },
            &[(2, output), (4, input)],
        )?;
    }
    let sampled = weights::plane(ctx, dims)?;
    weights::pass(
        ctx,
        4,
        WeightParams {
            dims: [dims.0, dims.1, grid.0, grid.1],
            a: [1.0, 0.0, 0.0, 0.0],
            place: [
                place.origin.0,
                place.origin.1,
                place.canvas.0,
                place.canvas.1,
            ],
            ..WeightParams::default()
        },
        &[(2, &sampled), (4, &dilated)],
    )?;
    Ok(sampled)
}

/// The packed Sky plane `sky` on `frame` with the `people` raster's edge;
/// `sky_raster`, the Sky's raster, says what lies behind the people.
pub(super) fn edge(
    ctx: &GpuContext,
    frame: &GpuImage,
    sky: &wgpu::Buffer,
    sky_raster: &OwnedMaskRaster,
    people: &OwnedMaskRaster,
    place: Place,
) -> Result<wgpu::Buffer, String> {
    let pipeline = PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-sky-people",
            include_str!("../../shaders/mask_sky_people.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "main")
    });
    let dims = (frame.width, frame.height);
    let view = people.data.view();
    let source = raster::upload(ctx, people)?;
    let sampled = weights::plane(ctx, dims)?;
    weights::pass(
        ctx,
        4,
        WeightParams {
            dims: [dims.0, dims.1, view.width, view.height],
            a: [1.0, 0.0, 0.0, 0.0],
            place: [
                place.origin.0,
                place.origin.1,
                place.canvas.0,
                place.canvas.1,
            ],
            ..WeightParams::default()
        },
        &[(2, &sampled), (4, &source)],
    )?;
    let behind = sky_behind(ctx, dims, sky_raster, place)?;
    let params = Params {
        fw: dims.0,
        fh: dims.1,
        pw: dims.0.div_ceil(2),
        edge: EDGE,
    };
    let out = plumbing::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("mask-sky-people-out"),
            size: u64::from(params.pw) * u64::from(dims.1) * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            pipeline,
            &params,
            &[(1, &sampled), (2, sky), (3, &out), (4, &behind)],
            (params.pw, dims.1),
        )?],
    )?;
    Ok(out)
}
