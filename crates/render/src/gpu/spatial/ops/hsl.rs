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
// Resident darktable color equalizer, including both guided filters.

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};
use crate::operators::colour::{hsl, hsl_equalizer as equalizer, hsl_perceptual};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;
use bytemuck::{Pod, Zeroable};
use redlnx_common::{HSLAdjustments, HslPerceptual};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    control: [u32; 4],
    values: [f32; 4],
    input_matrix: [[f32; 4]; 3],
    output_matrix: [[f32; 4]; 3],
    gaussian: [[f32; 4]; 10],
    /// x: `Plan::exposure_gain`, y: `Plan::ucs_gain`, z: its inverse.
    exposure: [f32; 4],
}

/// One plan per set that moves a colour, Classic first, then Perceptual: each
/// runs on the output of the one before, in preview and export alike.
#[derive(Clone, Debug)]
pub(crate) struct Payload {
    plans: Vec<equalizer::Plan>,
}

impl Payload {
    pub(crate) fn peak_bytes(&self, width: u32, height: u32) -> u64 {
        u64::from(width) * u64::from(height) * 32 + scratch_bytes(width, height)
    }
}

pub(crate) fn scratch_bytes(width: u32, height: u32) -> u64 {
    // Full output, six strip planes and packed LUTs. Caller owns the input.
    u64::from(width) * u64::from(height) * 16
        + u64::from(width)
            * u64::from(height.min((equalizer::STRIP_ROWS + 2 * equalizer::HALO) as u32))
            * 96
        + 2561 * 16
}

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 2]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 2] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-color-equalizer",
            include_str!("../shaders/hsl_equalizer.wgsl"),
        );
        [
            plumbing::pipeline(&ctx.device, &module, "equalize"),
            plumbing::pipeline_written_workgroup(&ctx.device, &module, "gaussian"),
        ]
    })
}
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

/// The guided filters' sigmas `(hue, parameter, saturation)` at the plan's
/// scale, shared by the passes and by [`region_support`].
fn filter_sigmas(plan: &equalizer::Plan) -> (f32, f32, f32) {
    (
        (0.75 * plan.scale).max(0.2),
        (0.5 * plan.scale).max(0.2),
        plan.scale.max(0.5),
    )
}

/// The recursive filter's parallel-convolution reach at `sigma`: beyond
/// exp(-30) the omitted tails are far below f32 rounding.
fn filter_radius(sigma: f32) -> usize {
    (30.0_f32 * sigma / 1.695).ceil() as usize
}

/// The regional support of the equalizer, as `(halo, alignment)`. Across a
/// row every blur of the pass chain reaches its radius, and they add up.
/// Down the columns the equalizer runs in strips of `STRIP_ROWS` rows, each
/// reading `HALO` rows past its ends: a region's strips are the full frame's
/// when the developed rectangle starts on the same strip rows (alignment
/// `STRIP_ROWS`) one whole strip above the first strip it needs, so that
/// strip's rows above are real input and not a clamped edge.
pub(crate) fn region_support(payload: &Payload) -> (u32, u32) {
    // Plans run one after the other, so their reaches add up.
    let halo = payload
        .plans
        .iter()
        .map(|plan| {
            let (hue, parameter, saturation) = filter_sigmas(plan);
            let across = 4 * filter_radius(hue)
                + 2 * filter_radius(saturation)
                + 6 * filter_radius(parameter)
                + filter_radius(0.1 * parameter);
            let strips = 2 * equalizer::STRIP_ROWS - 1 + equalizer::HALO;
            across.max(strips)
        })
        .sum::<usize>();
    (halo as u32, equalizer::STRIP_ROWS as u32)
}

/// `exposure_ev` is the Exposure slider, as `hsl::apply_scaled`.
pub(crate) fn resolve(
    params: &HSLAdjustments,
    scale: DetailScale,
    exposure_ev: f32,
) -> Option<Box<Payload>> {
    resolve_modes(params, &HslPerceptual::default(), scale, exposure_ev)
}

/// The develop row: the Classic set, then the Perceptual one, each only when
/// it moves a colour.
pub(crate) fn resolve_modes(
    classic: &HSLAdjustments,
    perceptual: &HslPerceptual,
    scale: DetailScale,
    exposure_ev: f32,
) -> Option<Box<Payload>> {
    let plans: Vec<equalizer::Plan> = [
        (!hsl::is_identity(classic)).then(|| equalizer::Plan::new(classic, scale)),
        (!hsl_perceptual::is_identity(perceptual)).then(|| hsl_perceptual::plan(perceptual, scale)),
    ]
    .into_iter()
    .flatten()
    .map(|plan| plan.after_exposure(exposure_ev))
    .collect();
    (!plans.is_empty()).then(|| Box::new(Payload { plans }))
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let strip_height = frame
        .height
        .min((equalizer::STRIP_ROWS + 2 * equalizer::HALO) as u32);
    let n = frame.width as usize * strip_height as usize;
    let output = plumbing::plane(
        &ctx.device,
        frame.width as usize * frame.height as usize * 4,
        "redlnx-color-equalizer-output",
    )?;
    let planes = plumbing::planes::<6>(&ctx.device, n * 4, "redlnx-color-equalizer-scratch")?;
    for plan in &payload.plans {
        apply_plan(ctx, frame, plan, &output, &planes)?;
    }
    Ok(())
}

/// One plan over the frame, through the planes [`apply_resident`] holds.
fn apply_plan(
    ctx: &GpuContext,
    frame: &GpuImage,
    plan: &equalizer::Plan,
    output: &wgpu::Buffer,
    planes: &[plumbing::Plane; 6],
) -> Result<(), String> {
    let [uv, hsb, cov, a, corr, scratch] = planes.each_ref().map(|plane| &**plane);
    let mut tables = plan.lut.clone();
    for group in equalizer::weights().chunks(4) {
        let mut entry = [0.0; 4];
        entry[..group.len()].copy_from_slice(group);
        tables.push(entry);
    }
    let table = plumbing::kernel_buffer(&ctx.device, bytemuck::cast_slice(&tables))?;
    let pad = |row: [f32; 3]| [row[0], row[1], row[2], 0.0];
    let pipes = pipelines(ctx);
    let mut steps = Vec::new();
    for start in (0..frame.height).step_by(equalizer::STRIP_ROWS) {
        let end = (start + equalizer::STRIP_ROWS as u32).min(frame.height);
        let top = start.saturating_sub(equalizer::HALO as u32);
        let bottom = (end + equalizer::HALO as u32).min(frame.height);
        let height = bottom - top;
        let base = Params {
            dims: [frame.width, height, top, start],
            control: [0, 0, 0, end],
            values: [
                equalizer::lightness(2.0),
                4.0 * plan.max_brightness.sqrt() * plan.scale * plan.scale,
                0.06 + 0.01 * plan.max_brightness,
                f32::from(plan.desaturate_all),
            ],
            input_matrix: equalizer::rgb_to_xyz().map(pad),
            output_matrix: crate::color::XYZ_D65_TO_LIN_REC2020.map(pad),
            gaussian: [[0.0; 4]; 10],
            exposure: [
                plan.exposure_gain,
                plan.ucs_gain(),
                1.0 / plan.ucs_gain(),
                0.0,
            ],
        };
        let stage = |steps: &mut Vec<_>, index| -> Result<(), String> {
            let params = Params {
                control: [index, 0, u32::from(plan.perceptual), end],
                ..base
            };
            steps.push(make_step_params(
                &ctx.device,
                &pipes[0],
                &params,
                &[
                    (1, &frame.buf),
                    (2, uv),
                    (3, hsb),
                    (4, cov),
                    (5, a),
                    (6, corr),
                    (8, &table),
                    (9, output),
                ],
                (frame.width, height),
            )?);
            Ok(())
        };
        let blur = |steps: &mut Vec<_>, buffer: &wgpu::Buffer, mask, sigma| -> Result<(), String> {
            // The recursive filter's impulse response is k*(1+alpha*|x|)*exp(-alpha*|x|).
            // Stop beyond exp(-30): the omitted tails are far below f32 rounding.
            // This parallel convolution avoids serial full-line GPU recurrences.
            let g = equalizer::gaussian_coefficients(sigma);
            let radius = filter_radius(sigma);
            let mut kernel = [[0.0_f32; 4]; 10];
            let mut put = |i: usize, v: f32| {
                kernel[i / 4][i % 4] = v;
            };
            put(radius, g[0]);
            let mut positive = [g[0], g[1] - g[4] * g[0]];
            let mut negative = [0.0, g[2]];
            for distance in 1..=radius {
                put(radius + distance, positive[1]);
                put(radius - distance, negative[1]);
                let next_positive = -g[4] * positive[1] - g[5] * positive[0];
                let next_negative = if distance == 1 {
                    g[3] - g[4] * negative[1]
                } else {
                    -g[4] * negative[1] - g[5] * negative[0]
                };
                positive = [positive[1], next_positive];
                negative = [negative[1], next_negative];
            }
            for axis in 0..2 {
                let params = Params {
                    control: [0, mask, axis, radius as u32],
                    gaussian: kernel,
                    ..base
                };
                let (source, dest) = if axis == 0 {
                    (buffer, scratch)
                } else {
                    (scratch, buffer)
                };
                steps.push(make_step_params(
                    &ctx.device,
                    &pipes[1],
                    &params,
                    &[(2, source), (7, dest)],
                    (frame.width, height),
                )?);
            }
            Ok(())
        };
        let (hue_sigma, par_sigma, sat_sigma) = filter_sigmas(plan);

        stage(&mut steps, 0)?;
        blur(&mut steps, uv, 8, sat_sigma)?;
        stage(&mut steps, 1)?;
        blur(&mut steps, uv, 3, hue_sigma)?;
        blur(&mut steps, cov, 15, hue_sigma)?;
        stage(&mut steps, 2)?;
        blur(&mut steps, a, 15, hue_sigma)?;
        blur(&mut steps, hsb, 3, hue_sigma)?;
        stage(&mut steps, 3)?;
        stage(&mut steps, 4)?;
        blur(&mut steps, hsb, 8, sat_sigma)?;
        blur(&mut steps, uv, 3, par_sigma)?;
        blur(&mut steps, cov, 15, par_sigma)?;
        blur(&mut steps, corr, 3, par_sigma)?;
        blur(&mut steps, corr, 4, 0.1 * par_sigma)?;
        blur(&mut steps, a, 15, par_sigma)?;
        stage(&mut steps, 5)?;
        blur(&mut steps, a, 15, par_sigma)?;
        blur(&mut steps, cov, 3, par_sigma)?;
        stage(&mut steps, 6)?;
        // Each strip is submitted as soon as it is recorded, so the device
        // runs it while the next one is built.
        plumbing::submit_steps(ctx, &steps)?;
        steps.clear();
    }
    plumbing::copy_buffer(
        ctx,
        output,
        &frame.buf,
        u64::from(frame.width) * u64::from(frame.height) * 16,
    );
    Ok(())
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &HSLAdjustments,
) -> Result<(), String> {
    let Some(payload) = resolve(params, DetailScale::NATIVE, 0.0) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, &payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
