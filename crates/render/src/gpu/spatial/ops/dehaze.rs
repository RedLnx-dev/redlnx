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

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::color;
use crate::filters;
use crate::operators::basic::dehaze::{
    self, DehazeAmbient, DehazeParams, MIST_GLOW_GAIN_MAX, MIST_GLOW_SIZE, MIST_GLOW_THRESHOLD,
    NEGATIVE_VEIL_GREY, NEGATIVE_VEIL_MAX, TRANSMISSION_GUIDE_SIGMA,
};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

use super::super::super::context::{self, GpuContext};
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, plane};
use super::glow;

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static CPU_FALLBACK_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

/// Lanes one probe occupies in the readback buffer: r, g, b, dark. Mirrored by
/// `ambient_probe` in dehaze_planes.wgsl, which packs them in this order.
pub(crate) const AMBIENT_PROBE_LANES: usize = 4;
/// Probes per row of the clipped-probe marking dispatch, which lays the flat
/// lattice out in 2D to stay under the per-dimension workgroup limit.
const PROBE_MARK_ROW: usize = 1024;

/// Where the positive branch takes its frame-global ambient.
#[derive(Clone, Debug)]
pub(crate) enum AmbientSource {
    /// Measure it on the frame — the whole canvas — and publish it.
    Measure(AmbientSink),
    /// A region's: the ambient its canvas measured.
    Given(DehazeAmbient),
}

/// The ambient a whole-canvas run measured, for the checkpoint to carry.
#[derive(Clone, Debug, Default)]
pub struct AmbientSink(std::sync::Arc<std::sync::Mutex<Option<DehazeAmbient>>>);

impl AmbientSink {
    pub(crate) fn publish(&self, ambient: DehazeAmbient) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(ambient);
        }
    }

    pub fn take(&self) -> Option<DehazeAmbient> {
        self.0.lock().ok()?.take()
    }
}

/// The regional support `(halo, alignment)` of the row on a `canvas`. The
/// veil is a glow sized on the canvas. Haze removal reads a frame-global
/// ambient: with it given (`ambient`), the rest is the normalised dark channel
/// (the patch minimum) and the subsampled guided transmission; without it the
/// row has no regional support.
pub(crate) fn region_support(
    amount: f32,
    scale: DetailScale,
    canvas: (u32, u32),
    ambient: bool,
) -> Option<(u32, u32)> {
    let amount = amount.clamp(-1.0, 1.0);
    if amount < 0.0 {
        return Some(plumbing::gaussian_support(glow::sigma(
            canvas,
            MIST_GLOW_SIZE,
        )));
    }
    if !ambient {
        return None;
    }
    let patch = dehaze::patch_radius(scale) as u32;
    let (s, radii) = guided_cross_plan(
        scale.px_floored(TRANSMISSION_GUIDE_SIGMA),
        canvas.0 as usize,
        canvas.1 as usize,
    );
    let stage = 2 * radii.iter().sum::<usize>() as u32;
    Some((patch + s as u32 * (stage + 2), s as u32))
}

/// The block size and low-resolution box radii of [`push_guided_cross_in`].
fn guided_cross_plan(sigma: f32, w: usize, h: usize) -> (usize, Vec<usize>) {
    let s = ((sigma / 4.0).round() as usize)
        .clamp(1, 8)
        .min(w)
        .min(h)
        .max(1);
    let radii = filters::compute_box_radii_for_sigma((sigma / s as f32).max(0.5), 3)
        .into_iter()
        .filter(|&r| r > 0)
        .collect();
    (s, radii)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DehazeTimings {
    pub upload: Duration,
    pub dark_submit: Duration,
    pub probe_readback: Duration,
    pub ambient_cpu: Duration,
    pub body_submit: Duration,
    pub final_readback: Duration,
}

#[derive(Clone, Debug)]
pub struct DehazeDebug {
    pub dark_probes: Vec<f32>,
    pub a0: [f32; 3],
    pub distance_max: f32,
    pub timings: DehazeTimings,
}

/// `ambient` receives the frame's measured ambient when the result is taken, so
/// a regional render can reuse it as it does after a run.
pub fn try_apply_preview_stage2(
    image: &mut LinearImage,
    amount: f32,
    scale: DetailScale,
    ambient: &AmbientSink,
) -> bool {
    let amount = amount.clamp(-1.0, 1.0);
    if amount.abs() < 1e-4 || image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return false;
    }
    let Some(ctx) = context::current() else {
        CPU_FALLBACK_LOGGED.get_or_init(|| {
            redlnx_common::trace_event!(
                "dehaze_path",
                "msg=\"preview stage-2 dehaze: CPU path (GPU context not initialized)\""
            );
        });
        return false;
    };
    let mut candidate = image.clone();
    // Measured into a local sink: the resident pass publishes before it can
    // still fail, and only a taken result may hand its ambient on.
    let measured = AmbientSink::default();
    match apply_linear_with(
        &ctx,
        &mut candidate,
        &DehazeParams { amount },
        scale,
        &measured,
        false,
    ) {
        Ok(_) => {
            *image = candidate;
            if let Some(value) = measured.take() {
                ambient.publish(value);
            }
            GPU_PATH_LOGGED.get_or_init(|| {
                redlnx_common::trace_event!(
                    "dehaze_path",
                    "backend={} adapter={}",
                    redlnx_common::trace::quoted(&ctx.backend.to_string()),
                    redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                );
            });
            true
        }
        Err(err) => {
            if GPU_ERROR_LOGGED.set(()).is_ok() {
                tracing::warn!("preview stage-2 dehaze GPU failed ({err}); falling back to CPU");
            } else {
                redlnx_common::trace_event!(
                    "gpu_dehaze_retry_failed",
                    "msg=\"gpu dehaze failed again ({err}), CPU fallback\""
                );
            }
            false
        }
    }
}

/// The diagnostic entry point: the result carries the probe lattice.
pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &DehazeParams,
    scale: DetailScale,
) -> Result<DehazeDebug, String> {
    apply_linear_with(ctx, image, params, scale, &AmbientSink::default(), true)
}

fn apply_linear_with(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &DehazeParams,
    scale: DetailScale,
    ambient: &AmbientSink,
    keep_probes: bool,
) -> Result<DehazeDebug, String> {
    let started = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    let upload = started.elapsed();
    let mut debug = apply_resident_with(
        ctx,
        &gpu_img,
        params,
        scale,
        &AmbientSource::Measure(ambient.clone()),
        None,
        keep_probes,
    )?;
    debug.timings.upload = upload;
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    debug.timings.final_readback = t.elapsed();
    Ok(debug)
}

/// The negative branch as a device-only chain with the mist glow sized on
/// `canvas`, shared with the local-mask dispatch (`ops::masks::dehaze`). The
/// mist plane comes from the same bloom/halation glow gather the masks use, so
/// the veil never needs a host mirror of the frame; the positive branch keeps
/// its probe lattice.
pub(crate) fn apply_negative_resident_in(
    ctx: &GpuContext,
    frame: &GpuImage,
    amount: f32,
    canvas: (u32, u32),
) -> Result<(), String> {
    let amount = amount.clamp(-1.0, 0.0);
    let dims = (frame.width, frame.height);
    let n = (frame.width as usize) * (frame.height as usize);
    let planes = plumbing::planes::<4>(&ctx.device, n, "dehaze-mist")?;
    let mut steps = Vec::new();
    glow::push_luma(&mut steps, ctx, frame, &planes[0])?;
    glow::push_gather(
        &mut steps,
        ctx,
        dims,
        &planes[0],
        None,
        &planes[1],
        MIST_GLOW_THRESHOLD,
        0.0,
    )?;
    plumbing::push_gaussian_blur(
        &mut steps,
        &ctx.device,
        plumbing::pipelines(ctx),
        &planes[1],
        &planes[2],
        &planes[3],
        dims,
        glow::sigma(canvas, MIST_GLOW_SIZE),
    )?;
    let k = (-amount * NEGATIVE_VEIL_MAX).clamp(0.0, NEGATIVE_VEIL_MAX);
    steps.push(make_step(
        &ctx.device,
        &plumbing::pipelines(ctx).dehaze_negative,
        PassParams {
            f0: 1.0 - k,
            f1: NEGATIVE_VEIL_GREY * k,
            f2: -amount * MIST_GLOW_GAIN_MAX,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &frame.buf), (2, &planes[3])],
        dims,
    )?);
    plumbing::submit_steps(ctx, &steps)
}

/// The resident-buffer op (chaining convention): reads and writes `img.buf` in
/// place, filling every timing except upload/final_readback, with the ambient
/// taken from `source` and the canvas window of a regional run: the veil glow
/// is sized on the canvas and the guided transmission interpolates on canvas
/// coordinates. The negative branch composites the mist plane on the device;
/// the positive branch reduces its ambient on the device.
pub(crate) fn apply_resident_in(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    params: &DehazeParams,
    scale: DetailScale,
    source: &AmbientSource,
    window: plumbing::CanvasWindow,
) -> Result<DehazeDebug, String> {
    apply_resident_with(ctx, gpu_img, params, scale, source, window, false)
}

fn apply_resident_with(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    params: &DehazeParams,
    scale: DetailScale,
    source: &AmbientSource,
    window: plumbing::CanvasWindow,
    keep_probes: bool,
) -> Result<DehazeDebug, String> {
    let amount = params.amount.clamp(-1.0, 1.0);
    let mut timings = DehazeTimings::default();
    let (canvas, origin) = plumbing::window_of(window, gpu_img);
    if amount < 0.0 {
        let t = Instant::now();
        apply_negative_resident_in(ctx, gpu_img, amount, canvas)?;
        timings.body_submit = t.elapsed();
        return Ok(DehazeDebug {
            dark_probes: Vec::new(),
            a0: [0.0; 3],
            distance_max: 0.0,
            timings,
        });
    }

    let dims = (gpu_img.width, gpu_img.height);
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    let pl = plumbing::pipelines(ctx);
    // The pipe-scaled He stencil, resolved by the CPU operator so both engines
    // read one radius (`dehaze::patch_radius`).
    let min_params = PassParams {
        radius: dehaze::patch_radius(scale) as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    let (ambient, dark_probes) = match source {
        AmbientSource::Given(ambient) => (*ambient, Vec::new()),
        AmbientSource::Measure(sink) => {
            let (ambient, dark_probes) =
                measure_ambient(ctx, gpu_img, min_params, &mut timings, keep_probes)?;
            sink.publish(ambient);
            (ambient, dark_probes)
        }
    };
    let DehazeAmbient { a0, distance_max } = ambient;

    let norm = plane(&ctx.device, n, "dehaze-norm-min")?;
    let norm_h = plane(&ctx.device, n, "dehaze-norm-h")?;
    let dark_norm = plane(&ctx.device, n, "dehaze-dark-norm")?;
    let t_raw = plane(&ctx.device, n, "dehaze-t-raw")?;
    let luma = plane(&ctx.device, n, "dehaze-luma")?;
    let transmission = plane(&ctx.device, n, "dehaze-transmission")?;
    let strength = amount * dehaze::dehaze_strength_max();
    let t_min = (-dehaze::dehaze_distance() * distance_max)
        .exp()
        .clamp(1.0 / 1024.0, 1.0);
    let mut steps = vec![
        make_step(
            &ctx.device,
            &pl.dehaze_norm_min,
            PassParams {
                f0: 1.0 / a0[0],
                f1: 1.0 / a0[1],
                f2: 1.0 / a0[2],
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(1, &gpu_img.buf), (4, &norm)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_min_h,
            min_params,
            &[(2, &norm), (4, &norm_h)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_min_v,
            min_params,
            &[(2, &norm_h), (4, &dark_norm)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_transmission,
            PassParams {
                f0: strength,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(2, &dark_norm), (4, &t_raw)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.luma_from_rgba,
            PassParams {
                f0: color::LUMA_R,
                f1: color::LUMA_G,
                f2: color::LUMA_B,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(1, &gpu_img.buf), (4, &luma)],
            dims,
        )?,
    ];
    push_guided_cross_in(
        &mut steps,
        ctx,
        &luma,
        &t_raw,
        &transmission,
        (dims.0 as usize, dims.1 as usize),
        scale.px_floored(TRANSMISSION_GUIDE_SIGMA),
        origin,
    )?;
    steps.push(make_step(
        &ctx.device,
        &pl.dehaze_recover,
        PassParams {
            f0: a0[0],
            f1: a0[1],
            f2: a0[2],
            f3: t_min,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &gpu_img.buf), (2, &transmission), (3, &norm)],
        dims,
    )?);
    let t = Instant::now();
    plumbing::submit_steps(ctx, &steps)?;
    timings.body_submit = t.elapsed();
    Ok(DehazeDebug {
        dark_probes,
        a0,
        distance_max,
        timings,
    })
}

struct AmbientPipelines {
    clear: wgpu::ComputePipeline,
    histogram: wgpu::ComputePipeline,
    select: wgpu::ComputePipeline,
    block_sums: wgpu::ComputePipeline,
}

fn ambient_pipelines(ctx: &GpuContext) -> &'static AmbientPipelines {
    static PIPELINES: crate::gpu::context::DeviceCell<AmbientPipelines> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-dehaze-ambient",
            include_str!("../shaders/dehaze_ambient.wgsl"),
        );
        AmbientPipelines {
            clear: plumbing::pipeline(&ctx.device, &module, "clear_histogram"),
            histogram: plumbing::pipeline(&ctx.device, &module, "histogram"),
            select: plumbing::pipeline(&ctx.device, &module, "select_bin"),
            block_sums: plumbing::pipeline(&ctx.device, &module, "block_sums"),
        }
    })
}

/// The steps reducing the probe lattice to the in-order block sums of
/// [`dehaze::ambient_from_probes`] and the dark quantile (the slot after the
/// last block), in `partials`.
fn push_ambient_reduction(
    ctx: &GpuContext,
    probe: &wgpu::Buffer,
    probes: usize,
    peak: &wgpu::Buffer,
    partials: &wgpu::Buffer,
    blocks: usize,
    steps: &mut Vec<PassStep>,
) -> Result<(), String> {
    let pl = ambient_pipelines(ctx);
    let hist = plane(&ctx.device, 256, "dehaze-ambient-histogram")?;
    let state = plane(&ctx.device, 8, "dehaze-ambient-select")?;
    let n = u32::try_from(probes).map_err(|_| "dehaze probe count exceeds u32")?;
    let params = |target: u32, pass: u32| PassParams {
        w: n,
        h: pass,
        dw: target,
        dh: dehaze::quantile_rank(probes, dehaze::DARK_CHANNEL_QUANTILE) as u32,
        s: blocks as u32,
        radius: dehaze::AMBIENT_SUM_BLOCK as u32,
        f0: dehaze::BRIGHT_QUANTILE,
        ..PassParams::default()
    };
    // Auto layouts: each entry point binds exactly the buffers it reads.
    let one = |pipeline, params, bindings: &[(u32, &wgpu::Buffer)], groups: u32, size: u32| {
        plumbing::make_step_groups(
            &ctx.device,
            pipeline,
            params,
            bindings,
            (groups * size, 1),
            (groups, 1),
            1,
        )
    };
    for target in 0..2 {
        for pass in 0..4 {
            let p = params(target, pass);
            steps.push(one(&pl.clear, p, &[(2, &hist), (3, &state)], 1, 256)?);
            steps.push(one(
                &pl.histogram,
                p,
                &[(1, probe), (2, &hist), (3, &state)],
                n.div_ceil(256),
                256,
            )?);
            steps.push(one(&pl.select, p, &[(2, &hist), (3, &state)], 1, 1)?);
        }
    }
    steps.push(one(
        &pl.block_sums,
        params(0, 0),
        &[(1, probe), (3, &state), (4, partials), (5, peak)],
        (blocks as u32 + 1).div_ceil(64),
        64,
    )?);
    Ok(())
}

/// Device bytes per pixel of [`measure_ambient_resident`]: the frame and the
/// channel minimum, the dark channel and its horizontal pass.
pub(crate) const MEASURE_BYTES_PER_PIXEL: u64 = 16 + 3 * 4;

/// Haze removal's frame-global ambient measured on a whole frame, for a run
/// that then develops in bands with the ambient given.
pub(crate) fn measure_ambient_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    scale: DetailScale,
) -> Result<DehazeAmbient, String> {
    let min_params = PassParams {
        radius: dehaze::patch_radius(scale) as u32,
        ..PassParams::plane(gpu_img.width, gpu_img.height)
    };
    measure_ambient(
        ctx,
        gpu_img,
        min_params,
        &mut DehazeTimings::default(),
        false,
    )
    .map(|(ambient, _)| ambient)
}

/// The positive branch's ambient measured on the whole frame: the dark channel
/// (channel minimum, patch minimum) sampled on the probe lattice and reduced on
/// the device to the block sums the CPU operator's estimate folds; only those
/// (4 KB for the full lattice) cross the bus. `keep_probes` also reads the
/// lattice back, for the parity diagnostics.
fn measure_ambient(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    min_params: PassParams,
    timings: &mut DehazeTimings,
    keep_probes: bool,
) -> Result<(DehazeAmbient, Vec<f32>), String> {
    let dims = (gpu_img.width, gpu_img.height);
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    let pl = plumbing::pipelines(ctx);
    let channel = plane(&ctx.device, n, "dehaze-channel-min")?;
    let dark_h = plane(&ctx.device, n, "dehaze-dark-h")?;
    let dark = plane(&ctx.device, n, "dehaze-dark")?;
    let stride = dehaze::ambient_probe_stride(n, gpu_img.width as usize);
    let probes = n.div_ceil(stride);
    let probe = plane(
        &ctx.device,
        probes * AMBIENT_PROBE_LANES,
        "dehaze-ambient-probe",
    )?;
    // Zero-initialised by wgpu: the 0.0 floor of the frame's peak.
    let peak = plane(&ctx.device, 3, "dehaze-ambient-peak")?;
    let mark_rows = u32::try_from(probes.div_ceil(PROBE_MARK_ROW))
        .map_err(|_| "dehaze probe rows exceed u32")?;
    let mut dark_steps = vec![
        make_step(
            &ctx.device,
            &pl.dehaze_channel_min,
            PassParams::plane(dims.0, dims.1),
            &[(1, &gpu_img.buf), (4, &channel), (6, &peak)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_min_h,
            min_params,
            &[(2, &channel), (4, &dark_h)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_min_v,
            min_params,
            &[(2, &dark_h), (4, &dark)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_ambient_probe,
            PassParams {
                dw: probes as u32,
                s: stride as u32,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(1, &gpu_img.buf), (2, &dark), (4, &probe)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_ambient_mark,
            PassParams {
                dw: probes as u32,
                f0: dehaze::CLIPPED_PROBE_FRACTION,
                f1: dehaze::CLIPPED_PROBE_DARK,
                ..PassParams::plane(PROBE_MARK_ROW as u32, mark_rows)
            },
            &[(4, &probe), (6, &peak)],
            (PROBE_MARK_ROW as u32, mark_rows),
        )?,
    ];
    let blocks = probes.div_ceil(dehaze::AMBIENT_SUM_BLOCK);
    let partials = plane(&ctx.device, (blocks + 1) * 4, "dehaze-ambient-partials")?;
    push_ambient_reduction(
        ctx,
        &probe,
        probes,
        &peak,
        &partials,
        blocks,
        &mut dark_steps,
    )?;
    let t = Instant::now();
    plumbing::submit_steps(ctx, &dark_steps)?;
    timings.dark_submit = t.elapsed();
    let t = Instant::now();
    let reduced = plumbing::download_plane(ctx, &partials, (blocks + 1) * 4)?;
    let dark_probes = if keep_probes {
        split_probes(&plumbing::download_plane(
            ctx,
            &probe,
            probes * AMBIENT_PROBE_LANES,
        )?)
        .1
    } else {
        Vec::new()
    };
    timings.probe_readback = t.elapsed();
    let t = Instant::now();
    let sums = reduced[..blocks * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|block| {
            (
                [block[0], block[1], block[2]],
                u64::from(block[3].to_bits()),
            )
        })
        .collect::<Vec<_>>();
    let tail = &reduced[blocks * 4..blocks * 4 + 4];
    let (a0, distance_max) =
        dehaze::ambient_from_block_sums(&sums, tail[0], [tail[1], tail[2], tail[3]]);
    timings.ambient_cpu = t.elapsed();
    Ok((DehazeAmbient { a0, distance_max }, dark_probes))
}

/// De-interleave the probe lanes into the two parallel arrays
/// [`dehaze::ambient_from_probes`] reduces.
fn split_probes(probed: &[f32]) -> (Vec<[f32; 3]>, Vec<f32>) {
    let lanes = probed.as_chunks::<AMBIENT_PROBE_LANES>().0;
    let mut rgb = Vec::with_capacity(lanes.len());
    let mut dark = Vec::with_capacity(lanes.len());
    for lane in lanes {
        rgb.push([lane[0], lane[1], lane[2]]);
        dark.push(lane[3]);
    }
    (rgb, dark)
}

/// The guided transmission on a buffer whose first pixel sits at `origin` of
/// the canvas (a multiple of the block size; `(0, 0)` for the canvas itself):
/// the blocks and the interpolation fall on the canvas's own, and the columns
/// are summed directly, so a region's guided transmission is the canvas's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_guided_cross_in(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    guide: &wgpu::Buffer,
    src: &wgpu::Buffer,
    out: &wgpu::Buffer,
    (w, h): (usize, usize),
    sigma: f32,
    origin: (u32, u32),
) -> Result<(), String> {
    let (s, radii) = guided_cross_plan(sigma, w, h);
    let dw = w.div_ceil(s);
    let dh = h.div_ceil(s);
    if radii.is_empty() {
        return Err("dehaze guided filter has no non-zero box radii".into());
    }
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dn = dw * dh;
    let small: [_; 12] = plumbing::planes(device, dn, "dehaze-guided")?;
    let down = PassParams {
        w: w as u32,
        h: h as u32,
        dw: dw as u32,
        dh: dh as u32,
        s: s as u32,
        ..PassParams::default()
    };
    let low = (dw as u32, dh as u32);
    steps.push(make_step(
        device,
        &pl.downsample_box,
        down,
        &[(2, guide), (4, &small[0])],
        low,
    )?);
    steps.push(make_step(
        device,
        &pl.downsample_box,
        down,
        &[(2, src), (4, &small[1])],
        low,
    )?);
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[0],
        &small[2],
        &small[3],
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
        &small[4],
        &small[5],
        low,
        &radii,
        true,
        plumbing::ColumnSum::Direct,
    )?;
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[1],
        &small[6],
        &small[7],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    steps.push(make_step(
        device,
        &pl.dehaze_product,
        PassParams::plane(low.0, low.1),
        &[(2, &small[0]), (3, &small[1]), (4, &small[8])],
        low,
    )?);
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[8],
        &small[9],
        &small[10],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    steps.push(make_step(
        device,
        &pl.dehaze_guided_fit,
        PassParams {
            f0: dehaze::transmission_guide_eps(),
            ..PassParams::plane(low.0, low.1)
        },
        &[
            (2, &small[3]),
            (3, &small[5]),
            (4, &small[7]),
            (5, &small[10]),
        ],
        low,
    )?);
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[7],
        &small[2],
        &small[3],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    plumbing::push_box_passes_with(
        steps,
        device,
        pl,
        &small[10],
        &small[4],
        &small[5],
        low,
        &radii,
        false,
        plumbing::ColumnSum::Direct,
    )?;
    steps.push(make_step(
        device,
        &pl.upsample_combine,
        PassParams {
            f0: origin.0 as f32,
            f1: origin.1 as f32,
            ..down
        },
        &[(2, &small[3]), (3, &small[5]), (6, guide), (4, out)],
        (w as u32, h as u32),
    )?);
    Ok(())
}
