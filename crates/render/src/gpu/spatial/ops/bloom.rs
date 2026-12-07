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
// Resident GPU arm of bloom. The shared glow module owns highlight gathering;
// this module resolves bloom's controls and screens the blurred plane back.

use redlnx_common::BloomSettings;

use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassStep};
use super::glow;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    size: f32,
    threshold: f32,
    gain: f32,
    exposure_ev: f32,
    /// The canvas the glow is sized on (see `plumbing::CanvasWindow`).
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
pub(crate) fn resolve(settings: &BloomSettings, exposure_ev: f32) -> Option<Payload> {
    if crate::operators::effect::bloom::is_identity(settings) {
        return None;
    }
    Some(Payload {
        size: settings.size,
        threshold: settings.threshold,
        gain: (settings.strength * 0.01).clamp(0.0, 1.0),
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
    let batch_len = n
        .checked_mul(3)
        .ok_or_else(|| format!("bloom RGB batch length overflow for {n} pixels"))?;
    let planes = plumbing::planes::<2>(&ctx.device, batch_len, "bloom-rgb-batch")?;
    let mut steps = Vec::<PassStep>::new();
    glow::push_gather_rgb(
        &mut steps,
        ctx,
        frame,
        &planes[0],
        payload.threshold,
        crate::operators::effect::bloom::BLOOM_CHROMA_KEEP,
        payload.exposure_ev,
    )?;
    plumbing::push_gaussian_blur_layers(
        &mut steps,
        &ctx.device,
        plumbing::pipelines(ctx),
        &planes[0],
        &planes[1],
        dims,
        3,
        glow::sigma(plumbing::window_of(payload.window, frame).0, payload.size),
    )?;
    glow::push_screen_rgb_compose(
        &mut steps,
        ctx,
        frame,
        &planes[0],
        payload.gain,
        payload.exposure_ev,
    )?;
    plumbing::submit_steps(ctx, &steps)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &BloomSettings,
) -> Result<(), String> {
    let Some(payload) = resolve(settings, 0.0) else {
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
