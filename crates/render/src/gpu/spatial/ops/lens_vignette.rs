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
// GPU arm of the flat manual lens vignette. CPU plan-time resolves the slider
// and frame geometry; the resident shader evaluates the reference smoothstep
// radial gain without owning distortion, profile correction, or resampling.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use redlnx_common::ManualLensCorrections;

use crate::operators::lens;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    strength: f32,
    midpoint: f32,
    center_x: f32,
    center_y: f32,
    inv_half_diag: f32,
    /// The canvas window of a regional run: the centre above is the canvas's,
    /// and each pixel sits at its canvas coordinate.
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
struct LensVignetteParams {
    dims: [u32; 4],
    radial: [f32; 4],
    scale: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LensVignetteTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-lens-vignette",
            include_str!("../shaders/lens_vignette.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "lens_vignette")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(manual: &ManualLensCorrections, width: u32, height: u32) -> Option<Payload> {
    if lens::is_identity(manual) {
        return None;
    }
    let center_x = width as f32 * 0.5;
    let center_y = height as f32 * 0.5;
    let half_diag = (center_x * center_x + center_y * center_y).sqrt().max(1.0);
    Some(Payload {
        strength: manual.vignette_amount / 100.0,
        midpoint: (manual.vignette_midpoint.clamp(0.0, 100.0) / 100.0).clamp(0.05, 1.0),
        center_x,
        center_y,
        inv_half_diag: half_diag.recip(),
        window: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let (_, origin) = plumbing::window_of(payload.window, frame);
    let params = LensVignetteParams {
        dims: [frame.width, frame.height, origin.0, origin.1],
        radial: [
            payload.center_x,
            payload.center_y,
            payload.inv_half_diag,
            payload.midpoint,
        ],
        scale: [payload.strength, 0.0, 0.0, 0.0],
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    manual: &ManualLensCorrections,
) -> Result<LensVignetteTimings, String> {
    let mut timings = LensVignetteTimings::default();
    let Some(payload) = resolve(manual, image.width, image.height) else {
        return Ok(timings);
    };
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    apply_resident(ctx, &frame, payload)?;
    timings.submit = started.elapsed();
    let started = Instant::now();
    frame.download_into(ctx, image)?;
    timings.readback = started.elapsed();
    Ok(timings)
}
