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
// Resident defringe shares CPU hue-band resolution and Gaussian kernels.
// Its mean chroma-edge statistic reduces on the device, so local mask use
// never introduces full-plane transport inside a resident chain.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use redlnx_common::DefringeSettings;

use crate::operators::detail::DetailScale;
use crate::operators::detail::defringe::{
    BAND_CORE, EDGE_GATE_K, EDGE_SIGMA, MIN_SAT, auto, hue_bands, lab_matrix,
};
use crate::pipeline::LinearImage;

use super::super::super::context::{self, GpuContext};
use super::super::plumbing::{self, GpuImage, PassStep, make_step_params, plane};

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static CPU_FALLBACK_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Default)]
pub struct DefringeTimings {
    pub upload: Duration,
    pub chroma_submit: Duration,
    pub desat_submit: Duration,
    pub final_readback: Duration,
}

/// Uniform mirror of defringe_planes.wgsl's DefringeParams block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct DefringeParams {
    w: u32,
    h: u32,
    inv_scale: f32,
    min_sat: f32,
    p_amount: f32,
    p_center: f32,
    p_hw: f32,
    g_amount: f32,
    g_center: f32,
    g_hw: f32,
    band_core: f32,
    pad1: f32,
    selection_matrix: [[f32; 4]; 3],
    lab_matrix: [[f32; 4]; 3],
}

/// Uniform mirror of defringe_auto.wgsl's AutoParams block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct AutoParams {
    w: u32,
    h: u32,
    radius: u32,
    cell: u32,
    gw: u32,
    gh: u32,
    // Canvas origin of the buffer and the canvas cell its grid starts at.
    ox: u32,
    oy: u32,
    gx0: u32,
    gy0: u32,
    automatic: u32,
    pad1: u32,
    floor: f32,
    low: f32,
    high: f32,
    prior: f32,
    min_sat: f32,
    band_core: f32,
    hue_confidence: f32,
    pad2: f32,
    p_center: f32,
    p_hw: f32,
    g_center: f32,
    g_hw: f32,
    mp: [f32; 4],
    mg: [f32; 4],
    luma: [f32; 4],
    selection_matrix: [[f32; 4]; 3],
}

/// Automatic fringe removal and the manual bands, one pass on the resident frame.
pub(crate) fn apply_family_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    defringe: &DefringeSettings,
    automatic: bool,
    scale: DetailScale,
    window: plumbing::CanvasWindow,
) -> Result<(), String> {
    let bands = auto::Bands::of(automatic, defringe);
    if !bands.is_active() {
        return Ok(());
    }
    apply_auto_resident(ctx, gpu_img, scale, window, &bands)
}

/// The canvas pixels a region of the automatic pass reads around each output
/// pixel: the luminance extremes of the pixel and of every pixel in its cells,
/// one cell for the canvas-anchored grid, the grid blur and the bilinear read.
pub(crate) fn auto_region_halo(scale: DetailScale) -> u32 {
    let (cell, sigma) = auto::grid(scale);
    let (_, blur) = crate::filters::gaussian_kernel_for_sigma(sigma);
    (2 * auto::radius(scale) + cell * (blur + 2)) as u32
}

fn apply_auto_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    scale: DetailScale,
    window: plumbing::CanvasWindow,
    bands: &auto::Bands,
) -> Result<(), String> {
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok(());
    }
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);
    let [purple, green] = auto::auto_bands();
    let manual = |band: Option<crate::operators::detail::defringe::HueBand>| {
        band.map_or([0.0; 4], |b| [b.amount, b.center, b.half_width, 0.0])
    };
    let (cell, sigma) = auto::grid(scale);
    // The grid is the canvas's: cells start on multiples of `cell` there.
    let (_, origin) = plumbing::window_of(window, gpu_img);
    let cell32 = cell as u32;
    let (gx0, gy0) = (origin.0 / cell32, origin.1 / cell32);
    let grid = (
        (origin.0 + dims.0).div_ceil(cell32) - gx0,
        (origin.1 + dims.1).div_ceil(cell32) - gy0,
    );
    let grid_n = (grid.0 * grid.1) as usize;
    let params = AutoParams {
        w: dims.0,
        h: dims.1,
        radius: auto::radius(scale) as u32,
        cell: cell32,
        gw: grid.0,
        gh: grid.1,
        ox: origin.0,
        oy: origin.1,
        gx0,
        gy0,
        automatic: u32::from(bands.automatic.is_some()),
        mp: manual(bands.manual[0]),
        mg: manual(bands.manual[1]),
        floor: auto::CONTRAST_FLOOR,
        low: auto::CONTRAST_LOW,
        high: auto::CONTRAST_HIGH,
        prior: auto::NEUTRAL_PRIOR,
        min_sat: MIN_SAT,
        band_core: BAND_CORE,
        hue_confidence: auto::HUE_CONFIDENCE,
        p_center: purple.center,
        p_hw: purple.half_width,
        g_center: green.center,
        g_hw: green.half_width,
        luma: [
            crate::color::LUMA_R,
            crate::color::LUMA_G,
            crate::color::LUMA_B,
            0.0,
        ],
        selection_matrix: crate::color::LIN_REC2020_TO_LIN_SRGB.map(|[r, g, b]| [r, g, b, 0.0]),
        ..AutoParams::default()
    };
    let horizontal = plane(device, n * 2, "defringe-auto-horizontal")?;
    let extremes = plane(device, n * 2, "defringe-auto-extremes")?;
    let cells = plane(device, grid_n * auto::PLANES, "defringe-auto-cells")?;
    let ping = plane(device, grid_n * auto::PLANES, "defringe-auto-ping")?;
    let mut steps = vec![
        make_step_params(
            device,
            &pl.defringe_auto_extreme_h,
            &params,
            &[(1, &gpu_img.buf), (4, &horizontal)],
            dims,
        )?,
        make_step_params(
            device,
            &pl.defringe_auto_extreme_v,
            &params,
            &[(2, &horizontal), (3, &extremes)],
            dims,
        )?,
        make_step_params(
            device,
            &pl.defringe_auto_cells,
            &params,
            &[(1, &gpu_img.buf), (3, &extremes), (4, &cells)],
            grid,
        )?,
    ];
    plumbing::push_gaussian_blur_layers(
        &mut steps,
        device,
        pl,
        &cells,
        &ping,
        grid,
        auto::PLANES as u32,
        sigma,
    )?;
    steps.push(make_step_params(
        device,
        &pl.defringe_auto_apply,
        &params,
        &[(1, &gpu_img.buf), (2, &cells), (3, &extremes)],
        dims,
    )?);
    plumbing::submit_steps(ctx, &steps)
}

/// Preview economic-cut entry: mirrors `defringe_ported`. Returns `true` only
/// when the GPU produced the result; otherwise the CPU row runs on the
/// untouched input.
pub fn try_apply_preview_stage2(
    image: &mut LinearImage,
    defringe: &DefringeSettings,
    automatic: bool,
    scale: DetailScale,
) -> bool {
    if !auto::Bands::of(automatic, defringe).is_active() {
        return false; // identity — the CPU operator no-ops just as fast
    }
    if image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return false;
    }
    let Some(ctx) = context::current() else {
        CPU_FALLBACK_LOGGED.get_or_init(|| {
            redlnx_common::trace_event!(
                "preview_economic_defringe_cpu",
                "msg=\"preview economic defringe: CPU path (GPU context not initialized)\""
            );
        });
        return false;
    };
    match apply_linear(&ctx, image, defringe, automatic, scale) {
        Ok(_) => {
            GPU_PATH_LOGGED.get_or_init(|| {
                redlnx_common::trace_event!(
                    "preview_economic_defringe_gpu",
                    "backend={} adapter={}",
                    redlnx_common::trace::quoted(&ctx.backend.to_string()),
                    redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                );
            });
            true
        }
        Err(err) => {
            if GPU_ERROR_LOGGED.set(()).is_ok() {
                tracing::warn!("preview economic defringe GPU failed ({err}); falling back to CPU");
            } else {
                redlnx_common::trace_event!(
                    "gpu_defringe_retry_failed",
                    "msg=\"gpu defringe failed again ({err}), CPU fallback\""
                );
            }
            false
        }
    }
}

/// Transport entry for callers without a resident frame; statistics stay on-device.
/// The input changes only after every pass and the final download succeed.
pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    defringe: &DefringeSettings,
    automatic: bool,
    scale: DetailScale,
) -> Result<DefringeTimings, String> {
    let bands = auto::Bands::of(automatic, defringe);
    if !bands.is_active() || image.pixels.is_empty() {
        return Ok(DefringeTimings::default()); // identity no-op (CPU parity)
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    let mut timings = DefringeTimings {
        upload: t.elapsed(),
        ..DefringeTimings::default()
    };
    let t = Instant::now();
    apply_auto_resident(ctx, &gpu_img, scale, None, &bands)?;
    timings.desat_submit = t.elapsed();
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    timings.final_readback = t.elapsed();
    Ok(timings)
}

/// Rows a region of [`apply_resident_mapped`] reads around each output pixel: the
/// chroma blur's support and the edge's 3x3 neighbourhood.
pub(crate) fn mask_region_support(scale: DetailScale) -> (u32, u32) {
    let (halo, align) = plumbing::gaussian_support(scale.px(EDGE_SIGMA));
    (halo + 1, align)
}

/// The manual defringe on a resident frame, with the frame's inverse mean
/// edge given (`inverse`), as a region of a measured frame binds it; without
/// it the frame's own is reduced and returned for a whole frame to keep.
pub(crate) fn apply_resident_mapped(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    defringe: &DefringeSettings,
    scale: DetailScale,
    inverse: Option<&wgpu::Buffer>,
) -> Result<(DefringeTimings, Option<wgpu::Buffer>), String> {
    let mut timings = DefringeTimings::default();
    let (purple, green) = hue_bands(defringe);
    if purple.is_none() && green.is_none() {
        return Ok((timings, None)); // identity no-op fast path (CPU parity)
    }
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok((timings, None));
    }
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);
    let (p_amount, p_center, p_hw) =
        purple.map_or((0.0, 0.0, 1.0), |b| (b.amount, b.center, b.half_width));
    let (g_amount, g_center, g_hw) =
        green.map_or((0.0, 0.0, 1.0), |b| (b.amount, b.center, b.half_width));
    let base_params = DefringeParams {
        w: dims.0,
        h: dims.1,
        min_sat: MIN_SAT,
        band_core: BAND_CORE,
        selection_matrix: crate::color::LIN_REC2020_TO_LIN_SRGB.map(|[r, g, b]| [r, g, b, 0.0]),
        lab_matrix: lab_matrix().map(|[r, g, b]| [r, g, b, 0.0]),
        p_amount,
        p_center,
        p_hw,
        g_amount,
        g_center,
        g_hw,
        ..DefringeParams::default()
    };

    let chroma = plane(device, n * 2, "defringe-chroma")?;
    let ping = plane(device, n * 2, "defringe-ping")?;
    let edge = plane(device, n * 2, "defringe-edge")?;
    let mut steps: Vec<PassStep> = vec![make_step_params(
        device,
        &pl.defringe_chroma,
        &base_params,
        &[(1, &gpu_img.buf), (4, &chroma)],
        dims,
    )?];
    plumbing::push_gaussian_blur_layers(
        &mut steps,
        device,
        pl,
        &chroma,
        &ping,
        dims,
        2,
        scale.px(EDGE_SIGMA),
    )?;
    steps.push(make_step_params(
        device,
        &pl.defringe_edge,
        &base_params,
        &[(1, &gpu_img.buf), (2, &chroma), (4, &edge)],
        dims,
    )?);
    let t = Instant::now();
    plumbing::submit_steps(ctx, &steps)?;
    timings.chroma_submit = t.elapsed();

    let measured = inverse
        .is_none()
        .then(|| super::masks::reduction::inverse_mean_edge(ctx, &edge, n, EDGE_GATE_K))
        .transpose()?;
    let inverse = inverse
        .or(measured.as_ref())
        .ok_or("defringe mean edge missing")?;

    let desat = [make_step_params(
        device,
        &pl.defringe_desat,
        &base_params,
        &[(1, &gpu_img.buf), (2, &edge), (4, inverse)],
        dims,
    )?];
    let t = Instant::now();
    plumbing::submit_steps(ctx, &desat)?;
    timings.desat_submit = t.elapsed();
    Ok((timings, measured))
}
