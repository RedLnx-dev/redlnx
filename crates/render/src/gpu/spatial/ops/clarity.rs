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
// GPU implementation of the coupled Texture + Clarity table row.
// UnsharpBands mirrors the guided two-band CPU reference; LocalLaplacian
// mirrors its padded reduce/remap/collapse pyramid using the shared CPU plan.
// Batch execution submits once; cancellable execution polls bounded bands.
// The resident image changes only in each mode's final RGB pass.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use redlnx_common::ClarityMode;

use crate::color;
use crate::filters;
use crate::operators::basic::contrast_texture::Variant;
use crate::operators::basic::local_contrast_bands::{
    self, CLARITY_SIGMA, EDGE_MASK_SIGMA, LocalContrastBandsParams, TEXTURE_SIGMA,
};
use crate::operators::basic::{clarity as clarity_cpu, clarity_hybrid, local_laplacian};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

use super::super::super::context::{self, GpuContext};
use super::super::plumbing::{
    self, GpuImage, PassParams, PassStep, kernel_buffer, make_step, plane,
};

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static CPU_FALLBACK_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClarityCancellableStats {
    pub completed: bool,
    pub passes: usize,
    pub passes_completed: usize,
    pub bands_max: usize,
    pub submits: usize,
    pub polls: usize,
    pub queue_wait: Duration,
    pub cancel_observed: bool,
}

pub fn try_apply_preview_stage2(
    image: &mut LinearImage,
    params: &LocalContrastBandsParams,
    mode: ClarityMode,
    scale: DetailScale,
) -> bool {
    // The product normalization (clamp, solo-positive clarity, activity floor)
    // already happened in `op_table::clarity_params`; this wrapper owns only the
    // scale-dependent band identity and the device admission.
    let (tex, clar) = (params.texture, params.clarity);
    let identity = match mode {
        ClarityMode::UnsharpBands => bands(tex, clar, scale) == (None, None),
        ClarityMode::LocalLaplacian => bands(tex, 0.0, scale).0.is_none() && clar.abs() <= 1.0e-4,
        ClarityMode::ContrastTexture => {
            clarity_cpu::contrast_texture_params(tex, clar).is_identity()
        }
        ClarityMode::HybridGate => clarity_hybrid::params(tex, clar).is_identity(),
    };
    if identity {
        return false; // identity — the CPU operator no-ops just as fast
    }
    if image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return false;
    }
    let Some(ctx) = context::current() else {
        CPU_FALLBACK_LOGGED.get_or_init(|| {
            redlnx_common::trace_event!("clarity_path", "msg=\"preview stage-2 clarity+texture: CPU path (GPU context not initialized — no app opt-in, or no DX12/Vulkan/Metal adapter)\"");
        });
        return false;
    };
    match apply_linear_mode(&ctx, image, tex, clar, mode, scale) {
        Ok(()) => {
            GPU_PATH_LOGGED.get_or_init(|| {
                redlnx_common::trace_event!(
                    "clarity_path",
                    "backend={} adapter={}",
                    redlnx_common::trace::quoted(&ctx.backend.to_string()),
                    redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                );
            });
            true
        }
        Err(err) => {
            if GPU_ERROR_LOGGED.set(()).is_ok() {
                tracing::warn!(
                    "preview stage-2 clarity+texture: GPU dispatch failed ({err}) — \
                     falling back to the CPU operator"
                );
            } else {
                redlnx_common::trace_event!(
                    "gpu_clarity_dispatch_failed",
                    "msg=\"gpu clarity dispatch failed again ({err}), CPU fallback\""
                );
            }
            false
        }
    }
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &LocalContrastBandsParams,
    scale: DetailScale,
) -> Result<(), String> {
    apply_linear_mode(
        ctx,
        image,
        params.texture,
        params.clarity,
        ClarityMode::UnsharpBands,
        scale,
    )
}

pub fn apply_linear_mode(
    ctx: &GpuContext,
    image: &mut LinearImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
) -> Result<(), String> {
    let gpu_img = GpuImage::upload(ctx, image)?;
    let canvas = (gpu_img.width, gpu_img.height);
    apply_resident(ctx, &gpu_img, texture, clarity, mode, scale, canvas, (0, 0))?;
    gpu_img.download_into(ctx, image)?;
    Ok(())
}

fn bands(tex: f32, clar: f32, scale: DetailScale) -> (Option<f32>, Option<f32>) {
    (
        scale.px_or_skip(TEXTURE_SIGMA).filter(|_| tex.abs() > 1e-4),
        scale
            .px_or_skip(CLARITY_SIGMA)
            .filter(|_| clar.abs() > 1e-4),
    )
}

/// `origin` is the canvas coordinate of the buffer's first pixel: (0, 0) for a
/// full frame, the region's developed corner for a regional run (see
/// `upsample_combine`).
#[allow(clippy::too_many_arguments)]
pub fn apply_resident(
    ctx: &GpuContext,
    img: &GpuImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    canvas: (u32, u32),
    origin: (u32, u32),
) -> Result<(), String> {
    let mut steps = Vec::new();
    push_mode_steps(
        ctx, img, texture, clarity, mode, scale, canvas, origin, &mut steps,
    )?;
    plumbing::submit_steps(ctx, &steps)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_resident_cancellable(
    ctx: &GpuContext,
    img: &GpuImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    canvas: (u32, u32),
    origin: (u32, u32),
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<bool, String> {
    apply_resident_cancellable_with_stats(
        ctx,
        img,
        texture,
        clarity,
        mode,
        scale,
        canvas,
        origin,
        should_abort,
    )
    .map(|stats| stats.completed)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_resident_cancellable_with_stats(
    ctx: &GpuContext,
    img: &GpuImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    canvas: (u32, u32),
    origin: (u32, u32),
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<ClarityCancellableStats, String> {
    if should_abort() {
        return Ok(ClarityCancellableStats {
            cancel_observed: true,
            ..ClarityCancellableStats::default()
        });
    }
    let mut steps = Vec::new();
    push_mode_steps(
        ctx, img, texture, clarity, mode, scale, canvas, origin, &mut steps,
    )?;
    let mut stats = ClarityCancellableStats {
        passes: steps.len(),
        ..ClarityCancellableStats::default()
    };
    if steps.is_empty() {
        stats.completed = !should_abort();
        stats.cancel_observed = !stats.completed;
        stats.passes_completed = usize::from(stats.completed) * stats.passes;
        return Ok(stats);
    }
    if img.width.max(img.height) <= 2048 {
        if should_abort() {
            stats.cancel_observed = true;
            return Ok(stats);
        }
        let submission = plumbing::submit_steps_tracked(ctx, &steps)?;
        stats.submits = 1;
        stats.polls = 1;
        stats.bands_max = 1;
        let wait = Instant::now();
        crate::gpu::context::wait_for_submission(&ctx.device, submission)?;
        stats.queue_wait = wait.elapsed();
        stats.completed = !should_abort();
        stats.cancel_observed = !stats.completed;
        stats.passes_completed = usize::from(stats.completed) * stats.passes;
        return Ok(stats);
    }

    // The NR seam's four-megapixel cap expressed as rows keeps mixed-resolution
    // clarity passes on one shared schedule without a second chunking policy.
    let max_pixels = u64::from(img.width) * 512;
    for step in &steps {
        if should_abort() {
            stats.cancel_observed = true;
            break;
        }
        let schedule = plumbing::PassChunkSchedule::banded(std::slice::from_ref(step), max_pixels)?;
        stats.bands_max = stats.bands_max.max(schedule.bands_per_pass());
        let wait = Instant::now();
        let submitted = plumbing::submit_chunks_cancellable(ctx, &schedule, should_abort)?;
        stats.queue_wait += wait.elapsed();
        stats.submits += submitted.submitted;
        stats.polls += submitted.submitted;
        if !submitted.completed {
            stats.cancel_observed = true;
            break;
        }
        stats.passes_completed += 1;
    }
    stats.completed = !stats.cancel_observed && !should_abort();
    stats.cancel_observed |= !stats.completed;
    if stats.cancel_observed {
        redlnx_common::trace_event!(
            "gpu_clarity_cancelled",
            "mode={:?} passes={} residue={} submits={} queue_wait_ms={}",
            mode,
            stats.passes,
            stats.passes - stats.passes_completed,
            stats.submits,
            stats.queue_wait.as_secs_f64() * 1000.0
        );
    }
    Ok(stats)
}

#[allow(clippy::too_many_arguments)]
fn push_mode_steps(
    ctx: &GpuContext,
    img: &GpuImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    canvas: (u32, u32),
    origin: (u32, u32),
    steps: &mut Vec<PassStep>,
) -> Result<(), String> {
    let texture = texture.clamp(-1.0, 1.0);
    let clarity = clarity.max(0.0).clamp(-1.0, 1.0);
    match mode {
        ClarityMode::UnsharpBands => push_bands_steps(
            ctx,
            img,
            &LocalContrastBandsParams { texture, clarity },
            scale,
            origin,
            steps,
        ),
        ClarityMode::LocalLaplacian => {
            push_bands_steps(
                ctx,
                img,
                &LocalContrastBandsParams {
                    texture,
                    clarity: 0.0,
                },
                scale,
                origin,
                steps,
            )?;
            if clarity.abs() > 1.0e-4 {
                push_local_laplacian_steps(ctx, img, clarity, steps)?;
            }
            Ok(())
        }
        ClarityMode::ContrastTexture => super::contrast_texture::push_steps(
            ctx,
            img,
            &clarity_cpu::contrast_texture_params(texture, clarity),
            Variant::DARKTABLE,
            scale,
            canvas,
            steps,
        ),
        ClarityMode::HybridGate => super::contrast_texture::push_steps(
            ctx,
            img,
            &clarity_hybrid::params(texture, clarity),
            clarity_hybrid::VARIANT,
            scale,
            canvas,
            steps,
        ),
    }
}

/// `origin` = the buffer's canvas position (the subsampled guided blocks are
/// anchored on the canvas); `(0, 0)` for a whole frame.
pub(crate) fn apply_bands_resident(
    ctx: &GpuContext,
    image: &GpuImage,
    params: &LocalContrastBandsParams,
    scale: DetailScale,
    origin: (u32, u32),
) -> Result<(), String> {
    let mut steps = Vec::new();
    push_bands_steps(ctx, image, params, scale, origin, &mut steps)?;
    plumbing::submit_steps(ctx, &steps)
}

fn push_bands_steps(
    ctx: &GpuContext,
    img: &GpuImage,
    params: &LocalContrastBandsParams,
    scale: DetailScale,
    origin: (u32, u32),
    steps: &mut Vec<PassStep>,
) -> Result<(), String> {
    let tex = params.texture.clamp(-1.0, 1.0);
    let clar = params.clarity.clamp(-1.0, 1.0);
    let (tex_band, clar_band) = bands(tex, clar, scale);
    let tex_active = tex_band.is_some();
    let clar_active = clar_band.is_some();
    if !tex_active && !clar_active {
        return Ok(()); // identity no-op fast path (CPU parity)
    }
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 {
        return Ok(());
    }
    let n = w * h;
    let dims = (img.width, img.height);
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);

    let luma = plane(device, n, "lc-luma")?;
    let mask = plane(device, n, "lc-mask")?;
    let scratch: [_; 6] = plumbing::planes(device, n, "lc-scratch")?;

    steps.push(make_step(
        device,
        &pl.luma_from_rgba,
        PassParams {
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            f3: 1.0,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &img.buf), (4, &luma)],
        dims,
    )?);

    steps.push(make_step(
        device,
        &pl.gradient,
        PassParams::plane(dims.0, dims.1),
        &[(2, &luma), (4, &scratch[0])],
        dims,
    )?);
    let (taps, r) = filters::gaussian_kernel_for_sigma(scale.px_floored(EDGE_MASK_SIGMA));
    let kern = kernel_buffer(device, &taps)?;
    let conv_params = PassParams {
        radius: r as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    steps.push(make_step(
        device,
        &pl.conv_h,
        conv_params,
        &[(1, &scratch[0]), (2, &scratch[1]), (3, &kern)],
        dims,
    )?);
    steps.push(make_step(
        device,
        &pl.conv_v,
        conv_params,
        &[(1, &scratch[1]), (2, &scratch[0]), (3, &kern)],
        dims,
    )?);
    let (lo, hi) = filters::edge_mask_knee();
    steps.push(make_step(
        device,
        &pl.smoothstep_map,
        PassParams {
            f0: lo,
            f1: hi,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(2, &scratch[0]), (4, &mask)],
        dims,
    )?);

    let tex_base = if let Some(sigma) = tex_band {
        let base = plane(device, n, "lc-tex-base")?;
        push_guided_base(
            steps,
            device,
            pl,
            &luma,
            &scratch,
            &base,
            (w, h),
            sigma,
            local_contrast_bands::texture_guide_eps(),
            origin,
        )?;
        Some(base)
    } else {
        None
    };
    let clar_base = if let Some(sigma) = clar_band {
        let base = plane(device, n, "lc-clar-base")?;
        push_guided_base(
            steps,
            device,
            pl,
            &luma,
            &scratch,
            &base,
            (w, h),
            sigma,
            local_contrast_bands::clarity_guide_eps(),
            origin,
        )?;
        Some(base)
    } else {
        None
    };

    let tau_tex = local_contrast_bands::texture_detail_sigma();
    let tau_clar = local_contrast_bands::clarity_detail_sigma();
    let inv = |tau: f32| if tau > 0.0 { 1.5 / (tau * tau) } else { 0.0 };
    let tex_strength = if tex_active && tau_tex > 0.0 {
        tex * local_contrast_bands::texture_strength_mul()
    } else {
        0.0
    };
    let clar_strength = if clar_active && tau_clar > 0.0 {
        clar * local_contrast_bands::clarity_strength_mul()
    } else {
        0.0
    };
    steps.push(make_step(
        device,
        &pl.kick,
        PassParams {
            f0: tex_strength,
            f1: clar_strength,
            f2: inv(tau_tex),
            f3: inv(tau_clar),
            radius: local_contrast_bands::clarity_hl_floor().to_bits(),
            ..PassParams::plane(dims.0, dims.1)
        },
        &[
            (1, &img.buf),
            (2, &luma),
            (3, &mask),
            (4, tex_base.as_ref().unwrap_or(&luma)),
            (5, clar_base.as_ref().unwrap_or(&luma)),
        ],
        dims,
    )?);

    Ok(())
}

fn push_local_laplacian_steps(
    ctx: &GpuContext,
    img: &GpuImage,
    clarity: f32,
    steps: &mut Vec<PassStep>,
) -> Result<(), String> {
    let width = img.width as usize;
    let height = img.height as usize;
    let params = clarity_cpu::local_laplacian_clarity_params(clarity);
    let Some(plan) =
        local_laplacian::resolve_plan(width, height, params).map_err(|err| err.to_string())?
    else {
        return Ok(());
    };
    let device = &ctx.device;
    let pipelines = plumbing::pipelines(ctx);
    let dummy_read = plane(device, 1, "ll-unused-read-binding")?;
    let dummy_write = plane(device, 1, "ll-unused-write-binding")?;
    let dims = |level: usize| -> Result<(u32, u32), String> {
        Ok((
            u32::try_from(plan.widths[level]).map_err(|_| "local-laplacian width overflow")?,
            u32::try_from(plan.heights[level]).map_err(|_| "local-laplacian height overflow")?,
        ))
    };
    let len = |level: usize| -> Result<usize, String> {
        plan.widths[level]
            .checked_mul(plan.heights[level])
            .ok_or_else(|| "local-laplacian plane size overflow".to_owned())
    };
    let support =
        u32::try_from(plan.max_support).map_err(|_| "local-laplacian support overflow")?;
    let full = (img.width, img.height);
    let finest = dims(0)?;
    let mut input_pyr = Vec::with_capacity(plan.widths.len());
    input_pyr.push(plane(device, len(0)?, "ll-input-0")?);
    steps.push(make_step(
        device,
        &pipelines.luma_from_rgba,
        PassParams {
            w: full.0,
            h: full.1,
            dw: finest.0,
            dh: finest.1,
            s: support,
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::default()
        },
        &[(1, &img.buf), (4, &input_pyr[0])],
        finest,
    )?);
    for level in 1..plan.widths.len() {
        let coarse = plane(device, len(level)?, "ll-input")?;
        let previous = dims(level - 1)?;
        let current = dims(level)?;
        steps.push(make_step(
            device,
            &pipelines.downsample_box,
            PassParams {
                w: previous.0,
                h: previous.1,
                dw: current.0,
                dh: current.1,
                ..PassParams::default()
            },
            &[(2, &input_pyr[level - 1]), (4, &coarse)],
            current,
        )?);
        input_pyr.push(coarse);
    }

    let mut remap_pyr = Vec::with_capacity(local_laplacian::NUM_GAMMA);
    let sigma = plan.params.midtone.max(1.0e-4);
    for gamma in local_laplacian::GAMMA {
        let mut pyramid = Vec::with_capacity(plan.widths.len());
        let remapped = plane(device, len(0)?, "ll-remap-0")?;
        steps.push(make_step(
            device,
            &pipelines.guided_fit,
            PassParams {
                w: finest.0,
                h: finest.1,
                radius: plan.params.clarity.to_bits(),
                f0: gamma,
                f1: sigma,
                f2: plan.params.shadows,
                f3: plan.params.highlights,
                ..PassParams::default()
            },
            &[
                (2, &input_pyr[0]),
                (3, &dummy_read),
                (4, &remapped),
                (5, &dummy_write),
            ],
            finest,
        )?);
        pyramid.push(remapped);
        for level in 1..plan.widths.len() {
            let coarse = plane(device, len(level)?, "ll-remap")?;
            let previous = dims(level - 1)?;
            let current = dims(level)?;
            steps.push(make_step(
                device,
                &pipelines.downsample_box,
                PassParams {
                    w: previous.0,
                    h: previous.1,
                    dw: current.0,
                    dh: current.1,
                    ..PassParams::default()
                },
                &[(2, &pyramid[level - 1]), (4, &coarse)],
                current,
            )?);
            pyramid.push(coarse);
        }
        remap_pyr.push(pyramid);
    }

    let last = plan.widths.len() - 1;
    let mut output = plane(device, len(last)?, "ll-output-coarse")?;
    let coarse_dims = dims(last)?;
    steps.push(make_step(
        device,
        &pipelines.smoothstep_map,
        PassParams {
            dw: coarse_dims.0,
            ..PassParams::plane(coarse_dims.0, coarse_dims.1)
        },
        &[(2, &input_pyr[last]), (4, &output)],
        coarse_dims,
    )?);
    for level in (0..last).rev() {
        let current = dims(level)?;
        let coarse = dims(level + 1)?;
        let fine = plane(device, len(level)?, "ll-output-fine")?;
        steps.push(make_step(
            device,
            &pipelines.upsample_combine,
            PassParams {
                w: current.0,
                h: current.1,
                dw: coarse.0,
                dh: coarse.1,
                ..PassParams::default()
            },
            &[(2, &output), (3, &dummy_read), (4, &fine), (6, &dummy_read)],
            current,
        )?);
        for pair in 0..local_laplacian::NUM_GAMMA - 1 {
            steps.push(make_step(
                device,
                &pipelines.combine_full,
                PassParams {
                    w: current.0,
                    h: current.1,
                    dw: coarse.0,
                    dh: coarse.1,
                    radius: pair as u32,
                    f0: local_laplacian::GAMMA[pair],
                    f1: local_laplacian::GAMMA[pair + 1],
                    ..PassParams::default()
                },
                &[
                    (2, &input_pyr[level]),
                    (3, &remap_pyr[pair][level]),
                    (4, &fine),
                    (6, &remap_pyr[pair][level + 1]),
                    (7, &remap_pyr[pair + 1][level]),
                    (8, &remap_pyr[pair + 1][level + 1]),
                ],
                current,
            )?);
        }
        output = fine;
    }
    steps.push(make_step(
        device,
        &pipelines.kick,
        PassParams {
            w: full.0,
            h: full.1,
            dw: finest.0,
            dh: finest.1,
            s: support,
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::default()
        },
        &[
            (1, &img.buf),
            (2, &output),
            (3, &output),
            (4, &output),
            (5, &output),
        ],
        full,
    )?);
    Ok(())
}

/// The regional support `(halo, alignment)` of the row on a `canvas`, or
/// `None` for the local-laplacian clarity arm and the contrast & texture port:
/// their pyramids are functions of the whole frame (the port's running column
/// sums too). The halo-gated pyramid has one (`contrast_texture::region_support`).
///
/// The unsharp bands read the edge mask (one gradient pixel and its blur) and
/// each band's guided base. A base at full resolution runs two box stages of
/// direct sums; a subsampled one averages `s`-pixel blocks anchored on the
/// buffer origin (alignment `s`), runs the two box stages on them, and
/// interpolates back from the two nearest block centres.
pub(crate) fn region_support(
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    canvas: (u32, u32),
) -> Option<(u32, u32)> {
    let texture = texture.clamp(-1.0, 1.0);
    let clarity = clarity.max(0.0).clamp(-1.0, 1.0);
    let clarity = match mode {
        ClarityMode::UnsharpBands => clarity,
        ClarityMode::LocalLaplacian if clarity.abs() > 1.0e-4 => return None,
        ClarityMode::LocalLaplacian => 0.0,
        // Frame-relative pyramid: an engaged plan needs the whole frame.
        ClarityMode::ContrastTexture
            if !clarity_cpu::contrast_texture_params(texture, clarity).is_identity() =>
        {
            return None;
        }
        ClarityMode::ContrastTexture => return Some((0, 1)),
        ClarityMode::HybridGate => {
            return Some(super::contrast_texture::region_support(
                &clarity_hybrid::params(texture, clarity),
                scale,
                canvas,
            ));
        }
    };
    let (tex_band, clar_band) = bands(texture, clarity, scale);
    if tex_band.is_none() && clar_band.is_none() {
        return Some((0, 1));
    }
    let edge = 1 + filters::gaussian_kernel_for_sigma(scale.px_floored(EDGE_MASK_SIGMA)).1 as u32;
    let mut halo = edge;
    let mut align = 1_u32;
    for sigma in [tex_band, clar_band].into_iter().flatten() {
        let (s, radii) = guided_plan(sigma, canvas.0 as usize, canvas.1 as usize);
        let stage = 2 * radii.iter().sum::<usize>() as u32;
        let (base, base_align) = if s == 1 {
            (stage, 1)
        } else {
            (s as u32 * (stage + 2), s as u32)
        };
        halo = halo.max(base);
        align = crate::gpu::spatial::plumbing::lcm(align, base_align);
    }
    Some((halo, align))
}

fn guided_plan(sigma: f32, w: usize, h: usize) -> (usize, Vec<usize>) {
    let s = ((sigma / 4.0).round() as usize)
        .clamp(1, 8)
        .min(w)
        .min(h)
        .max(1);
    let ds_sigma = (sigma / s as f32).max(0.5);
    let radii = filters::compute_box_radii_for_sigma(ds_sigma, 3)
        .into_iter()
        .filter(|&r| r > 0)
        .collect();
    (s, radii)
}

#[allow(clippy::too_many_arguments)] // one dispatch site per band, mirrors the CPU call shape
fn push_guided_base(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static plumbing::Pipelines,
    luma: &wgpu::Buffer,
    scratch: &[plumbing::Plane; 6],
    out: &wgpu::Buffer,
    (w, h): (usize, usize),
    sigma: f32,
    eps: f32,
    origin: (u32, u32),
) -> Result<(), String> {
    let (s, radii) = guided_plan(sigma, w, h);
    if radii.is_empty() {
        return Err(format!("guided σ={sigma}: all box radii 0 (degenerate)"));
    }
    let full = (w as u32, h as u32);
    if s == 1 {
        plumbing::push_box_passes_with(
            steps,
            device,
            pl,
            luma,
            &scratch[0],
            &scratch[1],
            full,
            &radii,
            false,
            plumbing::ColumnSum::Direct,
        )?;
        plumbing::push_box_passes_with(
            steps,
            device,
            pl,
            luma,
            &scratch[2],
            &scratch[3],
            full,
            &radii,
            true,
            plumbing::ColumnSum::Direct,
        )?;
        steps.push(make_step(
            device,
            &pl.guided_fit,
            PassParams {
                f0: eps,
                ..PassParams::plane(full.0, full.1)
            },
            &[
                (2, &scratch[1]),
                (3, &scratch[3]),
                (4, &scratch[0]),
                (5, &scratch[2]),
            ],
            full,
        )?);
        plumbing::push_box_passes_with(
            steps,
            device,
            pl,
            &scratch[0],
            &scratch[4],
            &scratch[5],
            full,
            &radii,
            false,
            plumbing::ColumnSum::Direct,
        )?;
        plumbing::push_box_passes_with(
            steps,
            device,
            pl,
            &scratch[2],
            &scratch[1],
            &scratch[3],
            full,
            &radii,
            false,
            plumbing::ColumnSum::Direct,
        )?;
        steps.push(make_step(
            device,
            &pl.combine_full,
            PassParams::plane(full.0, full.1),
            &[
                (2, &scratch[5]),
                (3, &scratch[3]),
                (4, out),
                (6, luma),
                (7, luma),
                (8, luma),
            ],
            full,
        )?);
        return Ok(());
    }

    let dw = w.div_ceil(s);
    let dh = h.div_ceil(s);
    let dn = dw * dh;
    let small: [_; 7] = plumbing::planes(device, dn, "lc-small")?;
    let low = (dw as u32, dh as u32);
    let ds_params = PassParams {
        w: full.0,
        h: full.1,
        dw: low.0,
        dh: low.1,
        s: s as u32,
        ..PassParams::default()
    };
    // The upsample samples on the canvas (exact integers in f32).
    let up_params = PassParams {
        f0: origin.0 as f32,
        f1: origin.1 as f32,
        ..ds_params
    };
    steps.push(make_step(
        device,
        &pl.downsample_box,
        ds_params,
        &[(2, luma), (4, &small[0])],
        low,
    )?);
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[0],
        &small[1],
        &small[2],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[0],
        &small[3],
        &small[4],
        low,
        &radii,
        true,
        plumbing::ColumnSum::Direct,
    )?;
    steps.push(make_step(
        device,
        &pl.guided_fit,
        PassParams {
            f0: eps,
            ..PassParams::plane(low.0, low.1)
        },
        &[
            (2, &small[2]),
            (3, &small[4]),
            (4, &small[1]),
            (5, &small[3]),
        ],
        low,
    )?);
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[1],
        &small[5],
        &small[6],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[3],
        &small[2],
        &small[4],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    steps.push(make_step(
        device,
        &pl.upsample_combine,
        up_params,
        &[(2, &small[6]), (3, &small[4]), (6, luma), (4, out)],
        full,
    )?);
    Ok(())
}
