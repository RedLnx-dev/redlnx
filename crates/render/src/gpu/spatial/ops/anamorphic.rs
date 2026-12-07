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
// Resident GPU arm of the anamorphic glow (`operators::effect::anamorphic`,
// the reference). The shared glow module gathers the highlights; this module
// screens their round blur back, then the light less that glow, blurred along
// the rows, as the streak.
//
// A regional run binds the canvas window the blurs are sized on; the streak
// reads along its row only, so the region is widened across, not down.

use redlnx_common::AnamorphicSettings;

use crate::operators::effect::anamorphic::{self, Terms};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassStep};
use super::glow;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    terms: Terms,
    exposure_ev: f32,
    /// The canvas the glow and the streak are sized on.
    window: plumbing::CanvasWindow,
}

impl Payload {
    pub(crate) fn in_window(
        self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self
        }
    }
}

pub(crate) fn resolve(settings: &AnamorphicSettings, exposure_ev: f32) -> Option<Payload> {
    anamorphic::resolve(settings).map(|terms| Payload {
        terms,
        exposure_ev,
        window: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    let n = (frame.width as usize) * (frame.height as usize);
    if n == 0 {
        return Ok(());
    }
    let dims = (frame.width, frame.height);
    let (canvas, _) = plumbing::window_of(payload.window, frame);
    let terms = payload.terms;
    // luma (then the streak source), light, blur scratch, glow, streak scratch.
    let planes = plumbing::planes::<5>(&ctx.device, n, "anamorphic-plane")?;
    let shared = plumbing::pipelines(ctx);
    let mut steps = Vec::<PassStep>::new();
    glow::push_luma(&mut steps, ctx, frame, &planes[0])?;
    glow::push_gather(
        &mut steps,
        ctx,
        dims,
        &planes[0],
        None,
        &planes[1],
        terms.threshold,
        payload.exposure_ev,
    )?;
    plumbing::push_gaussian_blur(
        &mut steps,
        &ctx.device,
        shared,
        &planes[1],
        &planes[2],
        &planes[3],
        dims,
        glow::sigma(canvas, terms.size),
    )?;
    glow::push_screen_compose(
        &mut steps,
        ctx,
        frame,
        &planes[3],
        terms.strength,
        terms.tint,
        payload.exposure_ev,
    )?;
    if terms.streak > 0.0 {
        glow::push_spill(
            &mut steps,
            ctx,
            dims,
            &planes[1],
            &planes[3],
            &planes[0],
            anamorphic::streak_gain(terms.streak),
        )?;
        let streak = plumbing::push_gaussian_blur_rows(
            &mut steps,
            &ctx.device,
            shared,
            &planes[0],
            &planes[2],
            &planes[4],
            dims,
            anamorphic::streak_sigma(canvas, terms.streak),
        )?;
        glow::push_screen_compose(
            &mut steps,
            ctx,
            frame,
            streak,
            terms.strength * terms.streak,
            terms.tint,
            payload.exposure_ev,
        )?;
    }
    plumbing::submit_steps(ctx, &steps)
}
