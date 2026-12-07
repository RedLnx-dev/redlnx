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
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Params {
    pub(super) fw: u32,
    pub(super) fh: u32,
    pub(super) pw: u32,
    pub(super) gw: u32,
    pub(super) gh: u32,
    pub(super) ox: u32,
    pub(super) oy: u32,
    pub(super) radius: u32,
    pub(super) cell: f32,
    pub(super) sure: f32,
    pub(super) leaf_sky: f32,
    pub(super) support: f32,
    pub(super) contrast: f32,
    pub(super) lo: f32,
    pub(super) hi: f32,
    pub(super) beside: f32,
    pub(super) line_far: f32,
    pub(super) line_near: f32,
    pub(super) layer: u32,
    pub(super) offset: u32,
    pub(super) eps: f32,
    pub(super) floor: f32,
    pub(super) gf_radius: u32,
    pub(super) hold_radius: u32,
    pub(super) hold_dark: f32,
    pub(super) mountains: u32,
    pub(super) density: f32,
    pub(super) invert: u32,
}

pub(super) const ENTRIES: [&str; 13] = [
    "cell_sums",
    "near_h",
    "near_v",
    "lowest_sky",
    "horizon",
    "cell_stats",
    "apply",
    "spread",
    "gf_coefficients",
    "gf_apply",
    "hold_refs",
    "hold",
    "vegetation",
];
pub(super) const CELL_SUMS: usize = 0;
pub(super) const NEAR_H: usize = 1;
pub(super) const NEAR_V: usize = 2;
pub(super) const LOWEST_SKY: usize = 3;
pub(super) const HORIZON: usize = 4;
pub(super) const CELL_STATS: usize = 5;
pub(super) const APPLY: usize = 6;
pub(super) const SPREAD: usize = 7;
pub(super) const GF_COEFFICIENTS: usize = 8;
pub(super) const GF_APPLY: usize = 9;
pub(super) const HOLD_REFS: usize = 10;
pub(super) const HOLD: usize = 11;
pub(super) const VEGETATION: usize = 12;

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 13]> =
    crate::gpu::context::DeviceCell::new();

pub(super) fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 13] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-sky-colour",
            include_str!("../../../shaders/mask_sky_colour.wgsl"),
        );
        ENTRIES.map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

pub(super) use super::super::edge_refine::words;
