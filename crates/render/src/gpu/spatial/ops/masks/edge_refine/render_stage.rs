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

use super::colour::ColourBuffers;
use super::dispatch::{
    COLOUR_TILE_LAYERS, CROP, FINISH, LOG_GUIDE, PACK, Params, SCATTER, TILE_LAYERS, dispatch,
    layers, packed_row, step, words,
};
use super::tile::TileBuffers;
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::masks_edge::{
    self, ColourBand, FINE_EPSILON, FINE_GUIDE_SIGMA, FINE_RADIUS, FineTile, LOG_FLOOR,
};

/// The largest window of `tiles`.
fn largest_window(tiles: &[FineTile]) -> (u32, u32) {
    tiles.iter().fold((1, 1), |largest, tile| {
        let [x0, y0, x1, y1] = tile.window;
        (largest.0.max(x1 - x0), largest.1.max(y1 - y0))
    })
}

/// Device bytes of the render stage's tile buffers.
pub(crate) fn fine_tile_bytes() -> u64 {
    let side = u64::from(masks_edge::TILE + 2 * masks_edge::fine_halo());
    side * side * 4 * TILE_LAYERS
}

/// Device bytes of the colour edge's tile buffers on `canvas`.
pub(crate) fn colour_tile_bytes(canvas: (u32, u32)) -> u64 {
    let side = u64::from(masks_edge::TILE + 2 * ColourBand::new(canvas).halo());
    side * side * 4 * COLOUR_TILE_LAYERS
}

/// Bytes of a packed plane of `dims`.
pub(crate) fn packed_bytes(dims: (u32, u32)) -> u64 {
    u64::from(packed_row(dims.0)) * u64::from(dims.1) * 4
}

/// The render stage on the device: `p`, a raster resampled to `frame`,
/// snapped to the frame's edges within `reach` pixels on `tiles`, then given
/// the colour edge on its tiles when `colour` names them, packed.
pub(crate) fn fine(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: &wgpu::Buffer,
    (tiles, reach): (&[FineTile], u32),
    colour: Option<(ColourBand, &[FineTile])>,
) -> Result<wgpu::Buffer, String> {
    let dims = (frame.width, frame.height);
    let pw = packed_row(dims.0);
    let out = words(ctx, u64::from(pw) * u64::from(dims.1), "mask-fine-out")?;
    let mut steps = Vec::new();
    dispatch(
        ctx,
        &mut steps,
        PACK,
        (pw, dims.1),
        Params {
            w: dims.0,
            h: dims.1,
            pw,
            ..Params::default()
        },
        &[(1, p), (10, &out)],
    )?;
    plumbing::submit_steps(ctx, &steps)?;
    if !tiles.is_empty() {
        snap(ctx, frame, p, &out, tiles, reach)?;
    }
    let Some((band, colour_tiles)) = colour.filter(|(_, tiles)| !tiles.is_empty()) else {
        return Ok(out);
    };
    // Each tile reads the snapped plane around its interior: the colour edge
    // writes a second plane.
    let coloured = words(ctx, u64::from(pw) * u64::from(dims.1), "mask-colour-out")?;
    plumbing::copy_buffer(ctx, &out, &coloured, packed_bytes(dims));
    let buffers = ColourBuffers::new(ctx, largest_window(colour_tiles))?;
    for tile in colour_tiles {
        let mut steps = Vec::new();
        buffers.push_tile(ctx, &mut steps, (frame, &out, &coloured), tile, band)?;
        plumbing::submit_steps(ctx, &steps)?;
    }
    Ok(coloured)
}

/// The render stage's snap of `p` on `frame`'s edges on `tiles`, into the
/// packed `out`.
fn snap(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: &wgpu::Buffer,
    out: &wgpu::Buffer,
    tiles: &[FineTile],
    reach: u32,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let pw = packed_row(dims.0);
    let tile = TileBuffers::new(ctx, largest_window(tiles))?;
    for fine_tile in tiles {
        let [wx0, wy0, wx1, wy1] = fine_tile.window;
        let window = (wx1 - wx0, wy1 - wy0);
        let offset = Params {
            ox: wx0,
            oy: wy0,
            fw: dims.0,
            ..Params::default()
        };
        let mut steps = Vec::new();
        step(
            ctx,
            &mut steps,
            LOG_GUIDE,
            window,
            Params {
                floor: LOG_FLOOR,
                ..offset
            },
            &[(5, &frame.buf), (3, &tile.guide)],
        )?;
        plumbing::push_gaussian_blur_layers(
            &mut steps,
            &ctx.device,
            plumbing::pipelines(ctx),
            &tile.guide,
            &tile.means,
            window,
            3,
            FINE_GUIDE_SIGMA,
        )?;
        step(
            ctx,
            &mut steps,
            CROP,
            window,
            offset,
            &[(1, p), (3, &tile.window)],
        )?;
        tile.push_snap(ctx, &mut steps, window, (FINE_RADIUS, FINE_EPSILON), reach)?;
        let [x0, y0, x1, y1] = fine_tile.interior;
        dispatch(
            ctx,
            &mut steps,
            SCATTER,
            ((x1 - x0).div_ceil(2), y1 - y0),
            Params {
                w: x1 - x0,
                h: y1 - y0,
                la: x0 - wx0,
                lb: y0 - wy0,
                ld: window.0,
                pw,
                ox: x0,
                oy: y0,
                ..Params::default()
            },
            &[(1, &tile.window), (10, out)],
        )?;
        plumbing::submit_steps(ctx, &steps)?;
    }
    Ok(())
}

/// A packed selection plane of `dims` with `density` (0..100) and `invert`,
/// into a new f32 plane.
pub(crate) fn unpack_selection(
    ctx: &GpuContext,
    packed: &wgpu::Buffer,
    dims: (u32, u32),
    density: f32,
    invert: bool,
) -> Result<wgpu::Buffer, String> {
    let out = layers(ctx, dims, 1, "mask-selection")?;
    let mut steps = Vec::new();
    step(
        ctx,
        &mut steps,
        FINISH,
        dims,
        Params {
            mode: u32::from(invert),
            lo: (density / 100.0).clamp(0.0, 1.0),
            pw: packed_row(dims.0),
            ..Params::default()
        },
        &[(9, packed), (3, &out)],
    )?;
    plumbing::submit_steps(ctx, &steps)?;
    Ok(out)
}

/// The render stage's tiles of a `dims` buffer at `origin` of `canvas`,
/// carrying `raster`, within `reach` pixels.
pub(crate) fn fine_tiles(
    raster: crate::operators::masks_semantic::RasterRef<'_>,
    canvas: (u32, u32),
    origin: (u32, u32),
    dims: (u32, u32),
    reach: u32,
) -> Vec<FineTile> {
    masks_edge::tiles(dims, masks_edge::fine_halo(), reach, |rect| {
        masks_edge::raster_spread(raster, canvas, origin, rect)
    })
}
