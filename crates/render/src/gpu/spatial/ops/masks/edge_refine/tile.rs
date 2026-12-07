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
    COEFFICIENTS, COMBINE, INVERSE, Params, STEEPEN, layers, push_box, push_extreme, step,
};
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing;
use crate::operators::masks_edge::{
    FINE_GENTLE_PX, FINE_SHARPEN_HIGH, FINE_SHARPEN_LOW, FINE_STEEP_PX, FINE_TAIL_HIGH,
    FINE_TAIL_LOW,
};

/// The f32 buffers one tile works in, sized for the largest window.
pub(super) struct TileBuffers {
    pub(super) guide: wgpu::Buffer,
    pub(super) means: wgpu::Buffer,
    pub(super) cov_a: wgpu::Buffer,
    pub(super) cov_b: wgpu::Buffer,
    pub(super) coefficients: wgpu::Buffer,
    pub(super) window: wgpu::Buffer,
    pub(super) pair: wgpu::Buffer,
    pub(super) result: wgpu::Buffer,
    pub(super) scratch: wgpu::Buffer,
}

impl TileBuffers {
    pub(super) fn new(ctx: &GpuContext, dims: (u32, u32)) -> Result<Self, String> {
        Ok(Self {
            guide: layers(ctx, dims, 3, "mask-edge-guide")?,
            means: layers(ctx, dims, 3, "mask-edge-means")?,
            cov_a: layers(ctx, dims, 3, "mask-edge-cov-a")?,
            cov_b: layers(ctx, dims, 3, "mask-edge-cov-b")?,
            coefficients: layers(ctx, dims, 4, "mask-edge-coefficients")?,
            window: layers(ctx, dims, 1, "mask-edge-window")?,
            pair: layers(ctx, dims, 2, "mask-edge-pair")?,
            result: layers(ctx, dims, 1, "mask-edge-result")?,
            scratch: layers(ctx, dims, 1, "mask-edge-scratch")?,
        })
    }

    /// The snap of the window plane on the guide, both `dims`: its guided
    /// filter kept within its range `reach` pixels around, steepened, back
    /// into `window`.
    pub(super) fn push_snap(
        &self,
        ctx: &GpuContext,
        steps: &mut Vec<plumbing::PassStep>,
        dims: (u32, u32),
        filter: (u32, f32),
        reach: u32,
    ) -> Result<(), String> {
        for (layer, maximum) in [(0, false), (1, true)] {
            push_extreme(
                ctx,
                steps,
                dims,
                reach,
                &self.window,
                &self.scratch,
                (&self.pair, layer),
                (maximum, false),
            )?;
        }
        self.push_filter(ctx, steps, dims, filter, 1)?;
        step(
            ctx,
            steps,
            STEEPEN,
            dims,
            Params {
                lo: 1.0 / FINE_GENTLE_PX,
                hi: 1.0 / FINE_STEEP_PX,
                eps: FINE_SHARPEN_LOW,
                floor: FINE_SHARPEN_HIGH,
                t0: FINE_TAIL_LOW,
                t1: FINE_TAIL_HIGH,
                ..Params::default()
            },
            &[(1, &self.result), (3, &self.window)],
        )
    }

    /// The guided filter of the window plane against the guide, both `dims`,
    /// into `result`; `mode` 1 clamps it to the `pair` range.
    pub(super) fn push_filter(
        &self,
        ctx: &GpuContext,
        steps: &mut Vec<plumbing::PassStep>,
        dims: (u32, u32),
        (radius, eps): (u32, f32),
        mode: u32,
    ) -> Result<(), String> {
        for c in 0..3 {
            push_box(
                ctx,
                steps,
                dims,
                radius,
                (&self.guide, c),
                None,
                &self.scratch,
                (&self.means, c),
            )?;
        }
        for (k, (i, j)) in [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)]
            .into_iter()
            .enumerate()
        {
            let target = if k < 3 { &self.cov_a } else { &self.cov_b };
            push_box(
                ctx,
                steps,
                dims,
                radius,
                (&self.guide, i),
                Some((&self.guide, j)),
                &self.scratch,
                (target, k as u32 % 3),
            )?;
        }
        step(
            ctx,
            steps,
            INVERSE,
            dims,
            Params {
                eps,
                ..Params::default()
            },
            &[(1, &self.means), (3, &self.cov_a), (4, &self.cov_b)],
        )?;
        push_box(
            ctx,
            steps,
            dims,
            radius,
            (&self.window, 0),
            None,
            &self.scratch,
            (&self.coefficients, 3),
        )?;
        for c in 0..3 {
            push_box(
                ctx,
                steps,
                dims,
                radius,
                (&self.guide, c),
                Some((&self.window, 0)),
                &self.scratch,
                (&self.coefficients, c),
            )?;
        }
        step(
            ctx,
            steps,
            COEFFICIENTS,
            dims,
            Params::default(),
            &[
                (1, &self.means),
                (2, &self.cov_a),
                (6, &self.cov_b),
                (3, &self.coefficients),
            ],
        )?;
        for layer in 0..4 {
            push_box(
                ctx,
                steps,
                dims,
                radius,
                (&self.coefficients, layer),
                None,
                &self.scratch,
                (&self.coefficients, layer),
            )?;
        }
        step(
            ctx,
            steps,
            COMBINE,
            dims,
            Params {
                mode,
                ..Params::default()
            },
            &[
                (1, &self.guide),
                (2, &self.coefficients),
                (6, &self.pair),
                (3, &self.result),
            ],
        )
    }
}
