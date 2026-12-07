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

use super::super::weights::{self, Place};
use super::analysis::cell;
use super::dispatch::{
    APPLY, GF_APPLY, GF_COEFFICIENTS, HOLD, HOLD_REFS, Params, SPREAD, VEGETATION, pipelines, words,
};
use super::policy::{
    BAND_HIGH, BAND_LOW, BESIDE, CLIMB, CONTRAST, GF_EPSILON, GF_RADIUS, HOLD_DARK, HOLD_RADIUS,
    LEAF_SKY, LINE_FAR, LINE_NEAR, SURE_SKY,
};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::masks_semantic::OwnedMaskRaster;
use std::sync::Arc;

/// `raster` resampled to `frame`'s pixels at `place` of its canvas.
fn resampled(
    ctx: &GpuContext,
    raster: &OwnedMaskRaster,
    dims: (u32, u32),
    place: Place,
) -> Result<wgpu::Buffer, String> {
    let source = super::super::raster::upload(ctx, raster)?;
    let view = raster.data.view();
    let plane = weights::plane(ctx, dims)?;
    weights::pass(
        ctx,
        4,
        weights::Params {
            dims: [dims.0, dims.1, view.width, view.height],
            a: [1.0, 0.0, 0.0, 0.0],
            place: [
                place.origin.0,
                place.origin.1,
                place.canvas.0,
                place.canvas.1,
            ],
            ..weights::Params::default()
        },
        &[(2, &plane), (4, &source)],
    )?;
    Ok(plane)
}

/// The band on `frame`: the vegetation and the mountains resampled to it,
/// the grid from `grid_stats`, each pixel decided, the leaves' edge pixels
/// held between the sky and the leaf they mix; packed.
pub(super) fn apply_band(
    ctx: &GpuContext,
    frame: &GpuImage,
    (sky, snapped): (&wgpu::Buffer, &wgpu::Buffer),
    vegetation: &OwnedMaskRaster,
    mountains: Option<&OwnedMaskRaster>,
    place: Place,
    grid_stats: impl FnOnce(&wgpu::Buffer) -> Result<((u32, u32), Arc<wgpu::Buffer>), String>,
) -> Result<wgpu::Buffer, String> {
    let dims = (frame.width, frame.height);
    let leaves = resampled(ctx, vegetation, dims, place)?;
    let mountain_plane = match mountains {
        Some(raster) => resampled(ctx, raster, dims, place)?,
        None => words(ctx, 1, "mask-sky-colour-no-mountains")?,
    };
    let (grid, stats) = grid_stats(&leaves)?;
    let pw = dims.0.div_ceil(2);
    let out = words(
        ctx,
        u64::from(pw) * u64::from(dims.1),
        "mask-sky-colour-out",
    )?;
    let params = Params {
        fw: dims.0,
        fh: dims.1,
        pw,
        gw: grid.0,
        gh: grid.1,
        ox: place.origin.0,
        oy: place.origin.1,
        cell: cell(place.canvas),
        contrast: CONTRAST,
        lo: BAND_LOW,
        hi: BAND_HIGH,
        beside: BESIDE,
        line_far: LINE_FAR,
        line_near: LINE_NEAR,
        sure: SURE_SKY,
        leaf_sky: LEAF_SKY,
        hold_radius: HOLD_RADIUS,
        hold_dark: HOLD_DARK,
        mountains: u32::from(mountains.is_some()),
        // How far up sky added beside a roof looks for the model's sky.
        radius: (CLIMB * place.canvas.0.max(place.canvas.1) as f32).ceil() as u32,
        eps: GF_EPSILON,
        floor: crate::operators::masks_edge::LOG_FLOOR,
        gf_radius: GF_RADIUS,
        ..Params::default()
    };
    let banded = words(
        ctx,
        u64::from(pw) * u64::from(dims.1),
        "mask-sky-colour-band",
    )?;
    // The guided filter's two coefficients a pixel, as halves of one word.
    let coefficients = words(
        ctx,
        u64::from(dims.0) * u64::from(dims.1),
        "mask-sky-colour-coefficients",
    )?;
    let pipelines = pipelines(ctx);
    plumbing::submit_steps(
        ctx,
        &[
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[APPLY],
                &params,
                &[
                    (1, &frame.buf),
                    (2, sky),
                    (3, &leaves),
                    (4, stats.as_ref()),
                    (5, &mountain_plane),
                    (7, &banded),
                ],
                (pw, dims.1),
            )?,
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[SPREAD],
                &params,
                &[(2, &banded), (3, &leaves), (7, &out)],
                (pw, dims.1),
            )?,
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[GF_COEFFICIENTS],
                &params,
                &[(1, &frame.buf), (2, &out), (7, &coefficients)],
                dims,
            )?,
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[GF_APPLY],
                &params,
                &[
                    (1, &frame.buf),
                    (2, &out),
                    (3, &leaves),
                    (5, &coefficients),
                    (7, &banded),
                ],
                (pw, dims.1),
            )?,
            // The coefficients are spent: their plane takes the hold's
            // words.
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[HOLD_REFS],
                &params,
                &[
                    (1, &frame.buf),
                    (2, sky),
                    (3, &leaves),
                    (4, stats.as_ref()),
                    (5, &banded),
                    (6, snapped),
                    (7, &coefficients),
                ],
                dims,
            )?,
            plumbing::make_step_params(
                &ctx.device,
                &pipelines[HOLD],
                &params,
                &[
                    (2, &banded),
                    (4, stats.as_ref()),
                    (5, &coefficients),
                    (7, &out),
                ],
                (pw, dims.1),
            )?,
        ],
    )?;
    Ok(out)
}

/// The Vegetation mask's plane from its selections at full strength (`leaves`,
/// the model's vegetation; `edge`, the sky's colour edge; `snapped`, the
/// model's sky): `1 - edge` times the model's vegetation share of what it
/// does not call sky, then `density` (percent) and `invert`, as a finished
/// selection.
pub(in super::super) fn vegetation(
    ctx: &GpuContext,
    dims: (u32, u32),
    (leaves, edge, snapped): (&wgpu::Buffer, &wgpu::Buffer, &wgpu::Buffer),
    (density, invert): (f32, bool),
) -> Result<wgpu::Buffer, String> {
    let out = weights::plane(ctx, dims)?;
    let params = Params {
        fw: dims.0,
        fh: dims.1,
        density: (density / 100.0).clamp(0.0, 1.0),
        invert: u32::from(invert),
        ..Params::default()
    };
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[VEGETATION],
            &params,
            &[(3, leaves), (4, edge), (5, snapped), (6, &out)],
            dims,
        )?],
    )?;
    Ok(out)
}
