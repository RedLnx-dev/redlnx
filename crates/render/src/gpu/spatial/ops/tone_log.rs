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
// GPU arm of the scene-referred tone-log operator. The device reproduces the
// CPU EIGF and applies its CPU-derived gain LUT. The frame-top histogram is
// counted on the device and only its 1024 bins cross the bus; the host
// resolves the anchor quantile from them with the CPU operator's resolver.
// The same resident EV plane can produce CAM/ODT chroma scales; no frame or
// plane leaves the resident run.

use std::time::{Duration, Instant};

use bytemuck::cast_slice;
use redlnx_common::DevelopSettings;
use wgpu::util::BufferInitDescriptor;

use crate::color;
use crate::filters;
use crate::operators::basic::local_laplacian;
use crate::operators::colour::chroma_lever::ChromaScaleParams;
use crate::operators::colour::tone_log::{
    self, ANCHOR_HIST_BINS, EIGF_DIAMETER_FRAC, EIGF_FEATHERING, LEVER_EPS, MAX_EV, MIN_EV,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, plane, planes};
use super::chroma_scale;

#[derive(Clone, Copy, Debug)]
pub struct ToneLogParams {
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub exposure_ev: f32,
}

impl ToneLogParams {
    pub fn from_adjustments(adj: &DevelopSettings) -> Self {
        Self {
            highlights: adj.highlights as f32 / 100.0,
            shadows: adj.shadows as f32 / 100.0,
            whites: crate::pipeline::scene_whites(adj),
            blacks: adj.blacks as f32 / 100.0,
            exposure_ev: adj.exposure,
        }
    }

    fn clamped(self) -> Self {
        Self {
            highlights: self.highlights.clamp(-1.0, 1.0),
            shadows: self.shadows.clamp(-1.0, 1.0),
            whites: self.whites.clamp(-1.0, 1.0),
            blacks: self.blacks.clamp(-1.0, 1.0),
            exposure_ev: self.exposure_ev,
        }
    }

    fn is_active(self) -> bool {
        self.highlights.abs() >= LEVER_EPS
            || self.shadows.abs() >= LEVER_EPS
            || self.whites.abs() >= LEVER_EPS
            || self.blacks.abs() >= LEVER_EPS
    }

    /// Whether the Highlights-minus band and tail ride in the tone pyramid.
    /// Whites and Highlights plus stay per pixel: measured at ±100 on a truss
    /// against the sky, their lift varies by at most 0.07 stop with distance
    /// from the bars, and the pyramid did not reduce that.
    fn highlights_in_pyramid(self) -> bool {
        self.highlights < -LEVER_EPS
    }

    /// Whether the Shadows band (either sign) rides in the tone pyramid.
    fn shadows_in_pyramid(self) -> bool {
        self.shadows.abs() >= LEVER_EPS
    }

    /// Whether the tone pyramid runs.
    fn pyramid_engages(self) -> bool {
        self.highlights_in_pyramid() || self.shadows_in_pyramid()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    params: ToneLogParams,
}

impl Payload {
    pub(crate) fn params(self) -> ToneLogParams {
        self.params
    }
}

pub(crate) fn resolve(params: ToneLogParams) -> Option<Payload> {
    let params = params.clamped();
    params.is_active().then_some(Payload { params })
}

#[derive(Clone, Debug, Default)]
pub struct ToneLogTimings {
    pub eigf_submit: Duration,
    pub ev_readback: Duration,
    pub reduction_cpu: Duration,
    pub gain_submit: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct ToneLogDebug {
    pub ev_map: Vec<f32>,
    pub anchor: f32,
    pub timings: ToneLogTimings,
}

/// The full-canvas ToneLog/chroma analysis handed to a regional device run
/// already sliced to the buffer it applies to. `ev_map` covers the frame
/// exactly; `anchor` is the frame-global one. Nothing here is re-derived from
/// the region: the EIGF and the anchor belong to the canvas.
#[derive(Clone, Debug)]
pub struct ResolvedAnalysis {
    /// `None` = the band levers are neutral and no EV plane exists.
    pub ev_map: Option<ResolvedPlane>,
    pub anchor: f32,
    /// The chroma scale plane of the same region, already resolved on the full
    /// canvas; `None` = the lever is neutral.
    pub chroma_scales: Option<ResolvedPlane>,
    /// The canvas statistics; `None` = the region measures its own.
    pub stats: Option<FrameStats>,
    /// The canvas's coarse tone output, placed on this frame; `None` = the
    /// region builds the whole tone pyramid itself.
    pub coarse: Option<CoarseTone>,
    /// The tone pyramid's input over the canvas, placed on this frame: the
    /// pyramid reads it beyond the frame's edges; `None` = the edges clamp.
    pub context: Option<CanvasPlane>,
}

/// One analysis plane of a regional run: host values sliced by the caller and
/// uploaded here, or a device plane the caller already cut on the device.
#[derive(Clone, Debug)]
pub enum ResolvedPlane {
    Host(Vec<f32>),
    Device { buffer: wgpu::Buffer, len: usize },
}

impl ResolvedPlane {
    fn len(&self) -> usize {
        match self {
            Self::Host(values) => values.len(),
            Self::Device { len, .. } => *len,
        }
    }

    fn storage(&self, ctx: &GpuContext, label: &str) -> Result<wgpu::Buffer, String> {
        match self {
            Self::Host(values) => plumbing::create_buffer_init_checked(
                &ctx.device,
                &BufferInitDescriptor {
                    label: Some(label),
                    contents: cast_slice(values),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ),
            Self::Device { buffer, .. } => Ok(buffer.clone()),
        }
    }
}

/// A device plane over a canvas, or over the lower-tier reference of a canvas
/// never developed whole, placed on the frame a regional run applies to.
#[derive(Clone, Debug)]
pub struct CanvasPlane {
    pub buffer: wgpu::Buffer,
    pub extent: (u32, u32),
    /// The frame coordinate of the plane's first sample, and the frame pixels
    /// between two samples.
    pub origin: (f32, f32),
    pub step: (f32, f32),
}

impl CanvasPlane {
    /// The same plane placed on a frame whose first pixel sits at `at` of
    /// this one's.
    pub fn shifted(&self, at: (u32, u32)) -> Self {
        Self {
            origin: (self.origin.0 - at.0 as f32, self.origin.1 - at.1 as f32),
            ..self.clone()
        }
    }

    /// The plane coordinates of a grid whose first sample sits at frame
    /// coordinate `start`, `spacing` frame pixels apart: (u0, v0, du, dv).
    fn sampling(&self, start: (f32, f32), spacing: f32) -> [f32; 4] {
        [
            (start.0 - self.origin.0) / self.step.0,
            (start.1 - self.origin.1) / self.step.1,
            spacing / self.step.0,
            spacing / self.step.1,
        ]
    }
}

/// The coarse output of the tone pyramid of a canvas: the pyramid collapsed
/// down to the level under which a region or an export band builds `levels`
/// levels itself. The coarse levels see the whole canvas, so a region and a
/// band keep its large-scale tone whatever their extent, and on the canvas's
/// grid the region's result is the crop of the full frame's.
#[derive(Clone, Debug)]
pub struct CoarseTone {
    pub plane: CanvasPlane,
    pub levels: usize,
}

impl CoarseTone {
    /// [`CanvasPlane::shifted`].
    pub fn shifted(&self, at: (u32, u32)) -> Self {
        Self {
            plane: self.plane.shifted(at),
            levels: self.levels,
        }
    }
}

/// Device bytes per pixel of [`analyse_resident`]: the frame, the EV map and
/// its EIGF passes, the chroma plane (the ToneLog row measured at most 13 B/px
/// over its frame, RTX 4070 / Vulkan).
pub(crate) const ANALYSE_BYTES_PER_PIXEL: u64 = 16 + 4 * 4;

/// Device bytes per frame pixel of the tone pyramid on top of the analysis:
/// its input plane (kept as the regions' context), then the input and remapped
/// pyramids, 4/3 of a plane each over a frame its padding grows by up to 44%,
/// and the output pyramid from `FINE_LEVELS` up, 1/48 of such a plane.
pub(crate) const PYRAMID_BYTES_PER_PIXEL: u64 = 4 + 2 * 8 + 1;

/// [`ANALYSE_BYTES_PER_PIXEL`], with the tone pyramid when it runs.
pub(crate) fn analyse_bytes_per_pixel(params: ToneLogParams) -> u64 {
    ANALYSE_BYTES_PER_PIXEL
        + if params.clamped().pyramid_engages() {
            PYRAMID_BYTES_PER_PIXEL
        } else {
            0
        }
}

/// The full-canvas analysis kept on the device: the EV and chroma planes stay
/// resident, only the frame anchor is on the host.
pub(crate) struct ResidentAnalysis {
    pub ev: Option<wgpu::Buffer>,
    pub anchor: f32,
    pub chroma: Option<wgpu::Buffer>,
    pub stats: Option<FrameStats>,
    /// In canvas coordinates.
    pub coarse: Option<CoarseTone>,
    pub context: Option<CanvasPlane>,
}

pub(crate) struct ResidentOutput {
    pub debug: ToneLogDebug,
    pub chroma_scales: Option<wgpu::Buffer>,
    /// The resident EV plane, for a consumer that asks for it explicitly.
    pub ev: Option<wgpu::Buffer>,
}

struct Pipelines {
    luma: wgpu::ComputePipeline,
    eigf_to_ev: wgpu::ComputePipeline,
    eigf_to_ev_mapped: wgpu::ComputePipeline,
    apply_gain: wgpu::ComputePipeline,
    tail_input: wgpu::ComputePipeline,
    log_luma: wgpu::ComputePipeline,
    colour_excess: wgpu::ComputePipeline,
    ev_histogram: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

/// WGSL receives exactly the rounded coefficients used by the CPU. All other
/// bands reach the device through the CPU-baked gain LUT.
pub(crate) fn common_shader_source() -> String {
    let row = redlnx_common::tonal::BANDS_F32[0][1];
    let values = row.map(|value| format!("{value:?}")).join(", ");
    format!(
        "const H_MINUS_BAND: array<f32, 8> = array<f32, 8>({values});\n{}",
        include_str!("../shaders/tone_log_common.wgsl")
    )
}

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-tone-log",
            &[
                &common_shader_source(),
                include_str!("../shaders/tone_log.wgsl"),
            ]
            .concat(),
        );
        let histogram = plumbing::module(
            &ctx.device,
            "redlnx-gpu-tone-log-histogram",
            include_str!("../shaders/tone_log_histogram.wgsl"),
        );
        Pipelines {
            luma: plumbing::pipeline(&ctx.device, &module, "tone_luma"),
            eigf_to_ev: plumbing::pipeline(&ctx.device, &module, "eigf_to_ev"),
            eigf_to_ev_mapped: plumbing::pipeline(&ctx.device, &module, "eigf_to_ev_mapped"),
            apply_gain: plumbing::pipeline(&ctx.device, &module, "apply_gain"),
            tail_input: plumbing::pipeline(&ctx.device, &module, "tail_input"),
            log_luma: plumbing::pipeline(&ctx.device, &module, "log_luma"),
            colour_excess: plumbing::pipeline(&ctx.device, &module, "colour_excess"),
            ev_histogram: plumbing::pipeline_written_workgroup(
                &ctx.device,
                &histogram,
                "ev_histogram",
            ),
        }
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

/// The step counting a device histogram of `n` values of `values` into
/// `counts`: `bins` bins over `[min, max)`, clamped at both ends.
fn histogram_step(
    ctx: &GpuContext,
    values: &wgpu::Buffer,
    counts: &wgpu::Buffer,
    n: usize,
    (bins, min, max): (usize, f32, f32),
) -> Result<PassStep, String> {
    let count = u32::try_from(n).map_err(|_| format!("tone-log plane too large: {n}"))?;
    let groups = n
        .div_ceil(HISTOGRAM_GROUP * HISTOGRAM_VALUES_PER_THREAD)
        .clamp(1, 65_535);
    plumbing::make_step_groups(
        &ctx.device,
        &pipelines(ctx).ev_histogram,
        PassParams {
            w: count,
            dw: bins as u32,
            f0: min,
            f1: bins as f32 / (max - min),
            ..PassParams::default()
        },
        &[(1, values), (2, counts)],
        (count, 1),
        (groups as u32, 1),
        1,
    )
}

/// The tone-log anchor of the resident EV plane: its frame-top histogram is
/// counted on the device, only the bins are read back, and the host resolves
/// the quantile with the CPU operator's own resolver — the same bins, clamp
/// and tie rule, so the anchor is the one the full EV readback gave.
fn anchor_on_device(ctx: &GpuContext, ev: &wgpu::Buffer, n: usize) -> Result<f32, String> {
    if n == 0 {
        return Ok(0.0);
    }
    let counts = plane(&ctx.device, ANCHOR_HIST_BINS, "redlnx-tone-log-histogram")?;
    let step = histogram_step(ctx, ev, &counts, n, (ANCHOR_HIST_BINS, MIN_EV, MAX_EV))?;
    plumbing::submit_steps(ctx, &[step])?;
    let histogram = plumbing::download_u32(ctx, &counts, ANCHOR_HIST_BINS)?;
    Ok(tone_log::anchor_shift_from_histogram(&histogram, n))
}

/// The tone pyramid's remap (`ll_tail_curve`): detail within this many stops
/// of a pivot keeps slope 1. Measured with the reach and knee below on six
/// fire scenes against the reference renders: pull error 1.50 stops rms,
/// texture error 0.27; 1 stop gave 1.43 / 0.32 and flattened skin and hair.
const PYRAMID_SIGMA_STOPS: f32 = 1.5;

/// The pyramid's reach, a share of the canvas's long edge.
const PYRAMID_RADIUS_FRAC: f32 = 0.1;

/// The Highlights-minus tail's knee above the frame median, in stops: past
/// it the remap pulls |Highlights| stops per stop.
const TAIL_KNEE_STOPS: f32 = 2.0;

/// The knee never sits under about 2% grey once exposed: on a frame
/// that is nearly all black the median lies in the toe, and a knee a few
/// stops above it would pull the whole picture.
const TAIL_KNEE_FLOOR_EV: f32 = -5.5;

/// The pivots run from `PIVOT_BELOW_KEY` stops under the frame median
/// (`SHADOW_PIVOT_DEPTH` when the Shadows band rides in the remap) to
/// `PIVOT_ABOVE_KNEE` stops above the knee, `PIVOT_STEP` apart, at most
/// `MAX_PIVOTS`. They must cover every level the curve moves: under the first
/// pivot a pixel is an edge to it and follows the curve's slope, so a band
/// acting below the pivots flattens the texture there.
const PIVOT_BELOW_KEY: f32 = 1.0;
const SHADOW_PIVOT_DEPTH: f32 = 6.0;
const PIVOT_ABOVE_KNEE: f32 = 6.0;
const PIVOT_STEP: f32 = 1.0;
const MAX_PIVOTS: usize = 16;

/// The levels a region or an export band builds itself under the canvas's
/// coarse tone output, and the pixels beyond its edges they read, from the
/// canvas: the reduce, expand and collapse taps of three levels reach under
/// 32 pixels.
const FINE_LEVELS: usize = 3;
const FINE_REACH: u32 = 48;

/// The finest-level pixels one submission of the pyramid may carry, pivot by
/// pivot: one pivot at 40 MP.
const PYRAMID_PIXELS_PER_SUBMIT: usize = 16 << 20;

fn pivots(key: f32, knee: f32, deep: bool) -> Vec<f32> {
    let below = if deep {
        SHADOW_PIVOT_DEPTH
    } else {
        PIVOT_BELOW_KEY
    };
    let (first, last) = (key - below, knee + PIVOT_ABOVE_KNEE);
    let count = (((last - first) / PIVOT_STEP).ceil() as usize + 1).clamp(3, MAX_PIVOTS);
    let spacing = (last - first) / (count - 1) as f32;
    (0..count).map(|i| first + spacing * i as f32).collect()
}

/// The level sizes of a tone pyramid and where the frame's first pixel sits
/// in its finest level.
struct LevelPlan {
    widths: Vec<u32>,
    heights: Vec<u32>,
    origin: (u32, u32),
}

impl LevelPlan {
    fn dims(&self, level: usize) -> (u32, u32) {
        (self.widths[level], self.heights[level])
    }

    fn len(&self, level: usize) -> usize {
        self.widths[level] as usize * self.heights[level] as usize
    }

    fn last(&self) -> usize {
        self.widths.len() - 1
    }

    /// The whole pyramid of a frame `long_edge` pixels on the long side of
    /// its canvas: the local-laplacian plan, padded by its support on every
    /// side. `None` = too small for a level.
    fn whole(width: u32, height: u32, long_edge: f32) -> Result<Option<Self>, String> {
        let params = local_laplacian::LocalContrastParams {
            max_radius: (PYRAMID_RADIUS_FRAC * long_edge).max(2.0) as usize,
            ..Default::default()
        };
        let plan = local_laplacian::resolve_plan(width as usize, height as usize, params)
            .map_err(|error| error.to_string())?;
        Ok(plan.map(|plan| {
            let support = plan.max_support as u32;
            Self {
                widths: plan.widths.iter().map(|&w| w as u32).collect(),
                heights: plan.heights.iter().map(|&h| h as u32).collect(),
                origin: (support, support),
            }
        }))
    }

    /// The fine levels of a frame under `coarse`, shifted so that their
    /// coarsest level falls on the coarse plane's grid where the plane has
    /// the frame's scale.
    fn fine(width: u32, height: u32, coarse: &CoarseTone) -> Self {
        let block = 1_i64 << coarse.levels;
        let shift = |origin: f32| FINE_REACH + ((-origin).round() as i64).rem_euclid(block) as u32;
        let origin = (shift(coarse.plane.origin.0), shift(coarse.plane.origin.1));
        let sizes = |extent: u32, start: u32| {
            let mut size = start + extent + FINE_REACH;
            (0..=coarse.levels)
                .map(|_| {
                    let level = size;
                    size = (size - 1) / 2 + 1;
                    level
                })
                .collect()
        };
        Self {
            widths: sizes(width, origin.0),
            heights: sizes(height, origin.1),
            origin,
        }
    }
}

/// The remap of the tone pyramid: the band table over the EV window with the
/// exposure that maps a level onto it, the tail's knee and pull per stop, and
/// the pivots.
struct Remap {
    band: Option<(wgpu::Buffer, u32)>,
    exposure: f32,
    knee: f32,
    slope: f32,
    pivots: Vec<f32>,
}

impl Remap {
    fn new(
        ctx: &GpuContext,
        params: ToneLogParams,
        band: Option<&[f32]>,
        key: f32,
    ) -> Result<Self, String> {
        let band = band
            .map(|table| {
                plumbing::create_buffer_init_checked(
                    &ctx.device,
                    &BufferInitDescriptor {
                        label: Some("tone-pyramid-band"),
                        contents: cast_slice(table),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                )
                .map(|buffer| (buffer, table.len() as u32))
            })
            .transpose()?;
        let knee = (key + TAIL_KNEE_STOPS).max(TAIL_KNEE_FLOOR_EV - params.exposure_ev);
        let slope = if params.highlights_in_pyramid() {
            -params.highlights
        } else {
            0.0
        };
        Ok(Self {
            band,
            exposure: params.exposure_ev,
            knee,
            slope,
            pivots: pivots(key, knee, params.shadows_in_pyramid()),
        })
    }
}

/// The tone pyramid of a frame's `input` (a `width`×`height` log2 luma
/// plane): the Highlights-minus and Shadows bands and the Highlights-minus
/// tail remap it per pivot (Paris et al. 2011, the fast variant of Aubry et
/// al. 2014, on the clarity arm's pyramid): a region moves while detail within
/// `PYRAMID_SIGMA_STOPS` keeps slope 1, and a strong edge follows the curve on
/// both sides. Applied per pixel on the EIGF map instead, a band pulls a bright
/// strand more than the gap beside it and leaves dark rings around lights.
///
/// Pivots are summed one at a time into one output pyramid, so the device
/// holds the input, one remapped and the output pyramid; a submission carries
/// at most `PYRAMID_PIXELS_PER_SUBMIT` finest-level pixels per pivot.
/// `canvas.coarse` = the coarse output the fine levels complete; without it
/// the residual is summed too. Beyond the frame's edges the finest level reads
/// `canvas.context`, else clamps. Collapses down to `stop`, the level returned.
fn run_pyramid(
    ctx: &GpuContext,
    input: &wgpu::Buffer,
    (width, height): (u32, u32),
    plan: &LevelPlan,
    remap: &Remap,
    canvas: CanvasTone,
    stop: usize,
) -> Result<plumbing::Plane, String> {
    let seed = canvas.coarse;
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let last = plan.last();
    let levels = |first: usize, label| {
        (first..=last)
            .map(|level| plane(device, plan.len(level), label))
            .collect::<Result<Vec<_>, _>>()
    };
    let input_pyramid = levels(0, "tone-pyramid-input")?;
    let remapped = levels(0, "tone-pyramid-remap")?;
    // The collapse to `stop` reads the output levels from `stop` up and each
    // accumulation writes its own level only, so the levels under `stop` are
    // neither made nor summed: `output[level - stop]` holds `level`.
    let mut output = levels(stop, "tone-pyramid-output")?;
    let reduce = |steps: &mut Vec<PassStep>, pyramid: &[plumbing::Plane]| {
        for level in 1..=last {
            let (previous, current) = (plan.dims(level - 1), plan.dims(level));
            steps.push(make_step(
                device,
                &pl.downsample_box,
                PassParams {
                    w: previous.0,
                    h: previous.1,
                    dw: current.0,
                    dh: current.1,
                    ..PassParams::default()
                },
                &[(2, &pyramid[level - 1]), (4, &pyramid[level])],
                current,
            )?);
        }
        Ok::<_, String>(())
    };
    let pad = PassParams {
        w: width,
        h: height,
        dw: plan.widths[0],
        dh: plan.heights[0],
        s: plan.origin.0,
        radius: plan.origin.1,
        ..PassParams::default()
    };
    let mut steps = vec![match canvas.context {
        Some(context) => {
            let [f0, f1, f2, f3] = context.sampling((0.0, 0.0), 1.0);
            make_step(
                device,
                &pl.ll_pad_context,
                PassParams {
                    pad0: context.extent.0,
                    pad1: context.extent.1,
                    f0,
                    f1,
                    f2,
                    f3,
                    ..pad
                },
                &[(2, input), (3, &context.buffer), (4, &input_pyramid[0])],
                plan.dims(0),
            )?
        }
        None => make_step(
            device,
            &pl.ll_pad_plane,
            pad,
            &[(2, input), (4, &input_pyramid[0])],
            plan.dims(0),
        )?,
    }];
    reduce(&mut steps, &input_pyramid)?;
    plumbing::submit_steps(ctx, &steps)?;
    steps.clear();

    let dummy = plane(device, 1, "tone-pyramid-unused")?;
    let (band, band_len) = remap
        .band
        .as_ref()
        .map_or((&*dummy, 0), |(table, len)| (table, *len));
    let spacing = remap.pivots[1] - remap.pivots[0];
    let open = remap.pivots.len() - 1;
    let per_submit = (PYRAMID_PIXELS_PER_SUBMIT / plan.len(0).max(1)).max(1);
    for (index, &pivot) in remap.pivots.iter().enumerate() {
        let ends = u32::from(index == 0) | (u32::from(index == open) << 1);
        steps.push(make_step(
            device,
            &pl.ll_tail_curve,
            PassParams {
                w: plan.widths[0],
                h: plan.heights[0],
                dw: band_len,
                s: remap.exposure.to_bits(),
                f0: pivot,
                f1: PYRAMID_SIGMA_STOPS,
                f2: remap.knee,
                f3: remap.slope,
                ..PassParams::default()
            },
            &[(2, &input_pyramid[0]), (3, band), (4, &remapped[0])],
            plan.dims(0),
        )?);
        reduce(&mut steps, &remapped)?;
        let summed = if seed.is_some() { last } else { last + 1 };
        for level in stop..summed {
            let dims = plan.dims(level);
            let residual = level == last;
            steps.push(make_step(
                device,
                &pl.ll_accumulate,
                PassParams {
                    w: dims.0,
                    h: dims.1,
                    dh: u32::from(residual),
                    radius: ends,
                    f0: pivot,
                    f1: spacing,
                    ..PassParams::default()
                },
                &[
                    (2, &input_pyramid[level]),
                    (3, &remapped[level]),
                    (4, &output[level - stop]),
                    (6, &remapped[(level + 1).min(last)]),
                ],
                dims,
            )?);
        }
        if (index + 1) % per_submit == 0 || index == open {
            plumbing::submit_steps(ctx, &steps)?;
            steps.clear();
        }
    }

    if let Some(coarse) = seed {
        let dims = plan.dims(last);
        let start = (-(plan.origin.0 as f32), -(plan.origin.1 as f32));
        let [f0, f1, f2, f3] = coarse.plane.sampling(start, (1_u32 << last) as f32);
        steps.push(make_step(
            device,
            &pl.ll_seed,
            PassParams {
                w: dims.0,
                h: dims.1,
                dw: coarse.plane.extent.0,
                dh: coarse.plane.extent.1,
                f0,
                f1,
                f2,
                f3,
                ..PassParams::default()
            },
            &[(2, &coarse.plane.buffer), (4, &output[last - stop])],
            dims,
        )?);
    }
    for level in (stop..last).rev() {
        let dims = plan.dims(level);
        steps.push(make_step(
            device,
            &pl.ll_collapse,
            PassParams::plane(dims.0, dims.1),
            &[(2, &output[level + 1 - stop]), (4, &output[level - stop])],
            dims,
        )?);
    }
    plumbing::submit_steps(ctx, &steps)?;
    Ok(output.swap_remove(0))
}

/// What the tone pyramid of one frame reads: its EV plane and per-pixel LUT
/// (the gain of its input), the bands it carries, the canvas statistics.
struct PyramidInputs<'a> {
    ev: &'a wgpu::Buffer,
    gain_lut: &'a wgpu::Buffer,
    lut_len: usize,
    band: Option<&'a [f32]>,
    params: ToneLogParams,
    stats: FrameStats,
}

/// The extent of the pyramid a frame runs: its own output (`long_edge` = its
/// canvas's long side in its pixels), or the fine levels under `coarse`.
enum Extent<'a> {
    Frame { long_edge: f32 },
    Fine(&'a CoarseTone),
}

/// What a regional frame's pyramid reads from its canvas.
#[derive(Clone, Copy, Default)]
struct CanvasTone<'a> {
    coarse: Option<&'a CoarseTone>,
    context: Option<&'a CanvasPlane>,
}

/// The tone pyramid's input plane and its collapsed output on `plan`.
struct PyramidRun {
    input: plumbing::Plane,
    output: plumbing::Plane,
    plan: LevelPlan,
}

impl PyramidRun {
    /// The `apply_gain` parameters reading the output at the frame's pixels.
    fn gain_params(&self) -> (u32, u32) {
        let row = self.plan.widths[0];
        (self.plan.origin.1 * row + self.plan.origin.0, row)
    }
}

/// The tone pyramid's input plane of `frame`: log2 luma after the per-pixel
/// gain, plus the colour excess.
fn pyramid_input(
    ctx: &GpuContext,
    frame: &GpuImage,
    inputs: &PyramidInputs,
) -> Result<plumbing::Plane, String> {
    let (width, height) = (frame.width, frame.height);
    let input = plane(
        &ctx.device,
        (width as usize) * (height as usize),
        "tone-pyramid-frame-input",
    )?;
    plumbing::submit_steps(
        ctx,
        &[make_step(
            &ctx.device,
            &pipelines(ctx).tail_input,
            PassParams {
                dw: inputs.lut_len as u32,
                f0: inputs.stats.excess,
                f1: inputs.params.exposure_ev,
                ..PassParams::plane(width, height)
            },
            &[
                (1, &frame.buf),
                (2, inputs.ev),
                (5, &input),
                (6, inputs.gain_lut),
            ],
            (width, height),
        )?],
    )?;
    Ok(input)
}

/// The whole pyramid of a `width`×`height` input collapsed to `stop`, as a
/// coarse tone in the input's coordinates. `None` = too small for a level.
fn whole_coarse(
    ctx: &GpuContext,
    input: &wgpu::Buffer,
    (width, height): (u32, u32),
    long_edge: f32,
    remap: &Remap,
    stop: usize,
) -> Result<Option<CoarseTone>, String> {
    let Some(plan) = LevelPlan::whole(width, height, long_edge)? else {
        return Ok(None);
    };
    let stop = stop.min(plan.last());
    let output = run_pyramid(
        ctx,
        input,
        (width, height),
        &plan,
        remap,
        CanvasTone::default(),
        stop,
    )?;
    let spacing = (1_u32 << stop) as f32;
    Ok(Some(CoarseTone {
        plane: CanvasPlane {
            buffer: output.into_buffer(),
            extent: plan.dims(stop),
            origin: (-(plan.origin.0 as f32), -(plan.origin.1 as f32)),
            step: (spacing, spacing),
        },
        levels: stop,
    }))
}

/// The tone pyramid of `frame`, `None` when it does not engage or the frame
/// is too small for a level. `context` = the canvas's pyramid input around a
/// regional frame.
fn tone_pyramid(
    ctx: &GpuContext,
    frame: &GpuImage,
    inputs: &PyramidInputs,
    extent: Extent,
    context: Option<&CanvasPlane>,
) -> Result<Option<PyramidRun>, String> {
    if !inputs.params.pyramid_engages() {
        return Ok(None);
    }
    let dims = (frame.width, frame.height);
    let input = pyramid_input(ctx, frame, inputs)?;
    let remap = Remap::new(ctx, inputs.params, inputs.band, inputs.stats.key)?;
    let (plan, coarse) = match extent {
        Extent::Frame { long_edge } => match LevelPlan::whole(dims.0, dims.1, long_edge)? {
            Some(plan) => (plan, None),
            None => return Ok(None),
        },
        Extent::Fine(coarse) => (LevelPlan::fine(dims.0, dims.1, coarse), Some(coarse)),
    };
    let output = run_pyramid(
        ctx,
        &input,
        dims,
        &plan,
        &remap,
        CanvasTone { coarse, context },
        0,
    )?;
    Ok(Some(PyramidRun {
        input,
        output,
        plan,
    }))
}

/// The coarse tone of an analysed canvas and its pyramid input, for the
/// regions and bands of it; `None` when the pyramid does not engage. A canvas
/// up to the coarse size collapses its own pyramid to the `FINE_LEVELS` its
/// regions build, so a region's result is the crop of the canvas's.
fn canvas_tone(
    ctx: &GpuContext,
    frame: &GpuImage,
    inputs: &PyramidInputs,
) -> Result<Option<(CoarseTone, CanvasPlane)>, String> {
    if !inputs.params.pyramid_engages() {
        return Ok(None);
    }
    let dims = (frame.width, frame.height);
    let input = pyramid_input(ctx, frame, inputs)?;
    let remap = Remap::new(ctx, inputs.params, inputs.band, inputs.stats.key)?;
    let long_edge = dims.0.max(dims.1) as f32;
    let coarse = whole_coarse(ctx, &input, dims, long_edge, &remap, FINE_LEVELS)?;
    Ok(coarse.map(|coarse| {
        let context = CanvasPlane {
            buffer: input.into_buffer(),
            extent: dims,
            origin: (0.0, 0.0),
            step: (1.0, 1.0),
        };
        (coarse, context)
    }))
}

/// The per-pixel gain LUT and, when the pyramid carries them, the
/// Highlights-minus and Shadows bands alone, made monotone in output (a
/// running maximum of EV plus the bands' stops) so the remap cannot reverse
/// tone order. `pyramid` = the frame runs the tone pyramid, with the canvas
/// statistics its Shadows-minus band follows.
fn split_gain_luts(
    payload: Payload,
    anchor: f32,
    pyramid: Option<FrameStats>,
) -> (Vec<f32>, Option<Vec<f32>>) {
    let p = payload.params;
    let Some(stats) = pyramid.filter(|_| p.pyramid_engages()) else {
        return (gain_lut(payload, anchor), None);
    };
    let (h_pixel, h_band) = if p.highlights_in_pyramid() {
        (0.0, p.highlights)
    } else {
        (p.highlights, 0.0)
    };
    let (s_pixel, s_band) = if p.shadows_in_pyramid() {
        (0.0, p.shadows)
    } else {
        (p.shadows, 0.0)
    };
    let pixel = pixel_gain_luts(h_pixel, s_pixel, p.whites, p.blacks, anchor);
    let mut band = tone_log::base_gain_lut(h_band, s_band.max(0.0), 0.0, 0.0, anchor);
    if s_band < 0.0 {
        let key_band = stats.key + p.exposure_ev + anchor;
        let minus = tone_log::shadows_minus_lut(s_band, anchor, key_band);
        for (gain, minus) in band.iter_mut().zip(minus) {
            *gain *= minus;
        }
    }
    monotone_in_output(&mut band);
    (pixel, Some(band))
}

/// A gain table over the EV window made monotone in output (a running maximum
/// of EV plus its stops), so it cannot reverse the tone order of two pixels.
fn monotone_in_output(table: &mut [f32]) {
    let span = tone_log::MAX_EV - tone_log::MIN_EV;
    let n = (table.len() - 1) as f32;
    let mut floor = f32::NEG_INFINITY;
    for (i, gain) in table.iter_mut().enumerate() {
        let ev = tone_log::MIN_EV + span * i as f32 / n;
        let out = (ev + gain.max(1e-9).log2()).max(floor);
        floor = out;
        *gain = (out - ev).exp2();
    }
}

/// The per-pixel gain tables, one after the other: the per-pixel levers but
/// Blacks plus, read on the EIGF map (`band_gain`), then Blacks plus, read on
/// each pixel's luma once the other tone gains are in (`blacks_gain`), so it
/// stays out of the tone pyramid's input. Inside it, Blacks raises the levels
/// the Shadows band reads and widens the pyramid's rim beside a lit subject
/// (measured on a reference frame, Highlights -100, Shadows +100, Blacks +100: the
/// background rose 1.81 stops next to the subject and 2.28 away, vs 1.21 /
/// 1.44 without Blacks).
fn pixel_gain_luts(
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    anchor: f32,
) -> Vec<f32> {
    let mut tables = tone_log::base_gain_lut(highlights, shadows, whites, blacks.min(0.0), anchor);
    let mut own = tone_log::base_gain_lut(0.0, 0.0, 0.0, blacks.max(0.0), anchor);
    monotone_in_output(&mut own);
    tables.extend(own);
    tables
}

/// Whether a frame of this extent can carry the tone pyramid (a level of the
/// plan exists); the canvas's long edge sets the reach.
fn pyramid_fits(width: u32, height: u32, long_edge: f32) -> Result<bool, String> {
    LevelPlan::whole(width, height, long_edge).map(|plan| plan.is_some())
}

const KEY_MIN_EV: f32 = -24.0;
const KEY_MAX_EV: f32 = 8.0;
/// At most the histogram shader's workgroup `MAX_BINS` (1024): past it the
/// shader clamps every bin into the last one.
const KEY_BINS: usize = 1024;

/// The canvas statistics of the tone pyramid and the Blacks-minus black
/// point. Measured on the whole canvas and carried by its analysis, so a
/// zoomed region or an export band applies the full frame's values.
#[derive(Clone, Copy, Debug)]
pub struct FrameStats {
    /// Median log2 luma.
    pub key: f32,
    /// The black-point quantile of log2 luma.
    pub low: f32,
    /// The canvas long edge in the analysed frame's pixels: the scale of the
    /// pyramid's reach.
    pub long_edge: f32,
    /// Median colour excess (log2 of the top channel over luma): the frame's
    /// light colour, which the pyramid's input does not count as brightness.
    pub excess: f32,
}

/// The colour excess histogram's range, in stops.
const EXCESS_MAX: f32 = 8.0;

/// The quantile `q` of a histogram of `n` values with `bins` bins over
/// `[min, max)`.
fn histogram_quantile(histogram: &[u32], n: usize, q: f64, (min, max): (f32, f32)) -> f32 {
    let bins = histogram.len();
    let target = ((n as f64) * q).ceil().max(1.0) as u64;
    let mut seen = 0_u64;
    let bin = histogram
        .iter()
        .position(|&count| {
            seen += u64::from(count);
            seen >= target
        })
        .unwrap_or(bins / 2);
    min + (bin as f32 + 0.5) * (max - min) / bins as f32
}

/// The statistics of `frame`: device histograms of its log2 luma and colour
/// excess, whose 1024 bins each are the only values read back.
fn frame_stats(ctx: &GpuContext, frame: &GpuImage) -> Result<FrameStats, String> {
    let device = &ctx.device;
    let dims = (frame.width, frame.height);
    let n = (frame.width as usize) * (frame.height as usize);
    let log = plane(device, n, "tone-stats-log-luma")?;
    let excess = plane(device, n, "tone-stats-excess")?;
    let counts = plane(device, KEY_BINS, "tone-stats-histogram")?;
    let excess_counts = plane(device, KEY_BINS, "tone-stats-excess-histogram")?;
    let steps = [
        make_step(
            device,
            &pipelines(ctx).log_luma,
            PassParams::plane(dims.0, dims.1),
            &[(1, &frame.buf), (5, &log)],
            dims,
        )?,
        make_step(
            device,
            &pipelines(ctx).colour_excess,
            PassParams::plane(dims.0, dims.1),
            &[(1, &frame.buf), (5, &excess)],
            dims,
        )?,
        histogram_step(ctx, &log, &counts, n, (KEY_BINS, KEY_MIN_EV, KEY_MAX_EV))?,
        histogram_step(ctx, &excess, &excess_counts, n, (KEY_BINS, 0.0, EXCESS_MAX))?,
    ];
    plumbing::submit_steps(ctx, &steps)?;
    let histogram = plumbing::download_u32(ctx, &counts, KEY_BINS)?;
    let excess_histogram = plumbing::download_u32(ctx, &excess_counts, KEY_BINS)?;
    let luma = |q: f64| histogram_quantile(&histogram, n, q, (KEY_MIN_EV, KEY_MAX_EV));
    Ok(FrameStats {
        key: luma(0.5),
        low: luma(tone_log::BLACK_POINT_QUANTILE),
        long_edge: frame.width.max(frame.height) as f32,
        excess: histogram_quantile(&excess_histogram, n, 0.5, (0.0, EXCESS_MAX)),
    })
}

/// The statistics the row reads, `None` when neither the pyramid nor the
/// Blacks-minus black point engages. `given` = the canvas statistics of a
/// region or band: nothing is measured on `frame`.
fn stats_for(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &ToneLogParams,
    given: Option<FrameStats>,
) -> Result<Option<FrameStats>, String> {
    if !params.pyramid_engages() && params.blacks >= -LEVER_EPS {
        return Ok(None);
    }
    match given {
        Some(stats) => Ok(Some(stats)),
        None => frame_stats(ctx, frame).map(Some),
    }
}

/// Threads per histogram workgroup (the shader's `GROUP`) and the EV values
/// each thread folds into the workgroup's bins before they are merged.
const HISTOGRAM_GROUP: usize = 256;
const HISTOGRAM_VALUES_PER_THREAD: usize = 64;
fn gain_lut(params: Payload, anchor: f32) -> Vec<f32> {
    pixel_gain_luts(
        params.params.highlights,
        params.params.shadows,
        params.params.whites,
        params.params.blacks,
        anchor,
    )
}

fn gain_buffer(ctx: &GpuContext, gains: &[f32]) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("redlnx-tone-log-gain-lut"),
            contents: cast_slice(gains),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

/// The final pass of the row: the per-pixel LUT, the pyramid's gain when it
/// ran, the Blacks-minus black point.
fn gain_step(
    ctx: &GpuContext,
    frame: &GpuImage,
    ev: &wgpu::Buffer,
    (gains, lut_len): (&wgpu::Buffer, usize),
    pyramid: Option<&PyramidRun>,
    params: ToneLogParams,
    stats: Option<FrameStats>,
) -> Result<PassStep, String> {
    let (offset, row) = pyramid.map_or((0, 0), PyramidRun::gain_params);
    let low = stats.map_or(0.0, |stats| stats.low);
    let blacks = params.blacks;
    // The EV plane stands in for the pyramid's planes when it did not run.
    let (input, output) = pyramid.map_or((ev, ev), |run| (&*run.input, &*run.output));
    let pulls = params.highlights_in_pyramid() || params.shadows <= -LEVER_EPS;
    let lifts = params.shadows >= LEVER_EPS;
    let mode = match (pyramid.is_some(), pulls, lifts) {
        (false, _, _) => 0,
        (true, true, false) => 2,
        (true, false, true) => 3,
        (true, _, _) => 1,
    };
    make_step(
        &ctx.device,
        &pipelines(ctx).apply_gain,
        PassParams {
            dw: lut_len as u32,
            dh: mode,
            s: offset,
            radius: row,
            pad0: blacks.to_bits(),
            pad1: tone_log::black_level(blacks, low).to_bits(),
            f1: params.exposure_ev,
            ..PassParams::plane(frame.width, frame.height)
        },
        &[
            (1, &frame.buf),
            (2, ev),
            (3, input),
            (4, output),
            (6, gains),
        ],
        (frame.width, frame.height),
    )
}

/// The EIGF→EV production shared by every consumer of the EV plane: luma,
/// downsample, box filter, edge-aware feather to EV. Device-only — the plane
/// never touches the host; callers decide what consumes it (tonal gain, chroma
/// map) and whether a readback is needed at all.
pub(crate) fn submit_ev_passes(
    ctx: &GpuContext,
    frame: &GpuImage,
    exposure_ev: f32,
) -> Result<(wgpu::Buffer, Duration), String> {
    submit_ev_passes_with_grid(ctx, frame, exposure_ev).map(|(ev, _, elapsed)| (ev, elapsed))
}

/// The subsampled EIGF statistics of one frame: the box-filtered luma mean and
/// mean of squares on its `factor`-subsampled grid.
pub(crate) struct EigfGrid {
    mean: wgpu::Buffer,
    correlation: wgpu::Buffer,
    extent: (u32, u32),
    factor: u32,
}

impl EigfGrid {
    pub(crate) fn bytes(&self) -> usize {
        (self.mean.size() + self.correlation.size()) as usize
    }
}

/// The EIGF sigma of a frame `long` pixels on its long side, and the
/// subsampling factor of its statistics grid.
fn eigf_scale(long: u32) -> (f32, u32) {
    let sigma = ((EIGF_DIAMETER_FRAC * long as f32 - 1.0) / 2.0).max(1.0);
    (sigma, (sigma.round() as u32).clamp(1, 4))
}

/// The subsample factor of the statistics grid of a `width`×`height` frame.
fn grid_factor(width: u32, height: u32) -> u32 {
    let (_, factor) = eigf_scale(width.max(height));
    factor.min(width).min(height).max(1)
}

/// Device bytes of one plane of the subsampled grid of a `width`×`height`
/// frame.
fn grid_plane_bytes(width: u32, height: u32) -> u64 {
    let factor = grid_factor(width, height);
    4 * u64::from(width.div_ceil(factor)) * u64::from(height.div_ceil(factor))
}

/// Device bytes of [`submit_ev_passes_with_grid`] on a `width`×`height`
/// frame: its luma and EV planes and the five planes of its subsampled grid.
pub(crate) fn ev_pass_bytes(width: u32, height: u32) -> u64 {
    8 * u64::from(width) * u64::from(height) + 5 * grid_plane_bytes(width, height)
}

/// Device bytes of the [`EigfGrid`] a whole `width`×`height` frame keeps:
/// its mean and mean of squares.
pub(crate) fn ev_grid_bytes(width: u32, height: u32) -> u64 {
    2 * grid_plane_bytes(width, height)
}

/// Whether the grid a whole `width`×`height` frame keeps maps onto its own
/// regions bit for bit ([`submit_mapped_ev`]): a power-of-two factor places
/// every sample of the region exactly where the frame's own fit reads it.
pub(crate) fn maps_own_grid_exactly(width: u32, height: u32) -> bool {
    grid_factor(width, height).is_power_of_two()
}

/// [`submit_ev_passes`] keeping the subsampled statistics the EV fit read.
pub(crate) fn submit_ev_passes_with_grid(
    ctx: &GpuContext,
    frame: &GpuImage,
    exposure_ev: f32,
) -> Result<(wgpu::Buffer, EigfGrid, Duration), String> {
    let (_, factor) = eigf_scale(frame.width.max(frame.height));
    submit_ev_passes_on_grid(ctx, frame, exposure_ev, factor)
}

/// [`submit_ev_passes_with_grid`] of a lower-resolution `reference` whose grid
/// a region of `canvas` maps: subsampled so that a grid cell spans as many
/// canvas pixels as the canvas's own grid cell. The mean of squares then holds
/// the luma variance down to the canvas grid's scale; the reference's own,
/// coarser grid drops the variance between the two cells, and a region with
/// fine high-contrast texture (sky through foliage, small lights) maps a
/// flatter EV plane than its canvas has.
fn submit_reference_ev_passes(
    ctx: &GpuContext,
    reference: &GpuImage,
    canvas: (u32, u32),
    exposure_ev: f32,
) -> Result<(wgpu::Buffer, EigfGrid, Duration), String> {
    let canvas_long = canvas.0.max(canvas.1).max(1);
    let (_, canvas_factor) = eigf_scale(canvas_long);
    let reference_long = reference.width.max(reference.height);
    let factor = ((canvas_factor * reference_long) as f32 / canvas_long as f32).round() as u32;
    submit_ev_passes_on_grid(ctx, reference, exposure_ev, factor.clamp(1, canvas_factor))
}

fn submit_ev_passes_on_grid(
    ctx: &GpuContext,
    frame: &GpuImage,
    exposure_ev: f32,
    factor: u32,
) -> Result<(wgpu::Buffer, EigfGrid, Duration), String> {
    let width = frame.width as usize;
    let height = frame.height as usize;
    let n = width * height;
    let (sigma, _) = eigf_scale(frame.width.max(frame.height));
    let factor = (factor as usize).min(width).min(height).max(1);
    let down_width = width.div_ceil(factor);
    let down_height = height.div_ceil(factor);
    let radii: Vec<usize> =
        filters::compute_box_radii_for_sigma((sigma / factor as f32).max(0.5), 3)
            .into_iter()
            .filter(|&radius| radius > 0)
            .collect();
    if radii.is_empty() {
        return Err("tone-log EIGF resolved no active box radius".to_owned());
    }

    let device = &ctx.device;
    let shared = plumbing::pipelines(ctx);
    let own = pipelines(ctx);
    let luma = plane(device, n, "redlnx-tone-log-luma")?;
    let ev = plane(device, n, "redlnx-tone-log-ev")?;
    let small: [wgpu::Buffer; 5] =
        planes(device, down_width * down_height, "redlnx-tone-log-eigf")?
            .map(plumbing::Plane::into_buffer);
    let full = (frame.width, frame.height);
    let low = (down_width as u32, down_height as u32);
    let down = PassParams {
        w: frame.width,
        h: frame.height,
        dw: low.0,
        dh: low.1,
        s: factor as u32,
        ..PassParams::default()
    };
    let mut steps = vec![
        make_step(
            device,
            &own.luma,
            PassParams {
                f0: color::LUMA_R,
                f1: color::LUMA_G,
                f2: color::LUMA_B,
                ..PassParams::plane(full.0, full.1)
            },
            &[(1, &frame.buf), (5, &luma)],
            full,
        )?,
        make_step(
            device,
            &shared.downsample_box,
            down,
            &[(2, &luma), (4, &small[0])],
            low,
        )?,
    ];
    plumbing::push_box_passes(
        &mut steps, device, shared, &small[0], &small[1], &small[2], low, &radii, false,
    )?;
    plumbing::push_box_passes(
        &mut steps, device, shared, &small[0], &small[3], &small[4], low, &radii, true,
    )?;
    steps.push(make_step(
        device,
        &own.eigf_to_ev,
        PassParams {
            f0: exposure_ev,
            f1: EIGF_FEATHERING,
            f2: MIN_EV,
            f3: MAX_EV,
            ..down
        },
        &[(2, &luma), (3, &small[2]), (4, &small[4]), (5, &ev)],
        full,
    )?);
    let started = Instant::now();
    plumbing::submit_steps(ctx, &steps)?;
    let [_, _, mean, _, correlation] = small;
    Ok((
        ev.into_buffer(),
        EigfGrid {
            mean,
            correlation,
            extent: low,
            factor: factor as u32,
        },
        started.elapsed(),
    ))
}

/// Where a regional frame sits on its canvas, and the extent of the
/// lower-resolution reference of the same canvas and edit its analysis is
/// measured on.
#[derive(Clone, Copy, Debug)]
pub struct ReferencePlacement {
    pub canvas: (u32, u32),
    pub origin: (u32, u32),
    pub reference: (u32, u32),
}

/// The EV plane of a regional `frame` whose canvas was never developed whole:
/// the EIGF mean and variance come from `grid`, measured on the reference, and
/// only the per-pixel fit reads the region's own luma. The physical EIGF scale
/// is the same on both (its sigma is a fraction of the frame's long side).
pub(crate) fn submit_mapped_ev(
    ctx: &GpuContext,
    frame: &GpuImage,
    grid: &EigfGrid,
    placement: ReferencePlacement,
    exposure_ev: f32,
) -> Result<wgpu::Buffer, String> {
    let device = &ctx.device;
    let own = pipelines(ctx);
    let n = (frame.width as usize) * (frame.height as usize);
    let full = (frame.width, frame.height);
    let luma = plane(device, n, "redlnx-tone-log-region-luma")?;
    let ev = plane(device, n, "redlnx-tone-log-region-ev")?;
    let scale =
        |reference: u32, canvas: u32| reference as f32 / (canvas as f32 * grid.factor as f32);
    let steps = [
        make_step(
            device,
            &own.luma,
            PassParams {
                f0: color::LUMA_R,
                f1: color::LUMA_G,
                f2: color::LUMA_B,
                ..PassParams::plane(full.0, full.1)
            },
            &[(1, &frame.buf), (5, &luma)],
            full,
        )?,
        make_step(
            device,
            &own.eigf_to_ev_mapped,
            PassParams {
                w: full.0,
                h: full.1,
                dw: grid.extent.0,
                dh: grid.extent.1,
                pad0: placement.origin.0,
                pad1: placement.origin.1,
                f0: exposure_ev,
                f1: EIGF_FEATHERING,
                f2: scale(placement.reference.0, placement.canvas.0),
                f3: scale(placement.reference.1, placement.canvas.1),
                ..PassParams::default()
            },
            &[
                (2, &luma),
                (3, &grid.mean),
                (4, &grid.correlation),
                (5, &ev),
            ],
            full,
        )?,
    ];
    plumbing::submit_steps(ctx, &steps)?;
    Ok(ev.into_buffer())
}

/// The chroma-map-only shape of the ToneLog row: the EV plane feeds the chroma
/// pass on the device, no tonal gain is applied and nothing reads back. The
/// planner reaches for it when the four levers are neutral but the scene-chroma
/// lever engages.
pub(crate) fn chroma_map_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: ChromaScaleParams,
) -> Result<Option<wgpu::Buffer>, String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(None);
    }
    // The chroma-contrast axis is pointwise in M: when it is the only live
    // control the EV plane is not an input, and EIGF must not be paid for.
    let ev = params
        .zone_active()
        .then(|| submit_ev_passes(ctx, frame, params.exposure_ev))
        .transpose()?
        .map(|(ev, _)| ev);
    chroma_scale::generate_if_active(
        ctx,
        ev.as_ref(),
        &frame.buf,
        frame.width,
        frame.height,
        params,
    )
}

/// The lever-free half of the row's analysis of one frame: the EIGF EV plane
/// at an exposure, its anchor and the frame statistics. A display run on an
/// unchanged tonescale checkpoint reuses it while the levers move, saving the
/// EIGF passes and three synchronous readbacks per drag.
#[derive(Debug)]
pub struct FrameAnalysis {
    ev: wgpu::Buffer,
    anchor: f32,
    stats: FrameStats,
    exposure_ev: f32,
}

impl FrameAnalysis {
    /// The exposure the EV plane was measured at.
    pub fn exposure_ev(&self) -> f32 {
        self.exposure_ev
    }
}

/// [`FrameAnalysis`] of `frame` at `exposure_ev`.
pub(crate) fn analyse_frame(
    ctx: &GpuContext,
    frame: &GpuImage,
    exposure_ev: f32,
) -> Result<FrameAnalysis, String> {
    let n = (frame.width as usize) * (frame.height as usize);
    let (ev, _) = submit_ev_passes(ctx, frame, exposure_ev)?;
    let anchor = anchor_on_device(ctx, &ev, n)?;
    Ok(FrameAnalysis {
        ev,
        anchor,
        stats: frame_stats(ctx, frame)?,
        exposure_ev,
    })
}

/// `analysed` = the frame's [`FrameAnalysis`] when the caller holds one for
/// this frame; measured here otherwise.
pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
    chroma_params: Option<ChromaScaleParams>,
    analysed: Option<&FrameAnalysis>,
) -> Result<ResidentOutput, String> {
    let width = frame.width as usize;
    let height = frame.height as usize;
    let n = width * height;
    if n == 0 {
        return Ok(ResidentOutput {
            debug: ToneLogDebug::default(),
            chroma_scales: None,
            ev: None,
        });
    }

    let mut timings = ToneLogTimings::default();
    let analysed = analysed.filter(|analysis| analysis.exposure_ev == payload.params.exposure_ev);
    let (ev, anchor, stats) = match analysed {
        Some(analysis) => (
            analysis.ev.clone(),
            analysis.anchor,
            stats_for(ctx, frame, &payload.params, Some(analysis.stats))?,
        ),
        None => {
            let (ev, eigf_submit) = submit_ev_passes(ctx, frame, payload.params.exposure_ev)?;
            timings.eigf_submit = eigf_submit;
            let started = Instant::now();
            let anchor = anchor_on_device(ctx, &ev, n)?;
            timings.ev_readback = started.elapsed();
            let stats = stats_for(ctx, frame, &payload.params, None)?;
            (ev, anchor, stats)
        }
    };
    let long_edge = frame.width.max(frame.height) as f32;
    let started = Instant::now();
    let (gains, band) = split_gain_luts(
        payload,
        anchor,
        stats.filter(|_| pyramid_fits(frame.width, frame.height, long_edge).unwrap_or(false)),
    );
    timings.reduction_cpu = started.elapsed();
    let gain_lut = gain_buffer(ctx, &gains)?;
    let pyramid = match stats {
        Some(stats) => tone_pyramid(
            ctx,
            frame,
            &PyramidInputs {
                ev: &ev,
                gain_lut: &gain_lut,
                lut_len: gains.len(),
                band: band.as_deref(),
                params: payload.params,
                stats,
            },
            Extent::Frame { long_edge },
            None,
        )?,
        None => None,
    };
    let gain_step = gain_step(
        ctx,
        frame,
        &ev,
        (&gain_lut, gains.len()),
        pyramid.as_ref(),
        payload.params,
        stats,
    )?;
    // Generated before the gain submit, which writes `frame.buf`: the
    // chroma-contrast axis classifies each pixel by its pre-gain M, as the CPU
    // reads it at `chroma_lever::scale_map`.
    let chroma_scales = chroma_params
        .map(|params| {
            chroma_scale::generate_if_active(
                ctx,
                Some(&ev),
                &frame.buf,
                frame.width,
                frame.height,
                params,
            )
        })
        .transpose()?
        .flatten();
    let started = Instant::now();
    plumbing::submit_steps(ctx, &[gain_step])?;
    timings.gain_submit = started.elapsed();
    Ok(ResidentOutput {
        debug: ToneLogDebug {
            ev_map: Vec::new(),
            anchor,
            timings,
        },
        chroma_scales,
        ev: Some(ev),
    })
}

/// The analysis half of [`apply_resident`] / [`chroma_map_resident`] on a
/// full canvas, keeping the planes (EV, anchor, pre-gain chroma, tone pyramid
/// collapsed to its coarse levels plus its input) so a region or band applies
/// exactly what the full-frame run applies. The frame is not written and no
/// plane leaves the device. A neutral row returns no plane.
pub(crate) fn analyse_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: ToneLogParams,
    chroma_params: ChromaScaleParams,
) -> Result<ResidentAnalysis, String> {
    let n = (frame.width as usize) * (frame.height as usize);
    let _run = crate::gpu::memory::RunScope::enter(ctx, frame.width, frame.height);
    match resolve(params) {
        Some(payload) if n > 0 => {
            let (ev, _) = submit_ev_passes(ctx, frame, payload.params.exposure_ev)?;
            let anchor = anchor_on_device(ctx, &ev, n)?;
            let chroma = chroma_scale::generate_if_active(
                ctx,
                Some(&ev),
                &frame.buf,
                frame.width,
                frame.height,
                chroma_params,
            )?;
            let stats = stats_for(ctx, frame, &payload.params, None)?;
            let (coarse, context) = match analysed_tone(ctx, frame, &ev, payload, anchor, stats)? {
                Some(ToneSource::Canvas(coarse, context)) => (Some(coarse), Some(context)),
                _ => (None, None),
            };
            Ok(ResidentAnalysis {
                ev: Some(ev),
                anchor,
                chroma,
                stats,
                coarse,
                context,
            })
        }
        _ => Ok(ResidentAnalysis {
            ev: None,
            anchor: 0.0,
            chroma: chroma_map_resident(ctx, frame, chroma_params)?,
            stats: None,
            coarse: None,
            context: None,
        }),
    }
}

/// What an analysed frame hands its regions for the tone pyramid.
enum ToneSource {
    /// The canvas's coarse tone and pyramid input.
    Canvas(CoarseTone, CanvasPlane),
    /// The reference's, in the reference's coordinates.
    Reference(CoarseTone, CanvasPlane),
}

/// The coarse tone and pyramid input of an analysed frame, `None` when the
/// pyramid does not engage. `reference` = the frame is a lower-tier reference
/// of the canvas: its whole pyramid stands in for the canvas's reduced copy,
/// collapsed to its finest level.
fn analysed_tone(
    ctx: &GpuContext,
    frame: &GpuImage,
    ev: &wgpu::Buffer,
    payload: Payload,
    anchor: f32,
    stats: Option<FrameStats>,
) -> Result<Option<ToneSource>, String> {
    let Some(stats) = stats.filter(|_| payload.params.pyramid_engages()) else {
        return Ok(None);
    };
    let (gains, band) = split_gain_luts(payload, anchor, Some(stats));
    let gain_lut = gain_buffer(ctx, &gains)?;
    let inputs = PyramidInputs {
        ev,
        gain_lut: &gain_lut,
        lut_len: gains.len(),
        band: band.as_deref(),
        params: payload.params,
        stats,
    };
    Ok(canvas_tone(ctx, frame, &inputs)?
        .map(|(coarse, context)| ToneSource::Canvas(coarse, context)))
}

/// [`analysed_tone`] of a reference: its whole pyramid collapsed to its finest
/// level (it is the canvas's coarse copy), with its input.
fn reference_tone(
    ctx: &GpuContext,
    reference: &GpuImage,
    ev: &wgpu::Buffer,
    payload: Payload,
    anchor: f32,
    stats: Option<FrameStats>,
) -> Result<Option<ToneSource>, String> {
    let Some(stats) = stats.filter(|_| payload.params.pyramid_engages()) else {
        return Ok(None);
    };
    let (gains, band) = split_gain_luts(payload, anchor, Some(stats));
    let gain_lut = gain_buffer(ctx, &gains)?;
    let inputs = PyramidInputs {
        ev,
        gain_lut: &gain_lut,
        lut_len: gains.len(),
        band: band.as_deref(),
        params: payload.params,
        stats,
    };
    let dims = (reference.width, reference.height);
    let input = pyramid_input(ctx, reference, &inputs)?;
    let remap = Remap::new(ctx, payload.params, inputs.band, stats.key)?;
    let long_edge = dims.0.max(dims.1) as f32;
    let coarse = whole_coarse(ctx, &input, dims, long_edge, &remap, 0)?;
    Ok(coarse.map(|coarse| {
        let context = CanvasPlane {
            buffer: input.into_buffer(),
            extent: dims,
            origin: (0.0, 0.0),
            step: (1.0, 1.0),
        };
        ToneSource::Reference(coarse, context)
    }))
}

/// A plane over the reference placed on a region of the canvas: a reference
/// pixel r lies at canvas (r + 0.5)·scale - 0.5.
fn placed_on_region(
    plane: CanvasPlane,
    reference: (u32, u32),
    placement: ReferencePlacement,
) -> CanvasPlane {
    let scale = (
        placement.canvas.0 as f32 / reference.0 as f32,
        placement.canvas.1 as f32 / reference.1 as f32,
    );
    CanvasPlane {
        origin: (
            (plane.origin.0 + 0.5) * scale.0 - 0.5 - placement.origin.0 as f32,
            (plane.origin.1 + 0.5) * scale.1 - 0.5 - placement.origin.1 as f32,
        ),
        step: (plane.step.0 * scale.0, plane.step.1 * scale.1),
        ..plane
    }
}

/// [`analyse_resident`] for a regional `frame` of a canvas that was never
/// developed whole: EIGF statistics, anchor, coarse tone and pyramid input
/// are measured on `reference` (the same edit's canvas at a lower tier) and
/// mapped onto the region by `placement`; the region builds the finer levels.
/// An approximation for a zoom refine; full frame and export resolve their own.
pub(crate) fn analyse_resident_from_reference(
    ctx: &GpuContext,
    frame: &GpuImage,
    reference: &GpuImage,
    placement: ReferencePlacement,
    params: ToneLogParams,
    chroma_params: ChromaScaleParams,
) -> Result<ResidentAnalysis, String> {
    let n = (frame.width as usize) * (frame.height as usize);
    if n == 0 || reference.width == 0 || reference.height == 0 {
        return Err("tone-log reference analysis on an empty frame".to_owned());
    }
    if (reference.width, reference.height) != placement.reference {
        return Err("tone-log reference extent does not match its placement".to_owned());
    }
    let _run = crate::gpu::memory::RunScope::enter(ctx, frame.width, frame.height);
    let tone = resolve(params);
    let exposure_ev = match tone {
        Some(payload) => Some(payload.params.exposure_ev),
        None => chroma_params
            .zone_active()
            .then_some(chroma_params.exposure_ev),
    };
    let (mut stats, mut coarse, mut context) = (None, None, None);
    let (ev, anchor) = match exposure_ev {
        Some(exposure_ev) => {
            let (reference_ev, grid, _) =
                submit_reference_ev_passes(ctx, reference, placement.canvas, exposure_ev)?;
            let anchor = match tone {
                Some(payload) => {
                    let anchor = anchor_on_device(
                        ctx,
                        &reference_ev,
                        (reference.width as usize) * (reference.height as usize),
                    )?;
                    stats = stats_for(ctx, reference, &payload.params, None)?;
                    if let Some(ToneSource::Reference(tone, input)) =
                        reference_tone(ctx, reference, &reference_ev, payload, anchor, stats)?
                    {
                        let extent = (reference.width, reference.height);
                        let plane = placed_on_region(tone.plane, extent, placement);
                        let levels =
                            (plane.step.0.max(plane.step.1).log2().round() as usize).max(1);
                        coarse = Some(CoarseTone { plane, levels });
                        context = Some(placed_on_region(input, extent, placement));
                    }
                    anchor
                }
                None => 0.0,
            };
            (
                Some(submit_mapped_ev(ctx, frame, &grid, placement, exposure_ev)?),
                anchor,
            )
        }
        None => (None, 0.0),
    };
    let chroma = chroma_scale::generate_if_active(
        ctx,
        ev.as_ref(),
        &frame.buf,
        frame.width,
        frame.height,
        chroma_params,
    )?;
    // The statistics of the reference, the reach of the canvas in the
    // region's pixels.
    let stats = stats.map(|stats| FrameStats {
        long_edge: placement.canvas.0.max(placement.canvas.1) as f32,
        ..stats
    });
    Ok(ResidentAnalysis {
        ev: tone.and(ev),
        anchor,
        chroma,
        stats,
        coarse,
        context,
    })
}

/// The device arm of a regional run: the caller resolved the analysis on the
/// full canvas and sliced it to this frame. No EIGF pass, EV readback or anchor
/// runs here; only the tone pyramid's fine levels are built on the region,
/// reading the canvas beyond its edges. Returns the chroma plane the CAM ODT
/// consumes.
pub(crate) fn apply_resolved_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
    analysis: &ResolvedAnalysis,
) -> Result<Option<wgpu::Buffer>, String> {
    let n = (frame.width as usize) * (frame.height as usize);
    if n == 0 {
        return Ok(None);
    }
    let Some(ev_map) = analysis.ev_map.as_ref() else {
        return Err("tone-log resolved analysis carries no EV plane".to_owned());
    };
    if ev_map.len() != n {
        return Err(format!(
            "tone-log resolved EV map covers {} pixels, frame is {n}",
            ev_map.len()
        ));
    }
    let ev = ev_map.storage(ctx, "redlnx-tone-log-resolved-ev")?;
    let chroma_scales = analysis
        .chroma_scales
        .as_ref()
        .map(|scales| {
            if scales.len() != n {
                return Err(format!(
                    "tone-log resolved chroma map covers {} pixels, frame is {n}",
                    scales.len()
                ));
            }
            scales.storage(ctx, "redlnx-tone-log-resolved-chroma")
        })
        .transpose()?;
    // The median and the black-point quantile are the canvas's; without a
    // canvas coarse tone the region builds the whole pyramid at the canvas's
    // reach.
    let stats = stats_for(ctx, frame, &payload.params, analysis.stats)?;
    let pyramid_runs = match (&analysis.coarse, stats) {
        (Some(_), _) => true,
        (None, Some(stats)) => pyramid_fits(frame.width, frame.height, stats.long_edge)?,
        (None, None) => false,
    };
    let (gains, band) = split_gain_luts(payload, analysis.anchor, stats.filter(|_| pyramid_runs));
    let gain_lut = gain_buffer(ctx, &gains)?;
    let pyramid = match stats {
        Some(stats) => tone_pyramid(
            ctx,
            frame,
            &PyramidInputs {
                ev: &ev,
                gain_lut: &gain_lut,
                lut_len: gains.len(),
                band: band.as_deref(),
                params: payload.params,
                stats,
            },
            match &analysis.coarse {
                Some(coarse) => Extent::Fine(coarse),
                None => Extent::Frame {
                    long_edge: stats.long_edge,
                },
            },
            analysis.context.as_ref(),
        )?,
        None => None,
    };
    let gain_step = gain_step(
        ctx,
        frame,
        &ev,
        (&gain_lut, gains.len()),
        pyramid.as_ref(),
        payload.params,
        stats,
    )?;
    plumbing::submit_steps(ctx, &[gain_step])?;
    Ok(chroma_scales)
}

/// The storage buffer the CAM ODT consumes for a resolved chroma plane. Used
/// by the regional run when the four band levers are neutral but the
/// scene-chroma lever is live: the plane was resolved on the full canvas.
pub(crate) fn resolved_chroma_scales(
    ctx: &GpuContext,
    scales: &ResolvedPlane,
) -> Result<wgpu::Buffer, String> {
    scales.storage(ctx, "redlnx-tone-log-resolved-chroma")
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: ToneLogParams,
) -> Result<ToneLogDebug, String> {
    let Some(payload) = resolve(params) else {
        return Ok(ToneLogDebug::default());
    };
    let frame = GpuImage::upload(ctx, image)?;
    let mut output = apply_resident(ctx, &frame, payload, None, None)?;
    frame.download_into(ctx, image)?;
    // The EV map is this diagnostic entry's explicit consumer; the resident
    // chain never reads it back.
    if let Some(ev) = output.ev.as_ref() {
        output.debug.ev_map = plumbing::download_plane(ctx, ev, image.pixels.len())?;
    }
    Ok(output.debug)
}
