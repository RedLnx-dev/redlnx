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
// Local-mask dehaze dispatch: the positive branch keeps the all-device ambient
// statistics, the negative branch is the shared resident mist chain the global
// operator uses too, its glow sized on the canvas. No host frame mirror is
// constructed for either.

use crate::gpu::{context::GpuContext, spatial::GpuImage};
use crate::operators::{basic::dehaze::DehazeParams, detail::DetailScale};

pub(super) fn apply(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &DehazeParams,
    scale: DetailScale,
    place: super::weights::Place,
    source: super::tone::ToneSource<'_>,
) -> Result<(), String> {
    if params.amount >= 0.0 {
        super::haze::apply(ctx, frame, params, scale, place, source)?;
        return Ok(());
    }
    crate::gpu::spatial::ops::dehaze::apply_negative_resident_in(
        ctx,
        frame,
        params.amount,
        place.canvas,
    )
}
