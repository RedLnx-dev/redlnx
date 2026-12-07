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

use super::cache::{Kept, StatsKey, keep};
use super::dispatch::{
    CELL_STATS, CELL_SUMS, HORIZON, LOWEST_SKY, NEAR_H, NEAR_V, Params, pipelines, words,
};
use super::policy::{
    BAND_HIGH, BAND_LOW, BESIDE, BLURRED_LAYERS, CELL_LAYERS, CONTRAST, GRID_LONG, HORIZON_FADE,
    HORIZON_MARGIN, HORIZON_REACH, LEAF_SKY, REACH, SIGMA_NEAR, SIGMA_WIDE, SKY_REACH, STAT_LAYERS,
    SUPPORT, SURE_SKY,
};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use std::sync::Arc;

/// Canvas pixels per cell side on `canvas`.
pub(super) fn cell(canvas: (u32, u32)) -> f32 {
    canvas.0.max(canvas.1) as f32 / GRID_LONG as f32
}

/// The coarse grid of `canvas`.
pub(super) fn grid(canvas: (u32, u32)) -> (u32, u32) {
    let cell = cell(canvas);
    (
        ((canvas.0 as f32 / cell).ceil() as u32).max(1),
        ((canvas.1 as f32 / cell).ceil() as u32).max(1),
    )
}

/// The cell stats of the whole canvas `frame`: its packed sky plane `sky` and
/// its vegetation plane.
fn measure(
    ctx: &GpuContext,
    frame: &GpuImage,
    sky: &wgpu::Buffer,
    vegetation: &wgpu::Buffer,
) -> Result<((u32, u32), wgpu::Buffer), String> {
    let canvas = (frame.width, frame.height);
    let (gw, gh) = grid(canvas);
    let cells = u64::from(gw) * u64::from(gh);
    let base = Params {
        fw: frame.width,
        fh: frame.height,
        pw: frame.width.div_ceil(2),
        gw,
        gh,
        cell: cell(canvas),
        sure: SURE_SKY,
        leaf_sky: LEAF_SKY,
        support: SUPPORT,
        contrast: CONTRAST,
        lo: BAND_LOW,
        hi: BAND_HIGH,
        beside: BESIDE,
        radius: (REACH * GRID_LONG as f32).ceil() as u32,
        ..Params::default()
    };
    let sums = words(ctx, CELL_LAYERS * cells, "mask-sky-cells")?;
    let near_blur = words(ctx, u64::from(BLURRED_LAYERS) * cells, "mask-sky-near")?;
    let wide_blur = words(ctx, u64::from(BLURRED_LAYERS) * cells, "mask-sky-wide")?;
    let scratch = words(ctx, u64::from(BLURRED_LAYERS) * cells, "mask-sky-scratch")?;
    let row_near = words(ctx, cells, "mask-sky-row-near")?;
    // The near-vegetation cells, one horizon row per column, the near-sky
    // cells.
    let near = words(ctx, 2 * cells + u64::from(gw), "mask-sky-near")?;
    let stats = words(ctx, STAT_LAYERS * cells, "mask-sky-stats")?;
    let pipelines = pipelines(ctx);
    let cells_of = |fraction: f32| (fraction * GRID_LONG as f32).ceil() as u32;
    let step_with = |entry: usize, params: Params, grid, bindings: &[(u32, &wgpu::Buffer)]| {
        plumbing::make_step_params(&ctx.device, &pipelines[entry], &params, bindings, grid)
    };
    let step_on = |entry: usize, radius: u32, grid, bindings: &[(u32, &wgpu::Buffer)]| {
        step_with(entry, Params { radius, ..base }, grid, bindings)
    };
    // Sum layers near_h reads: the vegetation count and the sure sky's.
    let (vegetation_layer, sky_layer) = (8, 0);
    let sky_reach = Params {
        radius: cells_of(SKY_REACH),
        ..base
    };
    let step = |entry: usize, bindings: &[(u32, &wgpu::Buffer)]| {
        step_on(entry, base.radius, (gw, gh), bindings)
    };
    plumbing::submit_steps(
        ctx,
        &[step(
            CELL_SUMS,
            &[(1, &frame.buf), (2, sky), (3, vegetation), (6, &sums)],
        )?],
    )?;
    let blurred = u64::from(BLURRED_LAYERS) * cells * 4;
    plumbing::copy_buffer(ctx, &sums, &near_blur, blurred);
    plumbing::copy_buffer(ctx, &sums, &wide_blur, blurred);
    let mut steps = Vec::new();
    for (target, sigma) in [(&near_blur, SIGMA_NEAR), (&wide_blur, SIGMA_WIDE)] {
        plumbing::push_gaussian_blur_layers(
            &mut steps,
            &ctx.device,
            plumbing::pipelines(ctx),
            target,
            &scratch,
            (gw, gh),
            BLURRED_LAYERS,
            sigma * GRID_LONG as f32,
        )?;
    }
    steps.push(step_with(
        NEAR_H,
        Params {
            layer: vegetation_layer,
            ..base
        },
        (gw, gh),
        &[(3, &sums), (6, &row_near)],
    )?);
    steps.push(step(NEAR_V, &[(3, &row_near), (6, &near)])?);
    steps.push(step_on(
        LOWEST_SKY,
        0,
        (gw, 1),
        &[(3, &sums), (6, &row_near)],
    )?);
    steps.push(step_on(
        HORIZON,
        cells_of(HORIZON_REACH),
        (gw, 1),
        &[(3, &row_near), (6, &near)],
    )?);
    steps.push(step_with(
        NEAR_H,
        Params {
            layer: sky_layer,
            ..sky_reach
        },
        (gw, gh),
        &[(3, &sums), (6, &row_near)],
    )?);
    steps.push(step_with(
        NEAR_V,
        Params {
            offset: (cells + u64::from(gw)) as u32,
            ..sky_reach
        },
        (gw, gh),
        &[(3, &row_near), (6, &near)],
    )?);
    steps.push(step_with(
        CELL_STATS,
        Params {
            radius: cells_of(HORIZON_MARGIN),
            // The horizon's fade half-height, in cells.
            offset: cells_of(HORIZON_FADE),
            ..base
        },
        (gw, gh),
        &[(3, &near_blur), (4, &wide_blur), (5, &near), (6, &stats)],
    )?);
    plumbing::submit_steps(ctx, &steps)?;
    Ok(((gw, gh), stats))
}

/// The grid of the whole canvas `frame`, measured and kept for `key`.
pub(super) fn measured(
    ctx: &GpuContext,
    frame: &GpuImage,
    sky: &wgpu::Buffer,
    leaves: &wgpu::Buffer,
    key: StatsKey,
) -> Result<((u32, u32), Arc<wgpu::Buffer>), String> {
    // Once per sky and vegetation raster: the waits bound its own device time.
    crate::gpu::context::wait_for_device(&ctx.device)?;
    let started = std::time::Instant::now();
    let (grid, stats) = measure(ctx, frame, sky, leaves)?;
    crate::gpu::context::wait_for_device(&ctx.device)?;
    redlnx_common::trace_event!(
        "sky_colour_stats_measured",
        "width={} height={} grid={} elapsed_ms={}",
        frame.width,
        frame.height,
        format!("{}x{}", grid.0, grid.1),
        started.elapsed().as_millis() as u64
    );
    let stats = Arc::new(stats);
    keep(Kept {
        key,
        grid,
        stats: stats.clone(),
        device: ctx.device.clone(),
    });
    Ok((grid, stats))
}
