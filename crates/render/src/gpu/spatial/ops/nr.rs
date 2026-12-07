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
// wgpu compute port of `operators::detail::noise_reduction` (Luminance +
// Color NR), mirrored pass by pass from the CPU operator's `Plan`: the frame
// seeds the first level, then per a-trous level edge-avoiding smoothing across
// and down and shrinkage of the level's detail off the frame; levels from step
// 8 on run on the quarter grid and their cut returns to the frame bilinearly.
// Every pass is per-pixel/separable, so nothing is read back mid-op.
//
// Parity is tolerance-based (f32 order differs), locked by
// crates/render/tests/gpu_parity/. Runs only on an already-initialized
// GpuContext (context::current).

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use redlnx_common::{ColorNoiseReduction, NoiseReduction};

use crate::frame_context::FrameRegion;
use crate::operators::detail::DetailScale;
use crate::operators::detail::noise_reduction::{
    self, Level, Plan, QUARTER, SensorNoise, SensorToBuffer, quarter_dims, seed_from_iso,
};
use crate::pipeline::LinearImage;

use super::super::super::context::{self, GpuContext};
use super::super::plumbing::{
    self, GpuImage, MAX_CANCELLABLE_CHUNK_PIXELS, PassParams, PassStep, Pipelines, Plane,
    make_step, plane,
};

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static CPU_FALLBACK_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Default)]
pub struct NrTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NrCancellableStats {
    pub completed: bool,
    pub passes: usize,
    pub bands_per_pass: usize,
    pub submits: usize,
    pub polls: usize,
}

enum ResidentOutcome {
    Done(NrCancellableStats),
    SubmittedSingle(NrCancellableStats, wgpu::SubmissionIndex),
}

/// The canvas a regional run of the row is cut from, on the device or on the
/// host.
pub(crate) enum CanvasFrame {
    Device(GpuImage),
    Host(Arc<LinearImage>),
}

impl CanvasFrame {
    fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Device(frame) => (frame.width, frame.height),
            Self::Host(image) => (image.width, image.height),
        }
    }
}

impl Clone for CanvasFrame {
    fn clone(&self) -> Self {
        match self {
            Self::Device(frame) => Self::Device(frame.share()),
            Self::Host(image) => Self::Host(Arc::clone(image)),
        }
    }
}

/// Where a regional run reads its quarter grid: `region` of `frame`, the canvas
/// the run's buffer is cut from, which no row before this one changes. The grid
/// is computed around the region on the canvas, so the buffer needs only the
/// fine levels' halo ([`canvas_region_support`]) and its cut is the whole
/// frame's.
#[derive(Clone)]
pub(crate) struct CanvasSource {
    frame: CanvasFrame,
    region: FrameRegion,
}

impl CanvasSource {
    pub(crate) fn new(frame: CanvasFrame, region: FrameRegion) -> Self {
        Self { frame, region }
    }

    /// The window of the canvas the quarter grid of a `buffer`-sized run reads:
    /// the region widened by the grid's reach, its origin on the canvas grid,
    /// clamped at the canvas edge where the whole frame clamps too. `None` =
    /// the plan has no quarter level.
    fn window(&self, plan: &Plan, buffer: (u32, u32)) -> Result<Option<FrameRegion>, String> {
        let reach = plan.quarter_reach();
        if reach == 0 {
            return Ok(None);
        }
        let canvas = self.frame.dimensions();
        let region = self
            .region
            .validated(canvas)
            .ok()
            .filter(|region| region.extent() == buffer)
            .ok_or_else(|| {
                format!(
                    "NR canvas binding {:?} of {canvas:?} does not hold a {buffer:?} buffer",
                    self.region
                )
            })?;
        let x0 = region.x0.saturating_sub(reach) / QUARTER * QUARTER;
        let y0 = region.y0.saturating_sub(reach) / QUARTER * QUARTER;
        let x1 = (region.x0 + region.width)
            .saturating_add(reach)
            .min(canvas.0);
        let y1 = (region.y0 + region.height)
            .saturating_add(reach)
            .min(canvas.1);
        Ok(Some(FrameRegion::new(x0, y0, x1 - x0, y1 - y0)))
    }
}

impl std::fmt::Debug for CanvasSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CanvasSource")
            .field("canvas", &self.frame.dimensions())
            .field("device", &matches!(self.frame, CanvasFrame::Device(_)))
            .field("region", &self.region)
            .finish()
    }
}

/// Preview economic-cut entry: mirrors `nr_ported` (same ISO auto-seed, then
/// the GPU passes). `true` only when the GPU produced the result and the
/// caller skips the CPU row; on failure it logs and returns `false` with the
/// input untouched.
#[allow(clippy::too_many_arguments)] // the image, the NR sliders and the frame's camera, ISO and matrix
pub fn try_apply_preview_stage2(
    image: &mut LinearImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    make: Option<&str>,
    model: Option<&str>,
    iso: Option<u32>,
    sensor_to_buffer: Option<SensorToBuffer>,
) -> bool {
    let (luma, chroma) = seed_from_iso(luma, chroma, make, model, iso);
    let noise = SensorNoise::for_frame(make, model, iso, sensor_to_buffer);
    if noise_reduction::plan(&luma, &chroma, scale).is_none() {
        return false; // identity — the CPU operator no-ops just as fast
    }
    if image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return false;
    }
    let Some(ctx) = context::current() else {
        CPU_FALLBACK_LOGGED.get_or_init(|| {
            redlnx_common::trace_event!(
                "preview_economic_nr_cpu",
                "msg=\"preview economic NR: CPU path (GPU context not initialized)\""
            );
        });
        return false;
    };
    match apply_linear(&ctx, image, &luma, &chroma, scale, noise) {
        Ok(_) => {
            GPU_PATH_LOGGED.get_or_init(|| {
                redlnx_common::trace_event!(
                    "preview_economic_nr_gpu",
                    "backend={} adapter={}",
                    redlnx_common::trace::quoted(&ctx.backend.to_string()),
                    redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                );
            });
            true
        }
        Err(err) => {
            if GPU_ERROR_LOGGED.set(()).is_ok() {
                tracing::warn!("preview economic NR GPU failed ({err}); falling back to CPU");
            } else {
                redlnx_common::trace_event!(
                    "gpu_nr_retry_failed",
                    "msg=\"gpu NR failed again ({err}), CPU fallback\""
                );
            }
            false
        }
    }
}

/// Device peak of one resident NR pass, frame included: the frame, the four
/// RGB planes of the fine levels (the level's input, its output, the
/// across-row intermediate and the local colour), the five RGB planes of the
/// quarter grid (its local colour, the level's input, output and
/// intermediate, and the cut), and the window a host canvas uploads.
pub(crate) fn peak_bytes(
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    width: u32,
    height: u32,
    canvas: Option<&CanvasSource>,
) -> u64 {
    let pixels = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let Some(plan) = noise_reduction::plan(luma, chroma, scale) else {
        return pixels((width, height)) * 16;
    };
    let fine = pixels((width, height)) * (16 + 4 * 12);
    let grid = |(w, h): (u32, u32)| pixels(quarter_dims(w, h)) * 5 * 12;
    let window = canvas.and_then(|canvas| {
        let window = canvas.window(&plan, (width, height)).ok().flatten()?;
        Some((canvas, window))
    });
    fine + match window {
        Some((canvas, window)) => {
            let upload = match canvas.frame {
                CanvasFrame::Device(_) => 0,
                CanvasFrame::Host(_) => pixels(window.extent()) * 16,
            };
            grid(window.extent()) + upload
        }
        None if plan.quarter_levels().is_empty() => 0,
        None => grid((width, height)),
    }
}

/// Upload → NR passes → readback, on already-resolved (post-seed) params —
/// the harness/bench entry. `image` is written only by a successful readback.
pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
) -> Result<NrTimings, String> {
    let mut timings = NrTimings::default();
    if noise_reduction::plan(luma, chroma, scale).is_none() {
        return Ok(timings); // identity no-op fast path (CPU parity)
    }
    if image.pixels.is_empty() {
        return Ok(timings);
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    timings.upload = t.elapsed();
    let t = Instant::now();
    apply_resident(ctx, &gpu_img, luma, chroma, scale, noise)?;
    timings.submit = t.elapsed();
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    timings.readback = t.elapsed();
    Ok(timings)
}

/// The regional support `(halo, alignment)` of the row on a buffer that is its
/// own canvas (an export band, a mask's local edit): the reach of the fine
/// levels and of the quarter grid (`Plan::reach`), and the buffer's origin on
/// the canvas's quarter grid, which then falls on the same pixels.
pub(crate) fn region_support(
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
) -> (u32, u32) {
    noise_reduction::plan(luma, chroma, scale).map_or((0, 1), |plan| {
        let align = if plan.quarter_levels().is_empty() {
            1
        } else {
            QUARTER
        };
        (plan.reach(), align)
    })
}

/// The regional support of a run bound to its canvas ([`CanvasSource`]): the
/// fine levels' reach alone, the quarter grid being read around the region on
/// the canvas. Every pass reads its own taps only, so no alignment.
pub(crate) fn canvas_region_support(
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
) -> (u32, u32) {
    let halo = noise_reduction::plan(luma, chroma, scale).map_or(0, |plan| plan.fine_reach());
    (halo, 1)
}

/// The resident-buffer op (chaining convention): reads and writes `img.buf`
/// in place, so a chain of resident ops pays one upload and one readback.
/// Mirrors the CPU operator on already-resolved (post-seed) params.
pub fn apply_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
) -> Result<(), String> {
    apply_resident_on(ctx, gpu_img, luma, chroma, scale, noise, None)
}

/// [`apply_resident`] on a run bound to its canvas: the quarter grid is read
/// around the region there.
pub(crate) fn apply_resident_on(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
    canvas: Option<&CanvasSource>,
) -> Result<(), String> {
    apply_resident_inner(ctx, gpu_img, luma, chroma, scale, noise, canvas, None).map(|outcome| {
        match outcome {
            ResidentOutcome::Done(_) => (),
            ResidentOutcome::SubmittedSingle(_, _) => {
                unreachable!("non-cancellable NR cannot defer")
            }
        }
    })
}

#[allow(clippy::too_many_arguments)] // the frame, the NR sliders, its noise, its canvas and the probe
pub(crate) fn apply_resident_cancellable(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
    canvas: Option<&CanvasSource>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<bool, String> {
    let outcome = apply_resident_inner(
        ctx,
        gpu_img,
        luma,
        chroma,
        scale,
        noise,
        canvas,
        Some(should_abort),
    )?;
    finish_cancellable(ctx, outcome, should_abort).map(|stats| stats.completed)
}

pub fn apply_resident_cancellable_with_stats(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<NrCancellableStats, String> {
    let outcome = apply_resident_inner(
        ctx,
        gpu_img,
        luma,
        chroma,
        scale,
        noise,
        None,
        Some(should_abort),
    )?;
    finish_cancellable(ctx, outcome, should_abort)
}

fn finish_cancellable(
    ctx: &GpuContext,
    outcome: ResidentOutcome,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<NrCancellableStats, String> {
    match outcome {
        ResidentOutcome::Done(stats) => Ok(stats),
        ResidentOutcome::SubmittedSingle(mut stats, submission) => {
            crate::gpu::context::wait_for_submission(&ctx.device, submission)?;
            stats.completed = !should_abort();
            Ok(stats)
        }
    }
}

/// What every pass of one NR run shares: the pipelines, the plan and the noise
/// the details are read against.
struct Passes<'a> {
    device: &'a wgpu::Device,
    pl: &'static Pipelines,
    plan: &'a Plan,
    noise: (f32, f32),
    noise_rows: &'a wgpu::Buffer,
}

/// The quarter grid's cut on its `grid` samples, with the planes its passes
/// bind until they are submitted.
struct QuarterGrid {
    cut: Plane,
    grid: (u32, u32),
    _work: [Plane; 4],
}

impl Passes<'_> {
    /// `frame` copied into the RGB plane `to`.
    fn seed(
        &self,
        frame: &wgpu::Buffer,
        to: &wgpu::Buffer,
        dims: (u32, u32),
    ) -> Result<PassStep, String> {
        make_step(
            self.device,
            &self.pl.nr_level_seed,
            PassParams::plane(dims.0, dims.1),
            &[(1, frame), (4, to)],
            dims,
        )
    }

    /// One edge-avoiding pass of `level` on `dims` planes, `direction` 0
    /// across a row and 1 down a column, weighed in the noise frame of the
    /// local colour `frame`.
    fn smooth(
        &self,
        dims: (u32, u32),
        level: &Level,
        direction: u32,
        from: &wgpu::Buffer,
        frame: &wgpu::Buffer,
        to: &wgpu::Buffer,
    ) -> Result<PassStep, String> {
        make_step(
            self.device,
            &self.pl.nr_smooth,
            PassParams {
                s: level.step,
                dw: direction,
                f0: self.noise.0,
                f1: self.noise.1,
                f2: level.inv_chroma_range,
                f3: level.inv_luma_range,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(2, from), (4, to), (5, frame), (8, self.noise_rows)],
            dims,
        )
    }

    /// The shrinkage of `level`'s detail (`fine - coarse`) off `target`: the
    /// frame at binding 1 (`nr_shrink`) or the quarter grid's cut at binding 4
    /// (`nr_shrink_quarter`).
    fn shrink(
        &self,
        pipeline: &'static wgpu::ComputePipeline,
        dims: (u32, u32),
        level: &Level,
        target: (u32, &wgpu::Buffer),
        (fine, coarse, local): (&wgpu::Buffer, &wgpu::Buffer, &wgpu::Buffer),
    ) -> Result<PassStep, String> {
        // dw packs the two mixes as 16-bit fractions; dh and radius carry the
        // f32 bits of the shrinkage exponent and of the light colour kept.
        let fraction = |mix: f32| (mix.clamp(0.0, 1.0) * 65535.0).round() as u32;
        make_step(
            self.device,
            pipeline,
            PassParams {
                s: noise_reduction::pool_spacing(level.step),
                dw: fraction(level.luma_mix) << 16 | fraction(level.chroma_mix),
                dh: self.plan.contrast.to_bits(),
                radius: self.plan.keep_light.to_bits(),
                f0: self.noise.0,
                f1: self.noise.1,
                f2: level.inv_luma_threshold,
                f3: level.inv_chroma_threshold,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[
                target,
                (2, fine),
                (3, coarse),
                (5, local),
                (8, self.noise_rows),
            ],
            dims,
        )
    }

    /// Record the quarter grid on `window` of `source`, a frame `stride` pixels
    /// wide: the window reduced onto the grid, which is also its local colour,
    /// `seed` smoothing it, then every quarter level's smoothing and shrinkage
    /// into one cut, accumulated negative from zero.
    fn quarter(
        &self,
        steps: &mut Vec<PassStep>,
        seed: Level,
        source: &wgpu::Buffer,
        stride: u32,
        window: FrameRegion,
    ) -> Result<QuarterGrid, String> {
        let grid = quarter_dims(window.width, window.height);
        let len = 3 * grid.0 as usize * grid.1 as usize;
        let [local, mut fine, mut coarse, across, cut] =
            plumbing::planes::<5>(self.device, len, "nr-quarter")?;
        steps.push(make_step(
            self.device,
            &self.pl.nr_reduce,
            PassParams {
                dw: stride,
                dh: window.width,
                s: window.height,
                radius: window.x0,
                f0: window.y0 as f32,
                ..PassParams::plane(grid.0, grid.1)
            },
            &[(9, source), (4, &local)],
            grid,
        )?);
        steps.push(self.smooth(grid, &seed, 0, &local, &local, &across)?);
        steps.push(self.smooth(grid, &seed, 1, &across, &local, &fine)?);
        for level in self.plan.quarter_levels() {
            let level = level.on_quarter();
            steps.push(self.smooth(grid, &level, 0, &fine, &local, &across)?);
            steps.push(self.smooth(grid, &level, 1, &across, &local, &coarse)?);
            steps.push(self.shrink(
                &self.pl.nr_shrink_quarter,
                grid,
                &level,
                (4, &cut),
                (&fine, &coarse, &local),
            )?);
            std::mem::swap(&mut fine, &mut coarse);
        }
        Ok(QuarterGrid {
            cut,
            grid,
            _work: [local, fine, coarse, across],
        })
    }
}

#[allow(clippy::too_many_arguments)] // the frame, the NR sliders, its noise, its canvas and the probe
fn apply_resident_inner(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
    canvas: Option<&CanvasSource>,
    should_abort: Option<&(dyn Fn() -> bool + Sync)>,
) -> Result<ResidentOutcome, String> {
    let cancelled = || should_abort.is_some_and(|probe| probe());
    if cancelled() {
        return Ok(ResidentOutcome::Done(NrCancellableStats::default()));
    }
    let Some(plan) = noise_reduction::plan(luma, chroma, scale) else {
        return Ok(ResidentOutcome::Done(NrCancellableStats {
            completed: true,
            ..NrCancellableStats::default()
        }));
    };
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok(ResidentOutcome::Done(NrCancellableStats {
            completed: true,
            ..NrCancellableStats::default()
        }));
    }
    let device: &wgpu::Device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);
    let window = match canvas {
        Some(canvas) => canvas.window(&plan, dims)?.map(|window| (canvas, window)),
        None => None,
    };
    // Past one chunk the phases go out one by one, each pass in row chunks: one
    // submission of a 40 MP frame runs past the GPU's per-submit ceiling, and a
    // chunk schedule takes passes of one size, which the grid's are not.
    let chunked = n as u64 > MAX_CANCELLABLE_CHUNK_PIXELS;
    let never = || false;
    let probe: &(dyn Fn() -> bool + Sync) = should_abort.unwrap_or(&never);
    let mut execution = NrCancellableStats::default();
    let mut steps: Vec<PassStep> = Vec::new();

    macro_rules! flush {
        () => {
            if cancelled() {
                return Ok(ResidentOutcome::Done(execution));
            }
            if chunked {
                let pass_count = steps.len();
                let schedule =
                    plumbing::PassChunkSchedule::banded(&steps, MAX_CANCELLABLE_CHUNK_PIXELS)?;
                execution.bands_per_pass = schedule.bands_per_pass();
                let submitted = plumbing::submit_chunks_cancellable(ctx, &schedule, probe)?;
                execution.passes += pass_count;
                execution.submits += submitted.submitted;
                if should_abort.is_some() {
                    execution.polls += submitted.submitted;
                }
                steps.clear();
                if !submitted.completed {
                    return Ok(ResidentOutcome::Done(execution));
                }
            }
        };
    }

    // The level's input, its output, the across-row intermediate and the
    // local colour the noise frame is read from, RGB.
    let mut fine = plane(device, 3 * n, "nr-level-fine")?;
    let mut coarse = plane(device, 3 * n, "nr-level-coarse")?;
    let across = plane(device, 3 * n, "nr-level-across")?;
    let local = plane(device, 3 * n, "nr-local-colour")?;
    let noise = plan.pixel_noise(noise);
    let noise_rows = plumbing::kernel_buffer(device, noise.rows().as_flattened())?;
    let passes = Passes {
        device,
        pl,
        plan: &plan,
        noise: (noise.a, noise.b),
        noise_rows: &noise_rows,
    };
    steps.push(passes.seed(&gpu_img.buf, &fine, dims)?);
    // The local colour: the frame, blurred at the plan's steps. The plain blur
    // has no noise frame to read: its source stands in.
    let mut source = &fine;
    for &step in &plan.local_colour_steps {
        let blur = Level::blur(step);
        steps.push(passes.smooth(dims, &blur, 0, source, source, &across)?);
        steps.push(passes.smooth(dims, &blur, 1, &across, &across, &local)?);
        source = &local;
    }
    if plan.local_colour_steps.is_empty() {
        steps.push(passes.seed(&gpu_img.buf, &local, dims)?);
    }
    flush!();
    // The quarter grid reads the frame before any level is taken off it: the
    // run's own frame, or the window of its canvas around the region. `offset`
    // = the frame's origin in that window.
    let mut uploaded: Option<GpuImage> = None;
    let mut quarter = None;
    if let Some(seed) = plan.quarter_seed() {
        let (grid, offset) = match window {
            None => (
                passes.quarter(
                    &mut steps,
                    seed,
                    &gpu_img.buf,
                    dims.0,
                    FrameRegion::full(dims),
                )?,
                (0, 0),
            ),
            Some((canvas, window)) => {
                let grid = match &canvas.frame {
                    CanvasFrame::Device(frame) => {
                        passes.quarter(&mut steps, seed, &frame.buf, frame.width, window)?
                    }
                    CanvasFrame::Host(image) => {
                        let cut = crate::pipeline::region_image(image, window);
                        let frame = uploaded.insert(GpuImage::upload(ctx, &cut)?);
                        let whole = FrameRegion::full(window.extent());
                        passes.quarter(&mut steps, seed, &frame.buf, window.width, whole)?
                    }
                };
                let offset = (canvas.region.x0 - window.x0, canvas.region.y0 - window.y0);
                (grid, offset)
            }
        };
        flush!();
        quarter = Some((grid, offset));
    }
    for level in plan.fine_levels() {
        steps.push(passes.smooth(dims, level, 0, &fine, &local, &across)?);
        steps.push(passes.smooth(dims, level, 1, &across, &local, &coarse)?);
        steps.push(passes.shrink(
            &pl.nr_shrink,
            dims,
            level,
            (1, &gpu_img.buf),
            (&fine, &coarse, &local),
        )?);
        flush!();
        std::mem::swap(&mut fine, &mut coarse);
    }
    if let Some((grid, offset)) = &quarter {
        steps.push(make_step(
            device,
            &pl.nr_add_quarter,
            PassParams {
                dw: grid.grid.0,
                dh: grid.grid.1,
                s: offset.0,
                radius: offset.1,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(1, &gpu_img.buf), (3, &grid.cut)],
            dims,
        )?);
        flush!();
    }

    if chunked {
        execution.completed = true;
        return Ok(ResidentOutcome::Done(execution));
    }
    let pass_count = steps.len();
    match should_abort {
        Some(abort) => {
            if abort() {
                return Ok(ResidentOutcome::Done(NrCancellableStats {
                    passes: pass_count,
                    ..NrCancellableStats::default()
                }));
            }
            let submission = plumbing::submit_steps_tracked(ctx, &steps)?;
            Ok(ResidentOutcome::SubmittedSingle(
                NrCancellableStats {
                    completed: false,
                    passes: pass_count,
                    bands_per_pass: 1,
                    submits: 1,
                    polls: 1,
                },
                submission,
            ))
        }
        None => {
            plumbing::submit_steps(ctx, &steps)?;
            Ok(ResidentOutcome::Done(NrCancellableStats {
                completed: true,
                passes: pass_count,
                bands_per_pass: 1,
                submits: 1,
                polls: 0,
            }))
        }
    }
}
