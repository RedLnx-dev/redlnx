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
// Resident GPU arm of the Orton soften effect. The CPU operator remains the
// reference: one preparation pass builds its desaturated, EV-lifted RGB copy,
// one Z-batched call to the shared Gaussian primitive blurs all three planes,
// and one thin pass performs the unclamped linear blend.

use bytemuck::{Pod, Zeroable};
use redlnx_common::SoftenSettings;

use crate::color::{LUMA_B, LUMA_G, LUMA_R};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassStep, make_step_params};
use super::glow;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    size: f32,
    saturation: f32,
    brightness: f32,
    mix: f32,
    exposure_ev: f32,
    /// The canvas the blur is sized on (see `plumbing::CanvasWindow`).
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
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SoftenParams {
    dims: [u32; 4],
    source: [f32; 4],
    luma: [f32; 4],
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let source = [
            include_str!("../shaders/effect_recipe.wgsl"),
            "\n",
            include_str!("../shaders/soften.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "redlnx-gpu-soften", &source);
        plumbing::pipeline(&ctx.device, &module, "soften_prepare")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(settings: &SoftenSettings, exposure_ev: f32) -> Option<Payload> {
    if crate::operators::effect::soften::is_identity(settings) {
        return None;
    }
    Some(Payload {
        size: settings.size,
        saturation: (settings.saturation * 0.01).clamp(0.0, 1.0),
        brightness: crate::operators::effect::recipe::ev_gain(settings.brightness),
        mix: (settings.mix * 0.01).clamp(0.0, 1.0),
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
        .ok_or_else(|| format!("soften RGB batch length overflow for {n} pixels"))?;
    let planes = plumbing::planes::<2>(&ctx.device, batch_len, "soften-rgb-batch")?;
    let ev_gain = crate::operators::effect::recipe::ev_gain(payload.exposure_ev);
    let params = SoftenParams {
        dims: [dims.0, dims.1, 0, 0],
        source: [payload.saturation, payload.brightness, ev_gain, 0.0],
        luma: [LUMA_R, LUMA_G, LUMA_B, 0.0],
    };
    let mut steps = Vec::<PassStep>::new();
    steps.push(make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf), (2, &planes[0])],
        dims,
    )?);
    let (canvas, _) = plumbing::window_of(payload.window, frame);
    let sigma = crate::operators::effect::soften::blur_sigma(canvas.0, canvas.1, payload.size);
    let shared = plumbing::pipelines(ctx);
    plumbing::push_gaussian_blur_layers(
        &mut steps,
        &ctx.device,
        shared,
        &planes[0],
        &planes[1],
        dims,
        3,
        sigma,
    )?;
    glow::push_soften_compose(
        &mut steps,
        ctx,
        frame,
        &planes[0],
        payload.mix,
        payload.exposure_ev,
    )?;
    plumbing::submit_steps(ctx, &steps)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &SoftenSettings,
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
