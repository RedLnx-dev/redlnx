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
// wgpu compute port of `operators::detail::starved_chroma`, mirrored primitive
// by primitive: Cb/Cr split (the shared `nr_chroma_split`, also behind the
// CPU's `noise_reduction::rgb_to_ycbcr`) → exact gaussian chroma blur at
// sigma 3 px → soft-threshold shrink under the starvation ramp.
//
// Both frame statistics stay on the device (starved_chroma_stats.wgsl): the
// admission (starved fraction and chroma noise sigma after the colour matrix,
// and the strength they engage) and the MAD of the chroma deviation that sets
// the shrink threshold. Each median is the element the CPU's
// `select_nth_unstable` picks, via exact radix select; the per-sample
// arithmetic before it may differ by an ulp, so a sample at a population edge
// can fall on the other side. No render waits on the statistics: a refused
// frame runs the passes and writes no pixel. A whole canvas measures the
// threshold and publishes it ([`ThresholdSource::Measure`]); its regions and
// bands are given it and never probe.
//
// Working set: seven 4 B/px planes (Cb, Cr, luma, their blurs, the blur's
// ping) plus the probe lattice: 28.5 B/px on top of the 16 B/px frame.
//
// Only the last pass writes the frame, so an earlier failure leaves it intact.
//
// Parity is tolerance-based (the blur's f32 order differs), locked by
// crates/render/tests/gpu_parity/.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};

use crate::color;
use crate::operators::detail::DetailScale;
use crate::operators::detail::starved_chroma::{
    Admission, LAPLACIAN_TO_SIGMA, MAD_TO_SIGMA, MIN_STARVED_FRACTION, NOISE_FLOOR, NOISE_FULL,
    PROBE_LUMA_FLOOR, PROBE_STRIDE, Plan, RAMP_HI, RAMP_LO, SHRINK_K, SIGMA_PX,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{
    self, GpuImage, PassParams, PassStep, Plane, make_step, make_step_params, plane,
};

/// Words of the admission buffer, mirrored in starved_chroma_stats.wgsl: the
/// select slots of Cb and Cr, the probed and starved counts, the decision.
const SLOT_CB: u32 = 0;
const SLOT_CR: u32 = 4;
const STRENGTH: usize = 10;
const ENGAGED: usize = 11;
const ADMISSION_WORDS: usize = 16;
/// The threshold buffer: one select slot, then the threshold.
const THRESHOLD_WORDS: usize = 8;
/// Bins of one radix-select pass: 16 bits of an f32.
const BINS: usize = 1 << 16;
/// Row width the histogram passes lay a value array out in.
const VALUES_ROW: u32 = 1024;

struct StatsPipelines {
    admit_probe: wgpu::ComputePipeline,
    hist_hi: wgpu::ComputePipeline,
    select_hi: wgpu::ComputePipeline,
    hist_lo: wgpu::ComputePipeline,
    select_lo: wgpu::ComputePipeline,
    admit_finish: wgpu::ComputePipeline,
    mad_finish: wgpu::ComputePipeline,
}

static STATS: crate::gpu::context::DeviceCell<StatsPipelines> =
    crate::gpu::context::DeviceCell::new();

fn stats_pipelines(ctx: &GpuContext) -> &'static StatsPipelines {
    STATS.get_or_init(ctx, || {
        let device = &ctx.device;
        let module = plumbing::module(
            device,
            "starved-stats",
            include_str!("../shaders/starved_chroma_stats.wgsl"),
        );
        StatsPipelines {
            admit_probe: plumbing::pipeline(device, &module, "admit_probe"),
            hist_hi: plumbing::pipeline(device, &module, "hist_hi"),
            select_hi: plumbing::pipeline_written_workgroup(device, &module, "select_hi"),
            hist_lo: plumbing::pipeline(device, &module, "hist_lo"),
            select_lo: plumbing::pipeline_written_workgroup(device, &module, "select_lo"),
            admit_finish: plumbing::pipeline(device, &module, "admit_finish"),
            mad_finish: plumbing::pipeline(device, &module, "mad_finish"),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = stats_pipelines(ctx);
}

/// Uniform mirror of starved_chroma_stats.wgsl's Params block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct StatsParams {
    w: u32,
    h: u32,
    cols: u32,
    rows: u32,
    len: u32,
    offset: u32,
    slot: u32,
    row: u32,
    luma_r: f32,
    luma_g: f32,
    luma_b: f32,
    luma_floor: f32,
    ramp_lo: f32,
    ramp_hi: f32,
    cb_scale: f32,
    cr_scale: f32,
    laplacian_to_sigma: f32,
    noise_floor: f32,
    noise_full: f32,
    min_fraction: f32,
    mad_to_sigma: f32,
    shrink_k: f32,
    stride: u32,
    pad0: u32,
}

impl StatsParams {
    fn new() -> Self {
        Self {
            row: VALUES_ROW,
            luma_r: color::LUMA_R,
            luma_g: color::LUMA_G,
            luma_b: color::LUMA_B,
            luma_floor: PROBE_LUMA_FLOOR,
            ramp_lo: RAMP_LO,
            ramp_hi: RAMP_HI,
            // noise_reduction::rgb_to_ycbcr's scales.
            cb_scale: 2.0 * (1.0 - color::LUMA_B),
            cr_scale: 2.0 * (1.0 - color::LUMA_R),
            laplacian_to_sigma: LAPLACIAN_TO_SIGMA,
            noise_floor: NOISE_FLOOR,
            noise_full: NOISE_FULL,
            min_fraction: MIN_STARVED_FRACTION,
            mad_to_sigma: MAD_TO_SIGMA,
            shrink_k: SHRINK_K,
            stride: PROBE_STRIDE as u32,
            ..Self::default()
        }
    }
}

/// The admission a frame's probe left on the device.
#[derive(Clone, Debug)]
pub struct AdmissionStats(Arc<wgpu::Buffer>);

impl AdmissionStats {
    /// The engaged strength, read back for the CPU row, which waits on the
    /// device anyway. `None` = refused, or the readback failed.
    pub(crate) fn read_strength(&self) -> Option<f32> {
        let ctx = crate::gpu::context::current()?;
        let words = plumbing::download_plane(&ctx, &self.0, ADMISSION_WORDS)
            .map_err(|error| tracing::warn!(%error, "starved chroma admission readback failed"))
            .ok()?;
        (words[ENGAGED].to_bits() != 0).then_some(words[STRENGTH])
    }
}

/// The admission of `frame`, the frame leaving the colour matrix, submitted
/// and never waited for: the shrink reads it on the device.
pub(crate) fn admit_resident(ctx: &GpuContext, frame: &GpuImage) -> Result<AdmissionStats, String> {
    let started = Instant::now();
    let device = &ctx.device;
    let admission = Arc::new(plane(device, ADMISSION_WORDS, "starved-admission")?.into_buffer());
    // Under 3 px a side the CPU admits nothing: the zeroed buffer is a
    // strength of 0.
    if frame.width >= 3 && frame.height >= 3 {
        let cols = (frame.width - 2).div_ceil(PROBE_STRIDE as u32);
        let rows = (frame.height - 2).div_ceil(PROBE_STRIDE as u32);
        let probes = cols * rows;
        let values = plane(device, 2 * probes as usize, "starved-admission-values")?;
        let pl = stats_pipelines(ctx);
        let params = StatsParams {
            w: frame.width,
            h: frame.height,
            cols,
            rows,
            len: probes,
            ..StatsParams::new()
        };
        let mut steps = vec![make_step_params(
            device,
            &pl.admit_probe,
            &params,
            &[(1, &frame.buf), (2, &values), (3, &admission)],
            (cols, rows),
        )?];
        push_median(&mut steps, ctx, &values, (0, probes), &admission, SLOT_CB)?;
        push_median(
            &mut steps,
            ctx,
            &values,
            (probes, probes),
            &admission,
            SLOT_CR,
        )?;
        steps.push(make_step_params(
            device,
            &pl.admit_finish,
            &params,
            &[(6, &admission)],
            (1, 1),
        )?);
        plumbing::submit_steps(ctx, &steps)?;
        redlnx_common::trace_event!(
            "starved_chroma_admission",
            "probes={} record_us={}",
            probes,
            started.elapsed().as_micros()
        );
    }
    Ok(AdmissionStats(admission))
}

/// Record the exact median of the `len` values from `offset` of `values` —
/// the non-negative ones — into the select slot at word `slot` of `state`.
fn push_median(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    values: &wgpu::Buffer,
    (offset, len): (u32, u32),
    state: &wgpu::Buffer,
    slot: u32,
) -> Result<(), String> {
    let device = &ctx.device;
    let pl = stats_pipelines(ctx);
    let params = StatsParams {
        len,
        offset,
        slot,
        ..StatsParams::new()
    };
    let spread = (VALUES_ROW, len.div_ceil(VALUES_ROW).max(1));
    let one_group = (16, 16);
    let high = plane(device, BINS, "starved-bins-high")?;
    let low = plane(device, BINS, "starved-bins-low")?;
    steps.push(make_step_params(
        device,
        &pl.hist_hi,
        &params,
        &[(2, values), (4, &high)],
        spread,
    )?);
    steps.push(make_step_params(
        device,
        &pl.select_hi,
        &params,
        &[(5, &high), (6, state)],
        one_group,
    )?);
    steps.push(make_step_params(
        device,
        &pl.hist_lo,
        &params,
        &[(2, values), (4, &low), (6, state)],
        spread,
    )?);
    steps.push(make_step_params(
        device,
        &pl.select_lo,
        &params,
        &[(5, &low), (6, state)],
        one_group,
    )?);
    Ok(())
}

/// The admission buffer of a plan resolved on the host.
fn host_admission(ctx: &GpuContext, plan: &Plan) -> Result<Arc<wgpu::Buffer>, String> {
    let mut words = [0.0_f32; ADMISSION_WORDS];
    words[STRENGTH] = plan.strength();
    words[ENGAGED] = f32::from_bits(1);
    plumbing::kernel_buffer(&ctx.device, &words).map(Arc::new)
}

/// The shrink threshold a run measured, on the device.
#[derive(Clone, Debug)]
pub(crate) struct Threshold(Arc<wgpu::Buffer>);

/// Where the shrink takes its frame-global threshold.
#[derive(Clone, Debug)]
pub(crate) enum ThresholdSource {
    /// Measure it on the frame — the whole canvas — and publish it.
    Measure(ThresholdSink),
    /// A region's or a band's: the threshold its canvas measured.
    Given(Threshold),
}

/// The threshold a whole-canvas run measured, for the caller to keep.
#[derive(Clone, Debug, Default)]
pub(crate) struct ThresholdSink(Arc<Mutex<Option<Threshold>>>);

impl ThresholdSink {
    pub(crate) fn publish(&self, threshold: Threshold) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(threshold);
        }
    }

    pub(crate) fn take(&self) -> Option<Threshold> {
        self.0.lock().ok()?.take()
    }
}

/// The regional support `(halo, alignment)` of the row given its canvas's
/// threshold: the sigma-3 blurs of chroma and luma are all it reads around a
/// pixel.
pub(crate) fn region_support(scale: DetailScale) -> (u32, u32) {
    plumbing::gaussian_support(scale.px(SIGMA_PX))
}

/// Device bytes per pixel of [`measure_threshold_resident`]: the frame, Cb and
/// Cr, their blurs and the blur's ping, and the probe lattice.
pub(crate) const MEASURE_BYTES_PER_PIXEL: u64 = 16 + 5 * 4 + 1;

/// The shrink threshold measured on a whole frame, for a run that then
/// develops in bands with it given. Submitted, never waited for.
pub(crate) fn measure_threshold_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    scale: DetailScale,
) -> Result<Threshold, String> {
    let mut steps = Vec::new();
    let chroma = push_chroma(&mut steps, ctx, gpu_img, scale)?;
    let threshold = push_measure(&mut steps, ctx, gpu_img, &chroma)?;
    plumbing::submit_steps(ctx, &steps)?;
    Ok(threshold)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StarvedChromaTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub final_readback: Duration,
}

/// Uniform mirror of starved_chroma.wgsl's Params block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct StarvedParams {
    w: u32,
    h: u32,
    stride: u32,
    samples: u32,
    ramp_lo: f32,
    ramp_hi: f32,
    pad1: f32,
    pad2: f32,
    luma_r: f32,
    luma_g: f32,
    luma_b: f32,
    pad0: f32,
}

impl StarvedParams {
    fn of(gpu_img: &GpuImage) -> Self {
        let n = (gpu_img.width as usize) * (gpu_img.height as usize);
        Self {
            w: gpu_img.width,
            h: gpu_img.height,
            stride: PROBE_STRIDE as u32,
            samples: n.div_ceil(PROBE_STRIDE) as u32,
            ramp_lo: RAMP_LO,
            ramp_hi: RAMP_HI,
            luma_r: color::LUMA_R,
            luma_g: color::LUMA_G,
            luma_b: color::LUMA_B,
            ..Self::default()
        }
    }
}

/// The Cb/Cr split of a frame and its sigma-3 blurs, which the probe and the
/// shrink both read, with the blur's ping.
struct Chroma {
    cb: Plane,
    cr: Plane,
    cb_blur: Plane,
    cr_blur: Plane,
    ping: Plane,
}

fn push_chroma(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    scale: DetailScale,
) -> Result<Chroma, String> {
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);
    let n = (dims.0 as usize) * (dims.1 as usize);
    let chroma = Chroma {
        cb: plane(device, n, "starved-cb")?,
        cr: plane(device, n, "starved-cr")?,
        cb_blur: plane(device, n, "starved-cb-blur")?,
        cr_blur: plane(device, n, "starved-cr-blur")?,
        ping: plane(device, n, "starved-ping")?,
    };
    steps.push(make_step(
        device,
        &pl.nr_chroma_split,
        PassParams {
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &gpu_img.buf), (6, &chroma.cb), (7, &chroma.cr)],
        dims,
    )?);
    let sigma = scale.px(SIGMA_PX);
    plumbing::push_gaussian_blur(
        steps,
        device,
        pl,
        &chroma.cb,
        &chroma.ping,
        &chroma.cb_blur,
        dims,
        sigma,
    )?;
    plumbing::push_gaussian_blur(
        steps,
        device,
        pl,
        &chroma.cr,
        &chroma.ping,
        &chroma.cr_blur,
        dims,
        sigma,
    )?;
    Ok(chroma)
}

/// Record the probe of the chroma deviation after `steps`, and the threshold
/// its median sets, into a threshold buffer of its own.
fn push_measure(
    steps: &mut Vec<PassStep>,
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    chroma: &Chroma,
) -> Result<Threshold, String> {
    let device = &ctx.device;
    let params = StarvedParams::of(gpu_img);
    let probe = plane(device, params.samples as usize, "starved-probe")?;
    let threshold = Arc::new(plane(device, THRESHOLD_WORDS, "starved-threshold")?.into_buffer());
    steps.push(make_step_params(
        device,
        &plumbing::pipelines(ctx).starved_probe,
        &params,
        &[
            (1, &gpu_img.buf),
            (2, &chroma.cb),
            (3, &chroma.cr),
            (4, &chroma.cb_blur),
            (5, &chroma.cr_blur),
            (6, &probe),
        ],
        (gpu_img.width, gpu_img.height),
    )?);
    push_median(steps, ctx, &probe, (0, params.samples), &threshold, 0)?;
    steps.push(make_step_params(
        device,
        &stats_pipelines(ctx).mad_finish,
        &StatsParams::new(),
        &[(6, &threshold)],
        (1, 1),
    )?);
    Ok(Threshold(threshold))
}

/// Upload → admission and passes → readback on one call: the parity
/// harness's entry, the whole operator on the device as a render runs it.
/// `image` is written only after every pass and the readback succeeded.
pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    scale: DetailScale,
) -> Result<StarvedChromaTimings, String> {
    if image.pixels.is_empty() {
        return Ok(StarvedChromaTimings::default());
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    let upload = t.elapsed();
    let admission = Admission::Device(admit_resident(ctx, &gpu_img)?);
    let mut timings = apply_resident(
        ctx,
        &gpu_img,
        &admission,
        scale,
        &ThresholdSource::Measure(ThresholdSink::default()),
    )?;
    timings.upload = upload;
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    timings.final_readback = t.elapsed();
    Ok(timings)
}

/// The resident-buffer op (chaining convention): reads and writes `img.buf` in
/// place, with the strength of `admission` and the threshold taken from
/// `source`. One submission, no readback. Fills every timing except
/// upload/final_readback (the single-op wrapper owns those).
pub(crate) fn apply_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    admission: &Admission,
    scale: DetailScale,
    source: &ThresholdSource,
) -> Result<StarvedChromaTimings, String> {
    let mut timings = StarvedChromaTimings::default();
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok(timings);
    }
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);
    let admission = match admission {
        Admission::Device(stats) => Arc::clone(&stats.0),
        Admission::Host(plan) => host_admission(ctx, plan)?,
    };

    let mut steps = Vec::new();
    let chroma = push_chroma(&mut steps, ctx, gpu_img, scale)?;
    let (threshold, sink) = match source {
        ThresholdSource::Given(threshold) => (threshold.clone(), None),
        ThresholdSource::Measure(sink) => {
            (push_measure(&mut steps, ctx, gpu_img, &chroma)?, Some(sink))
        }
    };
    // The luma the local chroma mean is carried back from (chroma_luma_scale).
    let luma = plane(device, n, "starved-luma")?;
    let luma_blur = plane(device, n, "starved-luma-blur")?;
    steps.push(make_step(
        device,
        &pl.luma_from_rgba,
        PassParams {
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &gpu_img.buf), (4, &luma)],
        dims,
    )?);
    plumbing::push_gaussian_blur(
        &mut steps,
        device,
        pl,
        &luma,
        &chroma.ping,
        &luma_blur,
        dims,
        scale.px(SIGMA_PX),
    )?;
    steps.push(make_step_params(
        device,
        &pl.starved_shrink,
        &StarvedParams::of(gpu_img),
        &[
            (1, &gpu_img.buf),
            (2, &chroma.cb),
            (3, &chroma.cr),
            (4, &chroma.cb_blur),
            (5, &chroma.cr_blur),
            (7, &luma_blur),
            (8, &admission),
            (9, &threshold.0),
        ],
        dims,
    )?);
    let t = Instant::now();
    plumbing::submit_steps(ctx, &steps)?;
    timings.submit = t.elapsed();
    // Published once the frame holds the shrink it set: a failed run hands
    // nothing on.
    if let Some(sink) = sink {
        sink.publish(threshold);
    }
    Ok(timings)
}
