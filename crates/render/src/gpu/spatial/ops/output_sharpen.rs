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
// Resident wgpu port of destination-tuned output sharpening.
// The CPU operator remains the reference for preset/radius/masking semantics.
// Existing luma and exact-gaussian primitives own the USM band; this module
// supplies only the output operator's threshold-ramp kick.

use std::time::{Duration, Instant};

use redlnx_common::{OutputSharpening, SharpeningAmount, SharpeningTarget};

use crate::color;
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, plane};

#[derive(Clone, Copy, Debug, Default)]
pub struct OutputSharpenTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &OutputSharpening,
    scale: DetailScale,
) -> Result<OutputSharpenTimings, String> {
    let mut timings = OutputSharpenTimings::default();
    if resolve(params, scale).is_none() || image.pixels.is_empty() {
        return Ok(timings);
    }
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    apply_resident(ctx, &frame, params, scale)?;
    timings.submit = started.elapsed();
    let started = Instant::now();
    frame.download_into(ctx, image)?;
    timings.readback = started.elapsed();
    Ok(timings)
}

pub fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &OutputSharpening,
    scale: DetailScale,
) -> Result<(), String> {
    let Some((sigma, strength, mask_threshold)) = resolve(params, scale) else {
        return Ok(());
    };
    let n = (frame.width as usize) * (frame.height as usize);
    if n == 0 {
        return Ok(());
    }
    let device = &ctx.device;
    let pipelines = plumbing::pipelines(ctx);
    let dims = (frame.width, frame.height);
    let luma = plane(device, n, "output-sharpen-luma")?;
    let temporary = plane(device, n, "output-sharpen-temporary")?;
    let blurred = plane(device, n, "output-sharpen-blurred")?;
    let mut steps = Vec::<PassStep>::new();
    steps.push(make_step(
        device,
        &pipelines.luma_from_rgba,
        PassParams {
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &frame.buf), (4, &luma)],
        dims,
    )?);
    plumbing::push_gaussian_blur(
        &mut steps, device, pipelines, &luma, &temporary, &blurred, dims, sigma,
    )?;
    steps.push(make_step(
        device,
        &pipelines.output_sharpen_kick,
        PassParams {
            f0: strength,
            f1: mask_threshold,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &frame.buf), (2, &luma), (3, &blurred)],
        dims,
    )?);
    plumbing::submit_steps(ctx, &steps)
}

/// The regional support of this row: the luma's USM blur (the kick is
/// pointwise on the luma and its blur). `(0, 1)` = the row is the identity.
pub(crate) fn region_support(params: &OutputSharpening, scale: DetailScale) -> (u32, u32) {
    resolve(params, scale).map_or((0, 1), |(sigma, _, _)| plumbing::gaussian_support(sigma))
}

fn resolve(params: &OutputSharpening, scale: DetailScale) -> Option<(f32, f32, f32)> {
    if !params.enabled {
        return None;
    }
    let amount = match params.amount {
        SharpeningAmount::Off => 0.0,
        SharpeningAmount::Low => 0.15,
        SharpeningAmount::Standard => 0.30,
        SharpeningAmount::Medium => 0.45,
        SharpeningAmount::High => 0.65,
        SharpeningAmount::Maximum => 0.90,
        SharpeningAmount::Custom(value) => (value as f32 / 100.0).clamp(0.0, 1.5),
    };
    if amount <= 0.0 {
        return None;
    }
    let radius = match params.target {
        SharpeningTarget::Screen => 1.0,
        SharpeningTarget::Matte => 1.6,
        SharpeningTarget::Glossy => 1.4,
        SharpeningTarget::HighGloss => 1.3,
        SharpeningTarget::Canvas => 2.0,
        SharpeningTarget::Newsprint => 1.8,
    };
    let detail = (params.detail_boost.clamp(0.0, 100.0) / 100.0) * 0.5;
    let mask = (params.edge_masking.clamp(0.0, 100.0) / 100.0) * 0.05;
    Some((scale.px(radius), amount + detail, mask))
}
