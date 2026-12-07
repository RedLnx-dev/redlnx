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
// Resident GPU arm of halation. Existing luma, gradient, Gaussian, and
// smoothstep primitives build the reference edge mask; the shared glow gather
// applies live-highlight support before blur, then this module screens the
// glow back through the warm channel mix.

use redlnx_common::HalationSettings;

use crate::filters;
use crate::operators::detail::DetailScale;
use crate::operators::effect::halation::SIGMA_EDGE;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step};
use super::glow;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    size: f32,
    threshold: f32,
    gain: f32,
    green: f32,
    blue: f32,
    edge_sigma: f32,
    exposure_ev: f32,
    /// The canvas the feather and the glow are sized on.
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
pub(crate) fn resolve(
    settings: &HalationSettings,
    scale: DetailScale,
    exposure_ev: f32,
) -> Option<Payload> {
    if crate::operators::effect::halation::is_identity(settings) {
        return None;
    }
    let (green, blue) = crate::operators::effect::halation::tint_factors(settings.warmth);
    Some(Payload {
        size: settings.size,
        threshold: settings.threshold,
        gain: (settings.strength * 0.01).clamp(0.0, 1.0),
        green,
        blue,
        edge_sigma: scale.px_floored(SIGMA_EDGE),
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
    let planes = plumbing::planes::<5>(&ctx.device, n, "halation-plane")?;
    let shared = plumbing::pipelines(ctx);
    let mut steps = Vec::<PassStep>::new();
    glow::push_luma(&mut steps, ctx, frame, &planes[0])?;
    steps.push(make_step(
        &ctx.device,
        &shared.gradient,
        PassParams::plane(dims.0, dims.1),
        &[(2, &planes[0]), (4, &planes[1])],
        dims,
    )?);
    plumbing::push_gaussian_blur(
        &mut steps,
        &ctx.device,
        shared,
        &planes[1],
        &planes[2],
        &planes[3],
        dims,
        payload.edge_sigma.max(0.5),
    )?;
    let (lo, hi) = filters::edge_mask_knee();
    steps.push(make_step(
        &ctx.device,
        &shared.smoothstep_map,
        PassParams {
            f0: lo,
            f1: hi,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(2, &planes[3]), (4, &planes[1])],
        dims,
    )?);
    let (canvas, _) = plumbing::window_of(payload.window, frame);
    let feather_sigma =
        crate::operators::effect::halation::edge_feather_sigma(canvas.0, canvas.1, payload.size);
    let weight_plane = if feather_sigma > 0.0 {
        plumbing::push_gaussian_blur(
            &mut steps,
            &ctx.device,
            shared,
            &planes[1],
            &planes[2],
            &planes[3],
            dims,
            feather_sigma,
        )?;
        &planes[3]
    } else {
        &planes[1]
    };
    let source_plane = if feather_sigma > 0.0 {
        &planes[1]
    } else {
        &planes[2]
    };
    let blur_scratch = if feather_sigma > 0.0 {
        &planes[2]
    } else {
        &planes[3]
    };
    glow::push_gather(
        &mut steps,
        ctx,
        dims,
        &planes[0],
        Some(weight_plane),
        source_plane,
        payload.threshold,
        payload.exposure_ev,
    )?;
    plumbing::push_gaussian_blur(
        &mut steps,
        &ctx.device,
        shared,
        source_plane,
        blur_scratch,
        &planes[4],
        dims,
        glow::sigma(canvas, payload.size),
    )?;
    glow::push_screen_compose(
        &mut steps,
        ctx,
        frame,
        &planes[4],
        payload.gain,
        [1.0, payload.green, payload.blue],
        payload.exposure_ev,
    )?;
    plumbing::submit_steps(ctx, &steps)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &HalationSettings,
    scale: DetailScale,
) -> Result<(), String> {
    let Some(payload) = resolve(settings, scale, 0.0) else {
        return Ok(());
    };
    if image.pixels.is_empty() {
        return Ok(());
    }
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
