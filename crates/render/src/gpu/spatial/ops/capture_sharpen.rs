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
// Resident wgpu port of the CPU Richardson-Lucy capture deconvolution.
// Richardson 1972 and Lucy 1974 define the iteration; RawTherapee's GPL-3.0+
// CaptureDeconvSharpening established the capture-sharpen application.
// The CPU operator remains the reference; no intermediate plane leaves device.

use std::time::{Duration, Instant};

use crate::color;
use crate::filters;
use crate::operators::detail::DetailScale;
use crate::operators::detail::capture_sharpen::{
    self, CaptureSharpenParams, EPS, MASK_SIGMA, MAX_ITER, RATIO_CAP, RING_K, SIGMA_MAX, SIGMA_MIN,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, planes};

#[derive(Clone, Copy, Debug, Default)]
pub struct CaptureSharpenTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &CaptureSharpenParams,
    scale: DetailScale,
) -> Result<CaptureSharpenTimings, String> {
    let mut timings = CaptureSharpenTimings::default();
    if capture_sharpen::is_identity(params) || image.pixels.is_empty() {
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

/// The canvas pixels a region of this row reads around each output pixel: each
/// Richardson-Lucy iteration blurs the estimate and then the ratio with the
/// PSF (two radii), and the kick combines that estimate with the luma's own
/// PSF blur and the edge mask (one gradient pixel and its blur). All exact
/// taps, so no row alignment. 0 = the row is the identity.
pub(crate) fn region_halo(params: &CaptureSharpenParams, scale: DetailScale) -> u32 {
    let iterations = params.iterations.min(MAX_ITER);
    if params.amount <= 0.0 || iterations == 0 {
        return 0;
    }
    let sigma = scale.px(params.sigma.clamp(SIGMA_MIN, SIGMA_MAX));
    let psf = filters::gaussian_kernel_for_sigma(sigma).1 as u32;
    let mask = filters::gaussian_kernel_for_sigma(scale.px(MASK_SIGMA)).1 as u32;
    (2 * psf * iterations).max(psf).max(1 + mask)
}

pub fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &CaptureSharpenParams,
    scale: DetailScale,
) -> Result<(), String> {
    let iterations = params.iterations.min(MAX_ITER);
    if params.amount <= 0.0 || iterations == 0 {
        return Ok(());
    }
    let n = (frame.width as usize) * (frame.height as usize);
    if n == 0 {
        return Ok(());
    }
    let dims = (frame.width, frame.height);
    let sigma = scale.px(params.sigma.clamp(SIGMA_MIN, SIGMA_MAX));
    let mask_sigma = scale.px(MASK_SIGMA);
    let amount = params.amount.clamp(0.0, 1.0);
    let device = &ctx.device;
    let pipelines = plumbing::pipelines(ctx);
    let [
        luma,
        estimate_a,
        estimate_b,
        blur_tmp,
        blur_out,
        ratio,
        mask,
    ] = planes::<7>(device, n, "capture-sharpen-work")?;
    let (psf_taps, psf_radius) = filters::gaussian_kernel_for_sigma(sigma);
    let psf_kernel = plumbing::kernel_buffer(device, &psf_taps)?;
    let (mask_taps, mask_radius) = filters::gaussian_kernel_for_sigma(mask_sigma);
    let mask_kernel = plumbing::kernel_buffer(device, &mask_taps)?;
    let prefix = [make_step(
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
    )?];

    // Bind groups and uniforms are device resources too: build the three
    // possible ping-pong transitions once, then repeat references to them in a
    // pre-sized command schedule. The product iteration loop allocates neither
    // work planes nor pass resources.
    let first_iteration = make_rl_iteration(
        device,
        pipelines,
        &luma,
        &luma,
        &estimate_a,
        &blur_tmp,
        &blur_out,
        &ratio,
        &psf_kernel,
        psf_radius,
        dims,
    )?;
    let a_to_b = make_rl_iteration(
        device,
        pipelines,
        &luma,
        &estimate_a,
        &estimate_b,
        &blur_tmp,
        &blur_out,
        &ratio,
        &psf_kernel,
        psf_radius,
        dims,
    )?;
    let b_to_a = make_rl_iteration(
        device,
        pipelines,
        &luma,
        &estimate_b,
        &estimate_a,
        &blur_tmp,
        &blur_out,
        &ratio,
        &psf_kernel,
        psf_radius,
        dims,
    )?;
    let mut schedule = Vec::<&PassStep>::with_capacity(8 + iterations as usize * 6);
    schedule.extend(prefix.iter());
    for iteration in 0..iterations {
        let template = if iteration == 0 {
            &first_iteration
        } else if iteration % 2 == 1 {
            &a_to_b
        } else {
            &b_to_a
        };
        schedule.extend(template.iter());
    }
    let estimate = if iterations % 2 == 1 {
        &estimate_a
    } else {
        &estimate_b
    };

    let mut tail = Vec::<PassStep>::with_capacity(7);
    push_exact_gaussian(
        &mut tail,
        device,
        pipelines,
        &luma,
        &blur_tmp,
        &blur_out,
        &psf_kernel,
        psf_radius,
        dims,
    )?;
    tail.push(make_step(
        device,
        &pipelines.gradient,
        PassParams::plane(dims.0, dims.1),
        &[(2, &luma), (4, &ratio)],
        dims,
    )?);
    push_exact_gaussian(
        &mut tail,
        device,
        pipelines,
        &ratio,
        &blur_tmp,
        &ratio,
        &mask_kernel,
        mask_radius,
        dims,
    )?;
    let (lo, hi) = filters::edge_mask_knee();
    tail.push(make_step(
        device,
        &pipelines.smoothstep_map,
        PassParams {
            f0: lo,
            f1: hi,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(2, &ratio), (4, &mask)],
        dims,
    )?);
    tail.push(make_step(
        device,
        &pipelines.capture_kick,
        PassParams {
            f0: amount,
            f1: RING_K,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[
            (1, &luma),
            (2, estimate),
            (3, &blur_out),
            (5, &mask),
            (6, &frame.buf),
        ],
        dims,
    )?);
    schedule.extend(tail.iter());
    plumbing::submit_step_refs(ctx, &schedule)
}

#[allow(clippy::too_many_arguments)]
fn make_rl_iteration(
    device: &wgpu::Device,
    pipelines: &'static plumbing::Pipelines,
    observed: &wgpu::Buffer,
    estimate: &wgpu::Buffer,
    next: &wgpu::Buffer,
    blur_tmp: &wgpu::Buffer,
    blur_out: &wgpu::Buffer,
    ratio: &wgpu::Buffer,
    kernel: &wgpu::Buffer,
    radius: usize,
    dims: (u32, u32),
) -> Result<Vec<PassStep>, String> {
    let mut steps = Vec::with_capacity(6);
    push_exact_gaussian(
        &mut steps, device, pipelines, estimate, blur_tmp, blur_out, kernel, radius, dims,
    )?;
    steps.push(make_step(
        device,
        &pipelines.capture_ratio,
        PassParams {
            f0: EPS,
            f1: RATIO_CAP,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, observed), (2, blur_out), (4, ratio)],
        dims,
    )?);
    push_exact_gaussian(
        &mut steps, device, pipelines, ratio, blur_tmp, blur_out, kernel, radius, dims,
    )?;
    steps.push(make_step(
        device,
        &pipelines.capture_update,
        PassParams::plane(dims.0, dims.1),
        &[(1, estimate), (2, blur_out), (4, next)],
        dims,
    )?);
    Ok(steps)
}

#[allow(clippy::too_many_arguments)]
fn push_exact_gaussian(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pipelines: &'static plumbing::Pipelines,
    source: &wgpu::Buffer,
    temporary: &wgpu::Buffer,
    output: &wgpu::Buffer,
    kernel: &wgpu::Buffer,
    radius: usize,
    dims: (u32, u32),
) -> Result<(), String> {
    let params = PassParams {
        radius: radius as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    steps.push(make_step(
        device,
        &pipelines.conv_h,
        params,
        &[(1, source), (2, temporary), (3, kernel)],
        dims,
    )?);
    steps.push(make_step(
        device,
        &pipelines.conv_v,
        params,
        &[(1, temporary), (2, output), (3, kernel)],
        dims,
    )?);
    Ok(())
}
