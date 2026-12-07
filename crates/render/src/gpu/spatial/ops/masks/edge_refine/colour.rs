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
    COLOUR_GUIDE, COLOUR_PREP, COLOUR_TILE, CONTOUR_H, CONTOUR_V, Params, RUN_H, RUN_V,
    UNPACK_WINDOW, dispatch, layers, packed_row, step,
};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::masks_edge::{
    COLOUR_NOISE_FLOOR, COLOUR_SEPARATION_GUARD, COLOUR_SNR_HIGH, COLOUR_SNR_LOW, COLOUR_SUMS,
    ColourBand, FineTile,
};

/// The f32 buffers one colour tile works in, sized for the largest window.
pub(super) struct ColourBuffers {
    pub(super) guide: wgpu::Buffer,
    pub(super) selection: wgpu::Buffer,
    pub(super) contour: wgpu::Buffer,
    pub(super) sums: wgpu::Buffer,
    pub(super) scratch: wgpu::Buffer,
}

impl ColourBuffers {
    pub(super) fn new(ctx: &GpuContext, dims: (u32, u32)) -> Result<Self, String> {
        let sums = u64::from(COLOUR_SUMS);
        Ok(Self {
            guide: layers(ctx, dims, 3, "mask-colour-guide")?,
            selection: layers(ctx, dims, 1, "mask-colour-selection")?,
            contour: layers(ctx, dims, 1, "mask-colour-contour")?,
            sums: layers(ctx, dims, sums, "mask-colour-sums")?,
            scratch: layers(ctx, dims, sums, "mask-colour-scratch")?,
        })
    }

    /// The colour edge of the packed selection `plane` on `frame`, on one
    /// tile, packed into `out`.
    pub(super) fn push_tile(
        &self,
        ctx: &GpuContext,
        steps: &mut Vec<plumbing::PassStep>,
        (frame, plane, out): (&GpuImage, &wgpu::Buffer, &wgpu::Buffer),
        tile: &FineTile,
        band: ColourBand,
    ) -> Result<(), String> {
        let [wx0, wy0, wx1, wy1] = tile.window;
        let window = (wx1 - wx0, wy1 - wy0);
        let pw = packed_row(frame.width);
        let offset = Params {
            ox: wx0,
            oy: wy0,
            fw: frame.width,
            pw,
            ..Params::default()
        };
        step(
            ctx,
            steps,
            COLOUR_GUIDE,
            window,
            offset,
            &[(5, &frame.buf), (3, &self.guide)],
        )?;
        step(
            ctx,
            steps,
            UNPACK_WINDOW,
            window,
            offset,
            &[(9, plane), (3, &self.selection)],
        )?;
        let reach = Params {
            radius: band.reach(),
            ..Params::default()
        };
        step(
            ctx,
            steps,
            CONTOUR_V,
            window,
            reach,
            &[(1, &self.selection), (3, &self.scratch)],
        )?;
        step(
            ctx,
            steps,
            CONTOUR_H,
            window,
            reach,
            &[(1, &self.selection), (2, &self.scratch), (3, &self.contour)],
        )?;
        step(
            ctx,
            steps,
            COLOUR_PREP,
            window,
            Params {
                radius: band.band,
                ..Params::default()
            },
            &[
                (1, &self.guide),
                (2, &self.selection),
                (6, &self.contour),
                (3, &self.sums),
            ],
        )?;
        let sums = Params {
            w: window.0,
            h: window.1,
            radius: band.window(),
            mode: COLOUR_SUMS,
            ..Params::default()
        };
        dispatch(
            ctx,
            steps,
            RUN_H,
            (window.1, COLOUR_SUMS),
            sums,
            &[(1, &self.sums), (3, &self.scratch)],
        )?;
        dispatch(
            ctx,
            steps,
            RUN_V,
            (window.0, COLOUR_SUMS),
            sums,
            &[(1, &self.scratch), (3, &self.sums)],
        )?;
        let [x0, y0, x1, y1] = tile.interior;
        dispatch(
            ctx,
            steps,
            COLOUR_TILE,
            ((x1 - x0).div_ceil(2), y1 - y0),
            Params {
                w: x1 - x0,
                h: y1 - y0,
                radius: band.band,
                la: x0 - wx0,
                lb: y0 - wy0,
                ld: window.0,
                wh: window.1,
                pw,
                ox: x0,
                oy: y0,
                eps: COLOUR_SEPARATION_GUARD,
                lo: COLOUR_SNR_LOW,
                hi: COLOUR_SNR_HIGH,
                floor: COLOUR_NOISE_FLOOR,
                t0: band.seam(),
                ..Params::default()
            },
            &[
                (1, &self.guide),
                (2, &self.selection),
                (6, &self.contour),
                (3, &self.sums),
                (10, out),
            ],
        )
    }
}
