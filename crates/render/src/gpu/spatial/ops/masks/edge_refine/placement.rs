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

use super::dispatch::{
    COMPOSE, PACK, PLACE_TILE, Params, REACH_STEP, SCATTER, STATE_INIT, UNPACK_WINDOW, dispatch,
    layers, packed_row, push_extreme, step, words,
};
use super::packed_bytes;
use super::tile::TileBuffers;
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing;
use crate::operators::masks_edge::{
    self, FineTile, PLACEMENT_EPSILON, Placement, SHARPEN_HIGH, SHARPEN_LOW, SNAP_RADIUS,
    SNAP_REACH,
};

/// The window of a row-major host plane, plane by plane for `channels`.
fn host_window<const N: usize>(plane: &[[f32; N]], width: u32, window: [u32; 4]) -> Vec<f32> {
    let [x0, y0, x1, y1] = window.map(|v| v as usize);
    let width = width as usize;
    (0..N)
        .flat_map(|c| (y0..y1).flat_map(move |y| (x0..x1).map(move |x| plane[y * width + x][c])))
        .collect()
}

/// The placement's guide on the device, ready for any number of planes of
/// its size; the whole-image buffers are reused from plane to plane.
pub struct EdgeRefiner<'a> {
    ctx: &'a GpuContext,
    guide: &'a [[f32; 3]],
    dims: (u32, u32),
    placement: Placement,
    tile: TileBuffers,
    model: wgpu::Buffer,
    filtered: wgpu::Buffer,
    state: [wgpu::Buffer; 2],
    placed: wgpu::Buffer,
    snapped: wgpu::Buffer,
}

impl<'a> EdgeRefiner<'a> {
    /// `image`: the blurred `width` x `height` log guide, row-major.
    pub fn new(
        ctx: &'a GpuContext,
        image: &'a [[f32; 3]],
        width: u32,
        height: u32,
        placement: Placement,
    ) -> Result<Self, String> {
        let pixels = u64::from(width) * u64::from(height);
        if image.len() as u64 != pixels || pixels == 0 {
            return Err("edge placement guide does not match its size".into());
        }
        let dims = (width, height);
        let side = masks_edge::TILE + 2 * placement.halo();
        let packed = u64::from(packed_row(width)) * u64::from(height);
        Ok(Self {
            ctx,
            guide: image,
            dims,
            placement,
            tile: TileBuffers::new(ctx, (side.min(width), side.min(height)))?,
            model: layers(ctx, dims, 1, "mask-edge-model")?,
            filtered: words(ctx, packed, "mask-edge-filtered")?,
            state: [
                words(ctx, pixels, "mask-edge-state")?,
                words(ctx, pixels, "mask-edge-state")?,
            ],
            placed: words(ctx, packed, "mask-edge-placed")?,
            snapped: words(ctx, packed, "mask-edge-snapped")?,
        })
    }

    /// The windows the refiner was built for.
    pub fn placement(&self) -> Placement {
        self.placement
    }

    /// The placement of `plane`, a model plane resampled to the guide.
    pub fn place(&self, plane: &[f32]) -> Result<Vec<f32>, String> {
        let (ctx, dims) = (self.ctx, self.dims);
        let (width, height) = dims;
        if plane.len() != width as usize * height as usize {
            return Err("edge placement plane does not match the guide".into());
        }
        let pw = packed_row(width);
        self.initialize(plane)?;

        let halo = self.placement.halo();
        let tiles = masks_edge::tiles(dims, halo, halo, |rect| {
            masks_edge::plane_spread(plane, width, rect)
        });
        self.place_tiles(plane, &tiles)?;
        self.compose()?;
        self.snap_tiles(&tiles)?;
        let words = plumbing::download_u32(ctx, &self.snapped, pw as usize * height as usize)?;
        Ok(unpack(&words, width, height))
    }
    fn initialize(&self, plane: &[f32]) -> Result<(), String> {
        let ctx = self.ctx;
        let dims = self.dims;
        let (width, height) = dims;
        let pw = packed_row(width);
        ctx.queue
            .write_buffer(&self.model, 0, bytemuck::cast_slice(plane));
        let mut steps = Vec::new();
        dispatch(
            ctx,
            &mut steps,
            PACK,
            (pw, height),
            Params {
                w: width,
                h: height,
                pw,
                ..Params::default()
            },
            &[(1, &self.model), (10, &self.filtered)],
        )?;
        step(
            ctx,
            &mut steps,
            STATE_INIT,
            dims,
            Params::default(),
            &[(1, &self.model), (8, &self.state[0])],
        )?;
        plumbing::submit_steps(ctx, &steps)?;

        Ok(())
    }

    fn place_tiles(&self, plane: &[f32], tiles: &[FineTile]) -> Result<(), String> {
        let ctx = self.ctx;
        let width = self.dims.0;
        let pw = packed_row(width);
        let model_rows = plane
            .iter()
            .map(|value| [*value])
            .collect::<Vec<[f32; 1]>>();
        for tile in tiles {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let window = (wx1 - wx0, wy1 - wy0);
            ctx.queue.write_buffer(
                &self.tile.guide,
                0,
                bytemuck::cast_slice(&host_window(self.guide, width, tile.window)),
            );
            ctx.queue.write_buffer(
                &self.tile.window,
                0,
                bytemuck::cast_slice(&host_window(&model_rows, width, tile.window)),
            );
            let mut steps = Vec::new();
            for (layer, maximum) in [(0, true), (1, false)] {
                push_extreme(
                    ctx,
                    &mut steps,
                    window,
                    self.placement.band,
                    &self.tile.window,
                    &self.tile.scratch,
                    (&self.tile.pair, layer),
                    (maximum, true),
                )?;
            }
            self.tile.push_filter(
                ctx,
                &mut steps,
                window,
                (self.placement.radius, PLACEMENT_EPSILON),
                0,
            )?;
            let [x0, y0, x1, y1] = tile.interior;
            dispatch(
                ctx,
                &mut steps,
                PLACE_TILE,
                ((x1 - x0).div_ceil(2), y1 - y0),
                Params {
                    w: x1 - x0,
                    h: y1 - y0,
                    la: x0 - wx0,
                    lb: y0 - wy0,
                    ld: window.0,
                    wh: window.1,
                    pw,
                    ox: x0,
                    oy: y0,
                    fw: width,
                    ..Params::default()
                },
                &[
                    (1, &self.tile.result),
                    (2, &self.tile.window),
                    (6, &self.tile.pair),
                    (8, &self.state[0]),
                    (10, &self.filtered),
                ],
            )?;
            plumbing::submit_steps(ctx, &steps)?;
        }

        Ok(())
    }

    fn compose(&self) -> Result<(), String> {
        let ctx = self.ctx;
        let dims = self.dims;
        let (width, height) = dims;
        let pw = packed_row(width);
        let reach = self.placement.reach as usize;
        let mut steps = Vec::new();
        for k in 0..reach {
            step(
                ctx,
                &mut steps,
                REACH_STEP,
                dims,
                Params::default(),
                &[(7, &self.state[k % 2]), (8, &self.state[(k + 1) % 2])],
            )?;
        }
        dispatch(
            ctx,
            &mut steps,
            COMPOSE,
            (pw, height),
            Params {
                w: width,
                h: height,
                pw,
                lo: SHARPEN_LOW,
                hi: SHARPEN_HIGH,
                ..Params::default()
            },
            &[
                (1, &self.model),
                (9, &self.filtered),
                (7, &self.state[reach % 2]),
                (10, &self.placed),
            ],
        )?;
        plumbing::submit_steps(ctx, &steps)?;

        Ok(())
    }

    fn snap_tiles(&self, tiles: &[FineTile]) -> Result<(), String> {
        let ctx = self.ctx;
        let dims = self.dims;
        let width = dims.0;
        let pw = packed_row(width);
        // The closing snap on the same tiles; off them the placement kept
        // the model plane, flat there.
        plumbing::copy_buffer(ctx, &self.placed, &self.snapped, packed_bytes(dims));
        for tile in tiles {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let window = (wx1 - wx0, wy1 - wy0);
            ctx.queue.write_buffer(
                &self.tile.guide,
                0,
                bytemuck::cast_slice(&host_window(self.guide, width, tile.window)),
            );
            let mut steps = Vec::new();
            step(
                ctx,
                &mut steps,
                UNPACK_WINDOW,
                window,
                Params {
                    ox: wx0,
                    oy: wy0,
                    pw,
                    ..Params::default()
                },
                &[(9, &self.placed), (3, &self.tile.window)],
            )?;
            self.tile.push_snap(
                ctx,
                &mut steps,
                window,
                (SNAP_RADIUS, PLACEMENT_EPSILON),
                SNAP_REACH,
            )?;
            let [x0, y0, x1, y1] = tile.interior;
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
                &[(1, &self.tile.window), (10, &self.snapped)],
            )?;
            plumbing::submit_steps(ctx, &steps)?;
        }
        Ok(())
    }
}

/// A packed plane back to f32.
fn unpack(words: &[u32], width: u32, height: u32) -> Vec<f32> {
    let pw = packed_row(width) as usize;
    (0..height as usize)
        .flat_map(|y| {
            (0..width as usize).map(move |x| {
                let word = words[y * pw + x / 2] >> (16 * (x & 1));
                masks_edge::from_unorm16((word & 0xffff) as u16)
            })
        })
        .collect()
}
