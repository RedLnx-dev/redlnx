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

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing;
use crate::operators::masks_edge::COLOUR_SUMS;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Params {
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) radius: u32,
    pub(super) mode: u32,
    pub(super) la: u32,
    pub(super) lb: u32,
    pub(super) ld: u32,
    pub(super) pw: u32,
    pub(super) eps: f32,
    pub(super) lo: f32,
    pub(super) hi: f32,
    pub(super) floor: f32,
    pub(super) ox: u32,
    pub(super) oy: u32,
    pub(super) fw: u32,
    pub(super) wh: u32,
    pub(super) t0: f32,
    pub(super) t1: f32,
    pub(super) pad0: f32,
    pub(super) pad1: f32,
}

pub(super) const ENTRIES: [&str; 25] = [
    "log_guide",
    "crop",
    "box_h",
    "box_v",
    "inverse",
    "coefficients",
    "combine",
    "extreme_h",
    "extreme_v",
    "pack",
    "scatter",
    "state_init",
    "place_tile",
    "reach_step",
    "compose",
    "finish",
    "steepen",
    "unpack_window",
    "colour_guide",
    "contour_v",
    "contour_h",
    "colour_prep",
    "run_h",
    "run_v",
    "colour_tile",
];
pub(super) const LOG_GUIDE: usize = 0;
pub(super) const CROP: usize = 1;
pub(super) const BOX_H: usize = 2;
pub(super) const BOX_V: usize = 3;
pub(super) const INVERSE: usize = 4;
pub(super) const COEFFICIENTS: usize = 5;
pub(super) const COMBINE: usize = 6;
pub(super) const EXTREME_H: usize = 7;
pub(super) const EXTREME_V: usize = 8;
pub(super) const PACK: usize = 9;
pub(super) const SCATTER: usize = 10;
pub(super) const STATE_INIT: usize = 11;
pub(super) const PLACE_TILE: usize = 12;
pub(super) const REACH_STEP: usize = 13;
pub(super) const COMPOSE: usize = 14;
pub(super) const FINISH: usize = 15;
pub(super) const STEEPEN: usize = 16;
pub(super) const UNPACK_WINDOW: usize = 17;
pub(super) const COLOUR_GUIDE: usize = 18;
pub(super) const CONTOUR_V: usize = 19;
pub(super) const CONTOUR_H: usize = 20;
pub(super) const COLOUR_PREP: usize = 21;
pub(super) const RUN_H: usize = 22;
pub(super) const RUN_V: usize = 23;
pub(super) const COLOUR_TILE: usize = 24;

/// Layers of a tile's buffers: guide 3, means 3, covariance 6, coefficients
/// 4, the plane's window, a band or range pair, the result, a scratch.
pub(super) const TILE_LAYERS: u64 = 21;

/// Layers of a colour tile's buffers: guide 3, the selection, the contour
/// distance, the window sums and their scratch.
pub(super) const COLOUR_TILE_LAYERS: u64 = 5 + 2 * COLOUR_SUMS as u64;

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 25]> =
    crate::gpu::context::DeviceCell::new();

pub(super) fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 25] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-edge-refine",
            include_str!("../../../shaders/mask_edge_refine.wgsl"),
        );
        ENTRIES.map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

/// `count` f32 planes of `dims` in one buffer.
pub(super) fn layers(
    ctx: &GpuContext,
    dims: (u32, u32),
    count: u64,
    label: &'static str,
) -> Result<wgpu::Buffer, String> {
    words(ctx, count * u64::from(dims.0) * u64::from(dims.1), label)
}

/// A buffer of `count` 32-bit words.
pub(in super::super) fn words(
    ctx: &GpuContext,
    count: u64,
    label: &'static str,
) -> Result<wgpu::Buffer, String> {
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

/// Words per row of a packed plane `width` pixels wide.
pub(super) fn packed_row(width: u32) -> u32 {
    width.div_ceil(2)
}

/// One pass over `dims` with `params` (dims filled in).
pub(super) fn step(
    ctx: &GpuContext,
    steps: &mut Vec<plumbing::PassStep>,
    entry: usize,
    dims: (u32, u32),
    params: Params,
    bindings: &[(u32, &wgpu::Buffer)],
) -> Result<(), String> {
    let params = Params {
        w: dims.0,
        h: dims.1,
        ..params
    };
    dispatch(ctx, steps, entry, dims, params, bindings)
}

/// One pass of `params` over a `grid` of threads.
pub(super) fn dispatch(
    ctx: &GpuContext,
    steps: &mut Vec<plumbing::PassStep>,
    entry: usize,
    grid: (u32, u32),
    params: Params,
    bindings: &[(u32, &wgpu::Buffer)],
) -> Result<(), String> {
    steps.push(plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[entry],
        &params,
        bindings,
        grid,
    )?);
    Ok(())
}

/// The window mean of `src` layer `la` (times `factor` layer `lb`) into
/// `dst` layer `ld`, through `scratch`.
#[allow(clippy::too_many_arguments)] // sources, scratch and target with their layers
pub(super) fn push_box(
    ctx: &GpuContext,
    steps: &mut Vec<plumbing::PassStep>,
    dims: (u32, u32),
    radius: u32,
    (src, la): (&wgpu::Buffer, u32),
    factor: Option<(&wgpu::Buffer, u32)>,
    scratch: &wgpu::Buffer,
    (dst, ld): (&wgpu::Buffer, u32),
) -> Result<(), String> {
    let (aux, lb) = factor.unwrap_or((src, 0));
    let horizontal = Params {
        radius,
        mode: u32::from(factor.is_some()),
        la,
        lb,
        ..Params::default()
    };
    step(
        ctx,
        steps,
        BOX_H,
        dims,
        horizontal,
        &[(1, src), (2, aux), (3, scratch)],
    )?;
    let vertical = Params {
        radius,
        ld,
        ..Params::default()
    };
    step(ctx, steps, BOX_V, dims, vertical, &[(1, scratch), (3, dst)])
}

/// Window minimum or maximum (`maximum`) of `src` (thresholded at 0.5 when
/// `binary`) into `dst` layer `ld`.
#[allow(clippy::too_many_arguments)] // source, scratch and target with the filter's shape
pub(super) fn push_extreme(
    ctx: &GpuContext,
    steps: &mut Vec<plumbing::PassStep>,
    dims: (u32, u32),
    radius: u32,
    src: &wgpu::Buffer,
    scratch: &wgpu::Buffer,
    (dst, ld): (&wgpu::Buffer, u32),
    (maximum, binary): (bool, bool),
) -> Result<(), String> {
    let horizontal = Params {
        radius,
        mode: u32::from(maximum) | (u32::from(binary) << 1),
        ..Params::default()
    };
    step(
        ctx,
        steps,
        EXTREME_H,
        dims,
        horizontal,
        &[(1, src), (3, scratch)],
    )?;
    let vertical = Params {
        radius,
        mode: u32::from(maximum),
        ld,
        ..Params::default()
    };
    step(
        ctx,
        steps,
        EXTREME_V,
        dims,
        vertical,
        &[(1, scratch), (3, dst)],
    )
}
