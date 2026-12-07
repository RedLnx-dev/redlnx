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
//
// GPU arm of the Colorist. CPU planning resolves the vertex moves into a
// compact uniform; the math runs as one stage of the fused colour stack, alone
// or with its neighbours.

use bytemuck::{Pod, Zeroable};
use redlnx_common::ColoristSettings;

use crate::operators::colour::colorist;

use super::super::super::context::GpuContext;
use super::super::plumbing::GpuImage;
use super::colour_stack;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct Uniform {
    moves: [[f32; 4]; 6],
    values: [f32; 4],
    /// xyz: the Rec.2020 luminance read on an AP1 pixel.
    luminance: [f32; 4],
    skin_hue: [f32; 4],
    skin_band: [f32; 4],
    levels: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    uniform: Uniform,
}

impl Payload {
    pub(super) fn uniform(self) -> Uniform {
        self.uniform
    }
}

/// `exposure_ev` is the Exposure slider, as `colorist::apply`.
pub(crate) fn resolve(settings: &ColoristSettings, exposure_ev: f32) -> Option<Payload> {
    let resolved = colorist::resolve(settings, exposure_ev)?;
    Some(Payload {
        uniform: Uniform {
            moves: std::array::from_fn(|k| {
                let [r, g, b] = resolved.displacement[k];
                [r, g, b, resolved.range[k]]
            }),
            values: [resolved.saturation, resolved.depth, resolved.skin, 0.0],
            luminance: {
                let [r, g, b] = colorist::ap1_luminance_weights();
                [r, g, b, 0.0]
            },
            skin_hue: {
                let [centre, full, zero] = colorist::SKIN_HUE;
                [centre, full, zero, 0.0]
            },
            skin_band: colorist::SKIN_SATURATION_BAND,
            levels: {
                let [start, end] = resolved.skin_ceiling;
                [start, end, colorist::DEPTH_FULL_SATURATION, 0.0]
            },
        },
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    let stack = colour_stack::Payload::new(None, None, None, Some(payload), None, None);
    colour_stack::apply_resident(ctx, frame, stack)
}
