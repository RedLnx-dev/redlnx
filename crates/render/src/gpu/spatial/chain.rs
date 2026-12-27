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
// Resident GPU runs preserve CPU pipeline order and share one frame transport.
// Pointwise payloads resolve on the CPU; global reductions read current planes.
// The planner owns capability; the active context and residency grant own admission.
// Fixed-geometry ops share a run. A geometry op is a standalone boundary that
// consumes the resident frame, publishes its replacement dimensions, and only
// commits the matching CPU mirror after a successful readback. That mirror is
// the reload/CPU fallback if an external-compute pause evicts the device copy.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use redlnx_common::{
    ClarityMode, ColorNoiseReduction, DefringeSettings, DevelopSettings, NoiseReduction,
    OutputSharpening,
};

use crate::PostLut;
use crate::color::OutputProfile;
use crate::frame_context::FrameRegion;
use crate::op_table::Cut;
use crate::operators::basic::dehaze::DehazeParams;
use crate::operators::basic::film_negative;
use crate::operators::basic::local_contrast_bands::LocalContrastBandsParams;
use crate::operators::colour::camera_profile::baseline_from_profile;
use crate::operators::colour::chroma_lever::ChromaScaleParams;
use crate::operators::colour::tone_curve_lut::UnifiedToneCurve;
use crate::operators::curve::DisplayCurveTables;
use crate::operators::detail::DetailScale;
use crate::operators::detail::capture_sharpen::CaptureSharpenParams;
use crate::operators::detail::defringe::hue_bands;
use crate::operators::detail::noise_reduction::{self, SensorNoise};
use crate::operators::detail::sharpening::SharpeningParams;
use crate::operators::detail::sharpening_native::NativeDetailRoute;
use crate::operators::detail::starved_chroma::Admission as StarvedChromaAdmission;
use crate::operators::geometry::lens::{self, LateralCa, RadialDistortion, ResolvedLensCorrection};
use crate::pipeline::LinearImage;

use super::super::context::{self, GpuContext, ResidentSlot};
#[cfg(feature = "render-audit")]
use super::chain_cost::ChainOpCost;
use super::{
    GpuImage, bloom_gpu, calibration_gpu, cam_odt_gpu, camera_profile_gpu, capture_sharpen_gpu,
    clarity_bands, color_grading_gpu, colorist_gpu, contrast_equalizer_gpu, curves_gpu,
    defringe_gpu, dehaze_gpu, film_simulation_gpu, grain_gpu, halation_gpu, hsl_gpu, lens_gpu,
    lens_vignette_gpu, nr_gpu, ops::colour_stack as colour_stack_gpu, orientation_gpu,
    output_sharpen_gpu, post_lut_gpu, retouch_gpu, sharpen_gpu, soften_gpu, starved_chroma_gpu,
    tone_log_gpu, transform_gpu, vibrance_saturation_gpu, vignette_gpu, white_balance_gpu,
};

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GpuRoutingReason {
    GpuPlanned,
    NoDevice,
    UnsupportedCase,
    AdmissionRefused,
    GpuErrorFallback,
    Cancelled,
}

impl GpuRoutingReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GpuPlanned => "gpu-planned",
            Self::NoDevice => "no-device",
            Self::UnsupportedCase => "unsupported-case",
            Self::AdmissionRefused => "admission-refused",
            Self::GpuErrorFallback => "gpu-error-fallback",
            Self::Cancelled => "cancelled",
        }
    }
}

pub(crate) fn record_routing(reason: GpuRoutingReason, target: &'static str) {
    redlnx_common::trace_event!("route", "reason={} target={target}", reason.as_str());
    redlnx_common::trace_event!(
        "gpu_routing_decision",
        "gpu_routing_reason={} target={}",
        reason.as_str(),
        target
    );
}

fn note_routing(
    slot: &mut Option<GpuRoutingReason>,
    reason: GpuRoutingReason,
    target: &'static str,
) {
    *slot = Some(reason);
    record_routing(reason, target);
}

/// The `kinds=` and transport fields of a `run` trace line.
fn run_fields(kinds: &[ChainOpKind], timings: &ChainTimings) -> String {
    let ms = |span: Duration| span.as_secs_f64() * 1e3;
    format!(
        "kinds={} upload_ms={:.2} ops_ms={:.2} readback_wait_ms={:.2} readback_copy_ms={:.2}",
        format!("{kinds:?}").replace(' ', ""),
        ms(timings.upload),
        ms(timings.ops),
        ms(timings.readback_wait),
        ms(timings.readback_copy),
    )
}

/// Which pipeline row a planned chain op stands in for (the preview uses
/// this to skip the covered rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainOpKind {
    LensBlur,
    Masks,
    DemosaicSharpen,
    CaptureSharpen,
    Nr,
    LensProfile,
    LensManualVignette,
    LensCa,
    FilmNegative,
    WhiteBalance,
    CameraProfile,
    StarvedChroma,
    Defringe,
    Clarity,
    Dehaze,
    ContrastEqualizer,
    Retouch,
    ProfileLightness,
    VibranceSaturation,
    Hsl,
    Calibration,
    Colorist,
    ColorGrading,
    PointColor,
    FilmSimulation,
    Soften,
    Bloom,
    Halation,
    Anamorphic,
    ProMist,
    DarkOrton,
    Crisp,
    LightWrap,
    Grain,
    Sharpen,
    Orientation,
    Transform,
    OutputSharpen,
    Vignette,
    ToneLog,
    /// The chroma-map-only shape of the ToneLog row: the four levers are
    /// neutral so no tonal gain exists, but the scene-chroma lever engages and
    /// the CAM ODT consumes its map.
    ChromaMap,
    CamOdt,
    ProfileCurve,
    ToneCurve,
    PointCurves,
    LocalCurves,
    PostLut,
    CurveDomain,
}

type RemapTerms = (f32, f32, f32, RadialDistortion, LateralCa);

/// One engaged op with its parameters resolved at plan time (mirroring the
/// CPU dispatch exactly). Payload private: construction goes through the
/// planners, execution through [`execute_run`].
#[derive(Clone, Debug)]
pub(super) enum OpPayload {
    Masks(super::ops::masks::MaskGpuPlan),
    DemosaicSharpen(DetailScale),
    CaptureSharpen {
        params: CaptureSharpenParams,
        scale: DetailScale,
    },
    Nr {
        luma: NoiseReduction,
        chroma: ColorNoiseReduction,
        scale: DetailScale,
        noise: SensorNoise,
        /// The canvas a regional run reads its quarter grid from
        /// ([`ChainRun::bind_nr_canvas`]); `None` = the buffer is its own canvas.
        canvas: Option<nr_gpu::CanvasSource>,
    },
    LensProfile {
        vignetting: Option<lens_gpu::VignetteModel>,
        terms: Option<RemapTerms>,
        auto_scale: bool,
        /// The canvas window of a regional run (the terms are the canvas's).
        window: super::plumbing::CanvasWindow,
    },
    LensManualVignette(lens_vignette_gpu::Payload),
    /// Manual sliders resolve to terms at plan time (dims-only read). Auto CA
    /// has its own local-manifold payload and never reaches this remap.
    LensCa {
        resolved: RemapTerms,
        /// The canvas window of a regional run (the terms are the canvas's).
        window: super::plumbing::CanvasWindow,
    },
    FilmNegative(film_negative::Kernel),
    WhiteBalance(white_balance_gpu::Payload),
    CameraProfile(Box<camera_profile_gpu::Payload>),
    /// Admission is a property of the pixels and is resolved before the plan
    /// exists (`EconomicCtx::starved_chroma`); the payload carries where: on
    /// the device the passes read the decision there.
    StarvedChroma {
        admission: StarvedChromaAdmission,
        scale: DetailScale,
        /// Where the shrink takes its frame-global threshold: measured on a
        /// whole canvas, given to a region or a band.
        threshold: starved_chroma_gpu::ThresholdSource,
    },
    Defringe {
        settings: DefringeSettings,
        automatic: bool,
        scale: DetailScale,
        window: super::plumbing::CanvasWindow,
    },
    /// The band sigmas and the He stencil are px-domain, so both payloads
    /// carry the pipe scale exactly like their detail-panel neighbours above.
    Clarity {
        params: LocalContrastBandsParams,
        mode: ClarityMode,
        scale: DetailScale,
        /// The canvas window of a regional run: the subsampled guided filter
        /// interpolates on canvas coordinates.
        window: super::plumbing::CanvasWindow,
    },
    Dehaze {
        amount: f32,
        scale: DetailScale,
        /// The canvas window of a regional run (veil glow, guided blocks).
        window: super::plumbing::CanvasWindow,
        /// Where haze removal takes its frame-global ambient: measured on a
        /// whole canvas, given to a region.
        ambient: dehaze_gpu::AmbientSource,
    },
    ContrastEqualizer(contrast_equalizer_gpu::Payload),
    Retouch(retouch_gpu::Payload),
    /// Standard Compatible's saturation that follows lightness, carried from
    /// Exposure 0 to the slider (`camera_profile_gpu::resolve_lightness_exposure`).
    ProfileLightness(Box<camera_profile_gpu::Payload>),
    VibranceSaturation(vibrance_saturation_gpu::Payload),
    Hsl(Box<hsl_gpu::Payload>),
    Calibration(calibration_gpu::Payload),
    Colorist(colorist_gpu::Payload),
    ColorGrading(Box<color_grading_gpu::Payload>),
    PointColor(Vec<crate::operators::colour::native_point_color::NativePointColorParams>),
    FilmSimulation(Box<film_simulation_gpu::Payload>),
    Soften(soften_gpu::Payload),
    LensBlur(super::ops::lens_blur::Payload),
    Bloom(bloom_gpu::Payload),
    Halation(halation_gpu::Payload),
    Anamorphic(super::ops::anamorphic::Payload),
    ProMist(super::ops::diffusion::Payload),
    DarkOrton(super::ops::diffusion::Payload),
    Crisp(super::ops::diffusion::Payload),
    LightWrap(super::ops::light_wrap::Payload),
    Grain(grain_gpu::Payload),
    Sharpen {
        params: SharpeningParams,
        scale: DetailScale,
        route: NativeDetailRoute,
        /// The canvas window of a regional run: a tier material covers the
        /// canvas and is read at the window.
        window: super::plumbing::CanvasWindow,
    },
    Orientation(orientation_gpu::Payload),
    Transform(Box<transform_gpu::Payload>),
    OutputSharpen {
        params: OutputSharpening,
        scale: DetailScale,
    },
    Vignette(vignette_gpu::Payload),
    ToneLog {
        tone_log: tone_log_gpu::Payload,
        chroma_scale: Box<ChromaScaleParams>,
        /// The frame's lever-free analysis, when the run's seed carries one.
        analysed: Option<std::sync::Arc<tone_log_gpu::FrameAnalysis>>,
    },
    /// The regional shape of the ToneLog row: the EIGF EV map and the
    /// frame-global anchor were resolved on the full canvas and travel here
    /// already sliced to the buffer, so the device applies the same gain the
    /// full-frame run would have applied to those pixels.
    ToneLogResolved {
        tone_log: tone_log_gpu::Payload,
        analysis: Box<tone_log_gpu::ResolvedAnalysis>,
    },
    ChromaMap(Box<ChromaScaleParams>),
    /// The regional shape of the chroma-map-only row: the scale plane was
    /// resolved on the full canvas and sliced; nothing is regenerated here.
    ChromaMapResolved(tone_log_gpu::ResolvedPlane),
    CamOdt(cam_odt_gpu::Payload),
    /// The display-referred curve stack, baked by the CPU operators that own
    /// the math (`curve::display_curve_tables`). A row whose table is absent is
    /// identity and never reaches a payload.
    ProfileCurve(Box<[Vec<f32>; 3]>),
    DcpProfile(std::sync::Arc<redlnx_common::DcpLook>, OutputProfile),
    ToneCurve(Vec<f32>),
    PointCurves(Box<[Vec<f32>; 3]>),
    LocalCurves(crate::operators::curve::local::Stack),
    PostLut(Vec<PostLut>),
    CurveInput([[f32; 3]; 3]),
    CurveOutput([[f32; 3]; 3], cam_odt_gpu::Payload),
}

impl OpPayload {
    fn kind(&self) -> ChainOpKind {
        match self {
            OpPayload::Masks(_) => ChainOpKind::Masks,
            OpPayload::DemosaicSharpen(_) => ChainOpKind::DemosaicSharpen,
            OpPayload::CaptureSharpen { .. } => ChainOpKind::CaptureSharpen,
            OpPayload::Nr { .. } => ChainOpKind::Nr,
            OpPayload::LensProfile { .. } => ChainOpKind::LensProfile,
            OpPayload::LensManualVignette(_) => ChainOpKind::LensManualVignette,
            OpPayload::LensCa { .. } => ChainOpKind::LensCa,
            OpPayload::FilmNegative(_) => ChainOpKind::FilmNegative,
            OpPayload::WhiteBalance(_) => ChainOpKind::WhiteBalance,
            OpPayload::CameraProfile(_) => ChainOpKind::CameraProfile,
            OpPayload::StarvedChroma { .. } => ChainOpKind::StarvedChroma,
            OpPayload::Defringe { .. } => ChainOpKind::Defringe,
            OpPayload::Clarity { .. } => ChainOpKind::Clarity,
            OpPayload::Dehaze { .. } => ChainOpKind::Dehaze,
            OpPayload::ContrastEqualizer(_) => ChainOpKind::ContrastEqualizer,
            OpPayload::Retouch(_) => ChainOpKind::Retouch,
            OpPayload::ProfileLightness(_) => ChainOpKind::ProfileLightness,
            OpPayload::VibranceSaturation(_) => ChainOpKind::VibranceSaturation,
            OpPayload::Hsl(_) => ChainOpKind::Hsl,
            OpPayload::Calibration(_) => ChainOpKind::Calibration,
            OpPayload::Colorist(_) => ChainOpKind::Colorist,
            OpPayload::ColorGrading(_) => ChainOpKind::ColorGrading,
            OpPayload::PointColor(_) => ChainOpKind::PointColor,
            OpPayload::FilmSimulation(_) => ChainOpKind::FilmSimulation,
            OpPayload::Soften(_) => ChainOpKind::Soften,
            OpPayload::LensBlur(_) => ChainOpKind::LensBlur,
            OpPayload::Bloom(_) => ChainOpKind::Bloom,
            OpPayload::Halation(_) => ChainOpKind::Halation,
            OpPayload::Anamorphic(_) => ChainOpKind::Anamorphic,
            OpPayload::ProMist(_) => ChainOpKind::ProMist,
            OpPayload::DarkOrton(_) => ChainOpKind::DarkOrton,
            OpPayload::Crisp(_) => ChainOpKind::Crisp,
            OpPayload::LightWrap(_) => ChainOpKind::LightWrap,
            OpPayload::Grain(_) => ChainOpKind::Grain,
            OpPayload::Sharpen { .. } => ChainOpKind::Sharpen,
            OpPayload::Orientation(_) => ChainOpKind::Orientation,
            OpPayload::Transform(_) => ChainOpKind::Transform,
            OpPayload::OutputSharpen { .. } => ChainOpKind::OutputSharpen,
            OpPayload::Vignette(_) => ChainOpKind::Vignette,
            OpPayload::ToneLog { .. } => ChainOpKind::ToneLog,
            OpPayload::ToneLogResolved { .. } => ChainOpKind::ToneLog,
            OpPayload::ChromaMap(_) => ChainOpKind::ChromaMap,
            OpPayload::ChromaMapResolved(_) => ChainOpKind::ChromaMap,
            OpPayload::CamOdt(_) => ChainOpKind::CamOdt,
            OpPayload::ProfileCurve(_) => ChainOpKind::ProfileCurve,
            OpPayload::DcpProfile(_, _) => ChainOpKind::ProfileCurve,
            OpPayload::ToneCurve(_) => ChainOpKind::ToneCurve,
            OpPayload::PointCurves(_) => ChainOpKind::PointCurves,
            OpPayload::LocalCurves(_) => ChainOpKind::LocalCurves,
            OpPayload::PostLut(_) => ChainOpKind::PostLut,
            OpPayload::CurveInput(_) | OpPayload::CurveOutput(_, _) => ChainOpKind::CurveDomain,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ColourDispatch {
    Individual,
    Fused,
    LegacyFallback,
}

fn colour_rank(kind: ChainOpKind) -> Option<u8> {
    match kind {
        ChainOpKind::VibranceSaturation => Some(0),
        ChainOpKind::Hsl => Some(1),
        ChainOpKind::Calibration => Some(2),
        ChainOpKind::Colorist => Some(3),
        ChainOpKind::ColorGrading => Some(4),
        ChainOpKind::FilmSimulation => Some(5),
        _ => None,
    }
}

pub(super) fn classify_colour_kinds(kinds: &[ChainOpKind]) -> Option<ColourDispatch> {
    if kinds.is_empty() || kinds.iter().any(|kind| colour_rank(*kind).is_none()) {
        return None;
    }
    if kinds.len() == 1 {
        return Some(ColourDispatch::Individual);
    }
    let canonical = kinds.windows(2).all(|pair| {
        colour_rank(pair[0]).expect("colour kind") < colour_rank(pair[1]).expect("colour kind")
    });
    Some(if canonical {
        ColourDispatch::Fused
    } else {
        ColourDispatch::LegacyFallback
    })
}

fn colour_slice_end(ops: &[OpPayload], start: usize) -> usize {
    ops[start..]
        .iter()
        .position(|op| colour_rank(op.kind()).is_none())
        .map_or(ops.len(), |offset| start + offset)
}

fn colour_stack_payload(ops: &[OpPayload]) -> colour_stack_gpu::Payload<'_> {
    let mut vibrance = None;
    let mut hsl = None;
    let mut calibration = None;
    let mut colorist = None;
    let mut color_grading = None;
    let mut film_simulation = None;
    for op in ops {
        match op {
            OpPayload::VibranceSaturation(payload) => vibrance = Some(*payload),
            OpPayload::Hsl(payload) => hsl = Some(payload.as_ref()),
            OpPayload::Calibration(payload) => calibration = Some(*payload),
            OpPayload::Colorist(payload) => colorist = Some(*payload),
            OpPayload::ColorGrading(payload) => color_grading = Some(**payload),
            OpPayload::FilmSimulation(payload) => film_simulation = Some(payload.as_ref()),
            _ => unreachable!("the fused payload accepts only colour operators"),
        }
    }
    colour_stack_gpu::Payload::new(
        vibrance,
        hsl,
        calibration,
        colorist,
        color_grading,
        film_simulation,
    )
}

/// A contiguous run of engaged GPU-able ops, in pipeline order.
#[derive(Clone, Debug, Default)]
pub struct ChainRun {
    pub(super) ops: Vec<OpPayload>,
    /// The run develops a window of a larger canvas ([`Self::bind_canvas_window`]):
    /// its rows already read that window, so it never develops in bands.
    regional: bool,
}

impl ChainRun {
    /// Hand the run's ToneLog row the lever-free analysis of the frame it
    /// starts from.
    pub fn with_tone_analysis(
        mut self,
        analysis: std::sync::Arc<tone_log_gpu::FrameAnalysis>,
    ) -> Self {
        for op in &mut self.ops {
            if let OpPayload::ToneLog { analysed, .. } = op {
                *analysed = Some(std::sync::Arc::clone(&analysis));
            }
        }
        self
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn kinds(&self) -> Vec<ChainOpKind> {
        self.ops.iter().map(OpPayload::kind).collect()
    }

    #[cfg(feature = "render-audit")]
    pub(super) fn costs(&self) -> Vec<ChainOpCost> {
        self.ops
            .iter()
            .map(|op| ChainOpCost {
                kind: op.kind(),
                host_frame_pass: matches!(op, OpPayload::Dehaze { amount, .. } if *amount < 0.0),
                extra_upload_planes: 0.0,
                cpu_multiplier: match op {
                    OpPayload::CaptureSharpen { params, .. } => params.iterations.min(20) as f32,
                    _ => 1.0,
                },
            })
            .collect()
    }

    /// Device bytes the run declares on `width`×`height`: the chain row of the
    /// table, an op's own declared peak when larger, and both frames of a
    /// geometry change.
    pub(crate) fn device_need(&self, width: u32, height: u32) -> u64 {
        use redlnx_common::resource_budget::need;
        let mut bytes = need::bytes(need::CHAIN, width, height)
            .max(self.scratch_peak_bytes(width, height).unwrap_or(0));
        if let Some((out_w, out_h)) = self.output_dimensions() {
            // An orientation run is its kernel alone: source plus output frame.
            // A whole chain row (112 B/px) on the output would refuse portrait
            // frames from ~40 MP up.
            let output = if matches!(self.ops.as_slice(), [OpPayload::Orientation(_)]) {
                need::FRAME
            } else {
                need::CHAIN
            };
            bytes = bytes
                .max(need::bytes(need::FRAME, width, height) + need::bytes(output, out_w, out_h));
        }
        bytes
    }

    fn scratch_peak_bytes(&self, width: u32, height: u32) -> Option<u64> {
        self.ops
            .iter()
            .filter_map(|op| op_scratch_bytes(op, width, height))
            .max()
    }

    pub fn bind_mask_rasters(
        &mut self,
        source: &dyn crate::operators::masks_semantic::MaskRasterSource,
    ) {
        for op in &mut self.ops {
            if let OpPayload::Masks(plan) = op {
                plan.bind(source);
            }
            if let OpPayload::LightWrap(p) = op {
                p.selection.bind(source);
            }
            if let OpPayload::LensBlur(plan) = op {
                plan.bind(source);
            }
            if let OpPayload::Retouch(payload) = op {
                payload.bind_fills(source.retouch_fills());
            }
        }
    }

    /// [`crate::op_table::OpCtx::output_scale`], where it is not the scale the
    /// run was planned at.
    pub fn bind_output_scale(&mut self, output_scale: DetailScale) {
        for op in &mut self.ops {
            if let OpPayload::OutputSharpen { scale, .. } = op {
                *scale = output_scale;
            }
        }
    }

    /// The canvas a regional run's buffer is cut from: the rows that place
    /// or size pixels on the canvas (vignette, grain, the glow effects) read it instead of taking
    /// the buffer for the whole canvas.
    pub fn bind_canvas_window(
        &mut self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) {
        self.regional = true;
        for op in &mut self.ops {
            match op {
                OpPayload::Vignette(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Retouch(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Masks(plan) => plan.window = Some((canvas, region)),
                OpPayload::LensBlur(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Grain(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Soften(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Bloom(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Halation(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::Anamorphic(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::ProMist(payload)
                | OpPayload::DarkOrton(payload)
                | OpPayload::Crisp(payload) => *payload = payload.in_window(canvas, region),
                OpPayload::LightWrap(payload) => payload.selection.window = Some((canvas, region)),
                OpPayload::LensManualVignette(payload) => {
                    *payload = payload.in_window(canvas, region)
                }
                OpPayload::Clarity { window, .. }
                | OpPayload::Defringe { window, .. }
                | OpPayload::Dehaze { window, .. }
                | OpPayload::LensProfile { window, .. }
                | OpPayload::LensCa { window, .. }
                | OpPayload::Sharpen { window, .. } => *window = Some((canvas, region)),
                // No canvas window to bind.
                OpPayload::DemosaicSharpen(_)
                | OpPayload::CaptureSharpen { .. }
                | OpPayload::Nr { .. }
                | OpPayload::FilmNegative(_)
                | OpPayload::WhiteBalance(_)
                | OpPayload::CameraProfile(_)
                | OpPayload::StarvedChroma { .. }
                | OpPayload::ContrastEqualizer(_)
                | OpPayload::ProfileLightness(_)
                | OpPayload::VibranceSaturation(_)
                | OpPayload::Hsl(_)
                | OpPayload::Calibration(_)
                | OpPayload::Colorist(_)
                | OpPayload::ColorGrading(_)
                | OpPayload::PointColor(_)
                | OpPayload::FilmSimulation(_)
                | OpPayload::Orientation(_)
                | OpPayload::Transform(_)
                | OpPayload::OutputSharpen { .. }
                | OpPayload::ToneLog { .. }
                | OpPayload::ToneLogResolved { .. }
                | OpPayload::ChromaMap(_)
                | OpPayload::ChromaMapResolved(_)
                | OpPayload::CamOdt(_)
                | OpPayload::ProfileCurve(_)
                | OpPayload::DcpProfile(..)
                | OpPayload::ToneCurve(_)
                | OpPayload::PointCurves(_)
                | OpPayload::LocalCurves(_)
                | OpPayload::PostLut(_)
                | OpPayload::CurveInput(_)
                | OpPayload::CurveOutput(..) => {}
            }
        }
    }

    /// The geometry transition of a standalone geometry run, as the rectangle
    /// map a regional development places along the runs.
    fn transition(&self) -> Option<Transition<'_>> {
        match self.ops.as_slice() {
            [OpPayload::Orientation(payload)] => Some(Transition::Orientation(*payload)),
            [OpPayload::Transform(payload)] => Some(Transition::Transform(payload)),
            _ => None,
        }
    }

    /// Where the run's haze removal takes its ambient (see
    /// [`dehaze_gpu::AmbientSource`]).
    pub(crate) fn bind_dehaze_ambient(&mut self, source: &dehaze_gpu::AmbientSource) {
        for op in &mut self.ops {
            if let OpPayload::Dehaze { ambient, .. } = op {
                *ambient = source.clone();
            }
        }
    }

    /// Where the run's starved chroma takes its shrink threshold (see
    /// [`starved_chroma_gpu::ThresholdSource`]).
    pub(crate) fn bind_starved_threshold(&mut self, source: &starved_chroma_gpu::ThresholdSource) {
        for op in &mut self.ops {
            if let OpPayload::StarvedChroma { threshold, .. } = op {
                *threshold = source.clone();
            }
        }
    }

    /// Where the mask row's local tone takes its statistics.
    pub(crate) fn bind_mask_tone(&mut self, reference: &super::ops::masks::ToneReference) {
        for op in &mut self.ops {
            if let OpPayload::Masks(plan) = op {
                plan.tone_reference = reference.clone();
            }
        }
    }

    /// Where a regional run's noise reduction reads its quarter grid: the
    /// canvas its buffer is cut from. [`economic_region_support`] counts only
    /// the fine levels' reach of a run so bound.
    pub(crate) fn bind_nr_canvas(&mut self, source: &nr_gpu::CanvasSource) {
        for op in &mut self.ops {
            if let OpPayload::Nr { canvas, .. } = op {
                *canvas = Some(source.clone());
            }
        }
    }

    pub fn bind_local_curves(
        &mut self,
        capture: Option<std::sync::Arc<crate::operators::curve::local::Capture>>,
    ) {
        for op in &mut self.ops {
            if let OpPayload::Masks(plan) = op {
                plan.bind_local_curves(capture.clone());
            }
        }
    }

    pub fn output_dimensions(&self) -> Option<(u32, u32)> {
        match self.ops.as_slice() {
            [OpPayload::Orientation(payload)] => Some(payload.output_dimensions()),
            [OpPayload::Transform(payload)] => Some(payload.output_dimensions()),
            _ => None,
        }
    }
}

/// The peak `op` declares on `width`×`height` when its scratch grows with its
/// parameters; the chain row covers every other op.
fn op_scratch_bytes(op: &OpPayload, width: u32, height: u32) -> Option<u64> {
    match op {
        OpPayload::Masks(plan) => Some(plan.peak_bytes(width, height)),
        OpPayload::LightWrap(p) => {
            Some(p.selection.peak_bytes(width, height) + u64::from(width) * u64::from(height) * 36)
        }
        OpPayload::ProMist(_) => Some(u64::from(width) * u64::from(height) * 80),
        OpPayload::DarkOrton(_) => Some(u64::from(width) * u64::from(height) * 56),
        OpPayload::Crisp(_) => Some(u64::from(width) * u64::from(height) * 68),
        OpPayload::LensBlur(plan) => Some(plan.peak_bytes(width, height)),
        OpPayload::Retouch(payload) => Some(payload.peak_bytes(width, height)),
        OpPayload::Hsl(payload) => Some(payload.peak_bytes(width, height)),
        OpPayload::Nr {
            luma,
            chroma,
            scale,
            canvas,
            ..
        } => Some(super::ops::nr::peak_bytes(
            luma,
            chroma,
            *scale,
            width,
            height,
            canvas.as_ref(),
        )),
        OpPayload::DemosaicSharpen(_)
        | OpPayload::CaptureSharpen { .. }
        | OpPayload::LensProfile { .. }
        | OpPayload::LensManualVignette(_)
        | OpPayload::LensCa { .. }
        | OpPayload::FilmNegative(_)
        | OpPayload::WhiteBalance(_)
        | OpPayload::CameraProfile(_)
        | OpPayload::StarvedChroma { .. }
        | OpPayload::Defringe { .. }
        | OpPayload::Clarity { .. }
        | OpPayload::Dehaze { .. }
        | OpPayload::ContrastEqualizer(_)
        | OpPayload::ProfileLightness(_)
        | OpPayload::VibranceSaturation(_)
        | OpPayload::Calibration(_)
        | OpPayload::Colorist(_)
        | OpPayload::ColorGrading(_)
        | OpPayload::PointColor(_)
        | OpPayload::FilmSimulation(_)
        | OpPayload::Soften(_)
        | OpPayload::Bloom(_)
        | OpPayload::Halation(_)
        | OpPayload::Anamorphic(_)
        | OpPayload::Grain(_)
        | OpPayload::Sharpen { .. }
        | OpPayload::Orientation(_)
        | OpPayload::Transform(_)
        | OpPayload::OutputSharpen { .. }
        | OpPayload::Vignette(_)
        | OpPayload::ToneLog { .. }
        | OpPayload::ToneLogResolved { .. }
        | OpPayload::ChromaMap(_)
        | OpPayload::ChromaMapResolved(_)
        | OpPayload::CamOdt(_)
        | OpPayload::ProfileCurve(_)
        | OpPayload::DcpProfile(..)
        | OpPayload::ToneCurve(_)
        | OpPayload::PointCurves(_)
        | OpPayload::LocalCurves(_)
        | OpPayload::PostLut(_)
        | OpPayload::CurveInput(_)
        | OpPayload::CurveOutput(..) => None,
    }
}

/// The part of `op`'s declared peak ([`op_scratch_bytes`]) it uploads whole
/// into a run on any rows of the frame: its rasters, at their own size.
fn op_fixed_bytes(op: &OpPayload) -> u64 {
    match op {
        OpPayload::Masks(plan) => plan.raster_bytes(),
        OpPayload::LightWrap(p) => p.selection.raster_bytes(),
        OpPayload::LensBlur(plan) => plan.raster_bytes(),
        OpPayload::DemosaicSharpen(_)
        | OpPayload::CaptureSharpen { .. }
        | OpPayload::Nr { .. }
        | OpPayload::LensProfile { .. }
        | OpPayload::LensManualVignette(_)
        | OpPayload::LensCa { .. }
        | OpPayload::FilmNegative(_)
        | OpPayload::WhiteBalance(_)
        | OpPayload::CameraProfile(_)
        | OpPayload::StarvedChroma { .. }
        | OpPayload::Defringe { .. }
        | OpPayload::Clarity { .. }
        | OpPayload::Dehaze { .. }
        | OpPayload::ContrastEqualizer(_)
        | OpPayload::Retouch(_)
        | OpPayload::ProfileLightness(_)
        | OpPayload::VibranceSaturation(_)
        | OpPayload::Hsl(_)
        | OpPayload::Calibration(_)
        | OpPayload::Colorist(_)
        | OpPayload::ColorGrading(_)
        | OpPayload::PointColor(_)
        | OpPayload::FilmSimulation(_)
        | OpPayload::Soften(_)
        | OpPayload::Bloom(_)
        | OpPayload::Halation(_)
        | OpPayload::Anamorphic(_)
        | OpPayload::ProMist(_)
        | OpPayload::DarkOrton(_)
        | OpPayload::Crisp(_)
        | OpPayload::Grain(_)
        | OpPayload::Sharpen { .. }
        | OpPayload::Orientation(_)
        | OpPayload::Transform(_)
        | OpPayload::OutputSharpen { .. }
        | OpPayload::Vignette(_)
        | OpPayload::ToneLog { .. }
        | OpPayload::ToneLogResolved { .. }
        | OpPayload::ChromaMap(_)
        | OpPayload::ChromaMapResolved(_)
        | OpPayload::CamOdt(_)
        | OpPayload::ProfileCurve(_)
        | OpPayload::DcpProfile(..)
        | OpPayload::ToneCurve(_)
        | OpPayload::PointCurves(_)
        | OpPayload::LocalCurves(_)
        | OpPayload::PostLut(_)
        | OpPayload::CurveInput(_)
        | OpPayload::CurveOutput(..) => 0,
    }
}

enum Transition<'a> {
    Orientation(orientation_gpu::Payload),
    Transform(&'a transform_gpu::Payload),
}

impl Transition<'_> {
    fn canvas_output_dimensions(&self) -> (u32, u32) {
        match self {
            Self::Orientation(payload) => payload.canvas_output_dimensions(),
            Self::Transform(payload) => payload.canvas_output_dimensions(),
        }
    }

    fn source_region(&self, output: FrameRegion) -> Option<FrameRegion> {
        match self {
            Self::Orientation(payload) => payload.source_region(output),
            Self::Transform(payload) => payload.source_region(output),
        }
    }
}

/// Whether a regional development of the runs must stay on the device: a
/// geometry transition or retouch spots map rectangles, and masks and lens
/// blur resolve their rasters on the canvas, which no CPU row reads from a
/// region.
pub(crate) fn has_region_maps(runs: &[ChainRun]) -> bool {
    runs.iter().any(|run| {
        run.transition().is_some()
            || run.ops.iter().any(|op| {
                matches!(
                    op,
                    OpPayload::Retouch(_)
                        | OpPayload::Masks(_)
                        | OpPayload::LensBlur(_)
                        | OpPayload::LightWrap(_)
                )
            })
    })
}

/// The regional support of the runs' lens blur on `canvas`; `(0, 1)` without it.
pub(crate) fn lens_blur_region_support(runs: &[ChainRun], canvas: (u32, u32)) -> (u32, u32) {
    runs.iter()
        .flat_map(|run| &run.ops)
        .find_map(|op| match op {
            OpPayload::LensBlur(payload) => Some(payload.region_support(canvas)),
            _ => None,
        })
        .unwrap_or((0, 1))
}

/// The regional support of the runs' mask row on `canvas` (see
/// [`super::ops::masks::MaskGpuPlan::region_support`]); `(0, 1)` without
/// masks.
pub(crate) fn masks_region_support(runs: &[ChainRun], canvas: (u32, u32)) -> Option<(u32, u32)> {
    runs.iter()
        .flat_map(|run| &run.ops)
        .find_map(|op| match op {
            OpPayload::Masks(plan) => Some(plan.region_support(canvas)),
            _ => None,
        })
        .unwrap_or(Some((0, 1)))
}

/// The rectangle of `canvas` the runs' retouch spots read to write `need`
/// exactly (`need` itself without spots). `None` = no bounded source.
pub(crate) fn retouch_source_region(
    runs: &[ChainRun],
    canvas: (u32, u32),
    need: FrameRegion,
) -> Option<FrameRegion> {
    runs.iter()
        .flat_map(|run| &run.ops)
        .find_map(|op| match op {
            OpPayload::Retouch(payload) => Some(payload.source_region(canvas, need)),
            _ => None,
        })
        .unwrap_or(Some(need))
}

/// The canvas the runs leave when they start on `canvas`.
pub(crate) fn output_canvas(runs: &[ChainRun], canvas: (u32, u32)) -> (u32, u32) {
    runs.iter()
        .rev()
        .find_map(ChainRun::transition)
        .map_or(canvas, |transition| transition.canvas_output_dimensions())
}

/// The rectangle each geometry transition writes for `output`, a rectangle
/// of the canvas the runs leave, in run order, and the rectangle of the start
/// canvas the first one reads (`output` itself with no transition). `None` =
/// a transition has no bounded source for it.
fn geometry_targets(
    runs: &[ChainRun],
    output: FrameRegion,
) -> Option<(Vec<FrameRegion>, FrameRegion)> {
    let mut targets = Vec::new();
    let mut needed = output;
    for transition in runs.iter().rev().filter_map(ChainRun::transition) {
        targets.push(needed);
        needed = transition.source_region(needed)?;
    }
    targets.reverse();
    Some((targets, needed))
}

/// The rectangle of the start canvas the runs' geometry transitions read to
/// write `output` of the canvas they leave. `None` = no bounded source.
pub(crate) fn geometry_source_region(
    runs: &[ChainRun],
    output: FrameRegion,
) -> Option<FrameRegion> {
    geometry_targets(runs, output).map(|(_, source)| source)
}

/// Place a regional development along the runs: the buffer starts as
/// `developed` of `canvas`, and rows before the first geometry transition
/// read that window. Each transition takes its buffer where the previous
/// step left it and writes exactly the rectangle the next one reads, the last
/// one `output` of the canvas the runs leave, which the rows after it read.
/// With no transition `output` must be `developed`. `None` = `developed` does
/// not hold what `output` reads.
pub(crate) fn place_region(
    runs: &mut [ChainRun],
    canvas: (u32, u32),
    developed: FrameRegion,
    output: FrameRegion,
) -> Option<()> {
    let (targets, _) = geometry_targets(runs, output)?;
    if targets.is_empty() && output != developed {
        return None;
    }
    let mut targets = targets.into_iter();
    let mut current = (canvas, developed);
    for run in runs {
        match run.ops.as_mut_slice() {
            [OpPayload::Orientation(payload)] => {
                let target = targets.next()?;
                *payload = payload.in_region(current.1, target)?;
                current = (payload.canvas_output_dimensions(), target);
            }
            [OpPayload::Transform(payload)] => {
                let target = targets.next()?;
                **payload = payload.in_region(current.1, target)?;
                current = (payload.canvas_output_dimensions(), target);
            }
            _ => run.bind_canvas_window(current.0, current.1),
        }
    }
    Some(())
}

/// Transport/execution timings of one chained run. `ops` covers the
/// resident execution of every op — submissions plus the mid-chain plane /
/// mirror readbacks of the global reductions. The final readback is reported
/// as its two halves ([`super::ReadbackSplit`]), so a question about the bus is
/// never answered with a number that also contains a host-side copy.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChainTimings {
    pub upload: Duration,
    pub ops: Duration,
    pub readback_wait: Duration,
    pub readback_copy: Duration,
}

impl ChainTimings {
    /// Add another run's split: a consumer (preview stages, display tail,
    /// export tail) spans several runs and reports one split.
    pub fn accumulate(&mut self, other: Self) {
        self.upload += other.upload;
        self.ops += other.ops;
        self.readback_wait += other.readback_wait;
        self.readback_copy += other.readback_copy;
    }

    /// No run was taken: no context, nothing engaged, admission refusal, or a
    /// failed run. Its rows went to CPU.
    pub fn is_zero(&self) -> bool {
        self.upload.is_zero()
            && self.ops.is_zero()
            && self.readback_wait.is_zero()
            && self.readback_copy.is_zero()
    }

    /// Fold the split into a cost-line sink under `edit_cost::TRANSPORT_ROWS`,
    /// accumulating a row already there. `ops` and `readback_wait` are one
    /// quantity: the submit loop closes `ops` before the card is done.
    pub fn fold_into(&self, sink: &mut Vec<(&'static str, u128)>) {
        if self.is_zero() {
            return;
        }
        let split = [
            self.upload.as_micros(),
            self.ops.as_micros(),
            self.readback_wait.as_micros(),
            self.readback_copy.as_micros(),
        ];
        for (row, us) in crate::edit_cost::TRANSPORT_ROWS.into_iter().zip(split) {
            match sink.iter_mut().find(|(name, _)| *name == row) {
                Some(entry) => entry.1 += us,
                None => sink.push((row, us)),
            }
        }
    }
}

/// Per-photo, per-edit context the Economic planner needs beside `adj` —
/// the same values the preview hands its solo carve-outs.
#[derive(Clone, Copy, Debug, Default)]
pub struct EconomicCtx<'a> {
    pub lens_profile: Option<&'a ResolvedLensCorrection>,
    pub detail_scale: f32,
    pub demosaic_sharpen: bool,
    pub camera_make: Option<&'a str>,
    pub camera_model: Option<&'a str>,
    pub iso: Option<u32>,
    /// Camera matrix and scene gain, for the NR noise model.
    pub sensor_to_buffer: Option<crate::operators::detail::noise_reduction::SensorToBuffer>,
    pub as_shot_cct: f32,
    pub as_shot_tint: f32,
    pub capture_white: Option<redlnx_core::CaptureWhite>,
    /// The camera profile's HueSatMap, applied in the white balance row.
    pub camera_hue_sat: Option<&'a crate::operators::dcp::CameraHueSat>,
    pub exif_orientation: Option<u16>,
    /// The `starved_chroma` row's admission on this frame, resolved on the
    /// pixels before the plan is built since the planner has none. `Some`
    /// plans the row; a device admission may still leave it a no-op there.
    pub starved_chroma: Option<&'a StarvedChromaAdmission>,
    /// The frame at plan entry: authoritative native extent, stage canvas and
    /// buffer region. The buffer extent (`frame.extent()`) is what the planner
    /// sizes runs to; the geometry rows resolve against `frame.canvas()`.
    pub frame: crate::frame_context::FrameContext,
}

fn boundary(cur: &mut ChainRun, runs: &mut Vec<ChainRun>) {
    if !cur.is_empty() {
        runs.push(std::mem::take(cur));
    }
}

/// What the device does with one table row.
pub(super) enum RowPlan {
    /// The row writes nothing: the run carries on across it.
    Identity,
    /// The row joins the current run.
    Op(OpPayload),
    /// The row is a run of its own (a geometry transition).
    Alone(OpPayload),
    /// The row runs on the CPU at its position: the run closes before it.
    Cpu,
}

/// Place one table row in the plan. `None` is a row with no device arm here:
/// it stays on the CPU unless the table proves it writes nothing, so a row the
/// device does not know can split a run but never be skipped or reordered.
pub(super) fn place(
    row: &'static str,
    plan: Option<RowPlan>,
    adj: &DevelopSettings,
    cur: &mut ChainRun,
    runs: &mut Vec<ChainRun>,
    breaks_before: &mut Vec<&'static str>,
) {
    let plan = plan.unwrap_or_else(|| {
        if crate::op_table::rows_are_identity(row, row, adj) {
            RowPlan::Identity
        } else {
            RowPlan::Cpu
        }
    });
    match plan {
        RowPlan::Identity => {}
        RowPlan::Op(op) => cur.ops.push(op),
        RowPlan::Alone(op) => {
            boundary(cur, runs);
            runs.push(ChainRun {
                ops: vec![op],
                ..ChainRun::default()
            });
        }
        RowPlan::Cpu => {
            boundary(cur, runs);
            breaks_before.push(row);
        }
    }
}

pub struct ChainPlan {
    pub(super) runs: Vec<ChainRun>,
    pub(super) breaks_before: Vec<&'static str>,
}

impl ChainPlan {
    pub fn into_parts(self) -> (Vec<ChainRun>, Vec<&'static str>) {
        (self.runs, self.breaks_before)
    }
}

/// The regional support `(halo, alignment)` of the economic `runs` planned on
/// `canvas`: each op's own reach, summed in order. `None` when an engaged op
/// has no regional support. Noise reduction counts only its fine levels: the
/// regional cut binds it to its canvas (`ChainRun::bind_nr_canvas`) for the
/// quarter grid. Starved chroma takes its canvas's threshold
/// (`ChainRun::bind_starved_threshold`); before the whole canvas has measured
/// it, the first region measures it on its own rectangle and later regions
/// reuse it, so this row's region is not an exact crop of the whole frame.
pub(crate) fn economic_region_support(runs: &[ChainRun], canvas: (u32, u32)) -> Option<(u32, u32)> {
    let mut halo = 0_u32;
    let mut align = 1_u32;
    for op in runs.iter().flat_map(|run| run.ops.iter()) {
        let (reach, rows) = match op {
            OpPayload::DemosaicSharpen(scale) => {
                (super::ops::demosaic_sharpen::region_halo(*scale), 1)
            }
            OpPayload::CaptureSharpen { params, scale } => {
                (capture_sharpen_gpu::region_halo(params, *scale), 1)
            }
            OpPayload::Nr {
                luma,
                chroma,
                scale,
                ..
            } => nr_gpu::canvas_region_support(luma, chroma, *scale),
            OpPayload::LensProfile {
                terms, auto_scale, ..
            } => (
                terms.map_or(0, |terms| {
                    lens_gpu::remap_region_halo_with_auto_scale(canvas, terms, *auto_scale)
                }),
                1,
            ),
            OpPayload::LensCa { resolved, .. } => {
                (lens_gpu::remap_region_halo(canvas, *resolved), 1)
            }
            OpPayload::Defringe { scale, .. } => (defringe_gpu::auto_region_halo(*scale), 1),
            OpPayload::StarvedChroma { scale, .. } => starved_chroma_gpu::region_support(*scale),
            OpPayload::LensManualVignette(_)
            | OpPayload::FilmNegative(_)
            | OpPayload::WhiteBalance(_)
            | OpPayload::CameraProfile(_) => (0, 1),
            OpPayload::Masks(_)
            | OpPayload::Clarity { .. }
            | OpPayload::Dehaze { .. }
            | OpPayload::ContrastEqualizer(_)
            | OpPayload::Retouch(_)
            | OpPayload::ProfileLightness(_)
            | OpPayload::VibranceSaturation(_)
            | OpPayload::Hsl(_)
            | OpPayload::Calibration(_)
            | OpPayload::Colorist(_)
            | OpPayload::ColorGrading(_)
            | OpPayload::PointColor(_)
            | OpPayload::FilmSimulation(_)
            | OpPayload::Soften(_)
            | OpPayload::LensBlur(_)
            | OpPayload::Bloom(_)
            | OpPayload::Halation(_)
            | OpPayload::Anamorphic(_)
            | OpPayload::ProMist(_)
            | OpPayload::DarkOrton(_)
            | OpPayload::Crisp(_)
            | OpPayload::LightWrap(_)
            | OpPayload::Grain(_)
            | OpPayload::Sharpen { .. }
            | OpPayload::Orientation(_)
            | OpPayload::Transform(_)
            | OpPayload::OutputSharpen { .. }
            | OpPayload::Vignette(_)
            | OpPayload::ToneLog { .. }
            | OpPayload::ToneLogResolved { .. }
            | OpPayload::ChromaMap(_)
            | OpPayload::ChromaMapResolved(_)
            | OpPayload::CamOdt(_)
            | OpPayload::ProfileCurve(_)
            | OpPayload::DcpProfile(..)
            | OpPayload::ToneCurve(_)
            | OpPayload::PointCurves(_)
            | OpPayload::LocalCurves(_)
            | OpPayload::PostLut(_)
            | OpPayload::CurveInput(_)
            | OpPayload::CurveOutput(..) => return None,
        };
        halo = halo.checked_add(reach)?;
        align = super::plumbing::lcm(align, rows);
    }
    Some((halo, align))
}

/// The `(halo, alignment)` one op needs to develop a band of `canvas` exactly
/// as the full frame does, from the op's own resolved kernels. `None` for an
/// op that reads a frame-global statistic, a remote pixel or the whole canvas
/// (starved chroma's threshold and haze removal's ambient until given,
/// defringe, retouch, the glows, lens blur, geometry, the display analysis).
fn op_band_support(op: &OpPayload, canvas: (u32, u32)) -> Option<(u32, u32)> {
    Some(match op {
        OpPayload::DemosaicSharpen(scale) => (super::ops::demosaic_sharpen::region_halo(*scale), 1),
        OpPayload::CaptureSharpen { params, scale } => {
            (capture_sharpen_gpu::region_halo(params, *scale), 1)
        }
        OpPayload::Nr {
            luma,
            chroma,
            scale,
            ..
        } => nr_gpu::region_support(luma, chroma, *scale),
        OpPayload::LensProfile {
            terms, auto_scale, ..
        } => (
            terms.map_or(0, |terms| {
                lens_gpu::remap_region_halo_with_auto_scale(canvas, terms, *auto_scale)
            }),
            1,
        ),
        OpPayload::LensCa { resolved, .. } => (lens_gpu::remap_region_halo(canvas, *resolved), 1),
        OpPayload::Defringe { scale, .. } => (defringe_gpu::auto_region_halo(*scale), 1),
        OpPayload::StarvedChroma {
            scale,
            threshold: starved_chroma_gpu::ThresholdSource::Given(_),
            ..
        } => starved_chroma_gpu::region_support(*scale),
        OpPayload::Clarity {
            params,
            mode,
            scale,
            ..
        } => clarity_bands::region_support(params.texture, params.clarity, *mode, *scale, canvas)?,
        OpPayload::Dehaze {
            amount,
            scale,
            ambient,
            ..
        } => dehaze_gpu::region_support(
            *amount,
            *scale,
            canvas,
            matches!(ambient, dehaze_gpu::AmbientSource::Given(_)),
        )?,
        OpPayload::ContrastEqualizer(payload) => (contrast_equalizer_gpu::region_halo(*payload), 1),
        OpPayload::Hsl(payload) => hsl_gpu::region_support(payload),
        OpPayload::Masks(plan) => plan.region_support(canvas)?,
        OpPayload::LightWrap(p) => p.region_support(canvas)?,
        OpPayload::ProMist(p) | OpPayload::DarkOrton(p) | OpPayload::Crisp(p) => {
            p.region_support(canvas)
        }
        OpPayload::Sharpen {
            params,
            scale,
            route: NativeDetailRoute::Standard,
            ..
        } => (sharpen_gpu::region_halo(params, *scale), 1),
        // The tier material is composed pointwise at the canvas coordinate.
        OpPayload::Sharpen {
            route: NativeDetailRoute::Material(material),
            ..
        } => {
            if (material.width, material.height) != canvas {
                return None;
            }
            (0, 1)
        }
        OpPayload::OutputSharpen { params, scale } => {
            output_sharpen_gpu::region_support(params, *scale)
        }
        OpPayload::LensManualVignette(_)
        | OpPayload::FilmNegative(_)
        | OpPayload::WhiteBalance(_)
        | OpPayload::CameraProfile(_)
        | OpPayload::ProfileLightness(_)
        | OpPayload::VibranceSaturation(_)
        | OpPayload::Calibration(_)
        | OpPayload::Colorist(_)
        | OpPayload::ColorGrading(_)
        | OpPayload::PointColor(_)
        | OpPayload::FilmSimulation(_)
        | OpPayload::Vignette(_)
        | OpPayload::Grain(_)
        | OpPayload::ProfileCurve(_)
        | OpPayload::PointCurves(_)
        | OpPayload::ToneCurve(_)
        | OpPayload::PostLut(_)
        | OpPayload::DcpProfile(..)
        | OpPayload::CurveInput(_)
        | OpPayload::CurveOutput(..)
        | OpPayload::CamOdt(_)
        | OpPayload::ToneLogResolved { .. }
        | OpPayload::ChromaMapResolved(_) => (0, 1),
        // These run whole (including native sharpening capture, which publishes
        // full-canvas detail planes for lower preview tiers).
        OpPayload::StarvedChroma {
            threshold: starved_chroma_gpu::ThresholdSource::Measure(_),
            ..
        }
        | OpPayload::Sharpen {
            route: NativeDetailRoute::Capture(_),
            ..
        }
        | OpPayload::Retouch(_)
        | OpPayload::Soften(_)
        | OpPayload::LensBlur(_)
        | OpPayload::Bloom(_)
        | OpPayload::Halation(_)
        | OpPayload::Anamorphic(_)
        | OpPayload::Orientation(_)
        | OpPayload::Transform(_)
        | OpPayload::ToneLog { .. }
        | OpPayload::ChromaMap(_)
        | OpPayload::LocalCurves(_) => return None,
    })
}

/// Whether the economic planner walks the rows of a canvas: under 4 px a side
/// it plans nothing, and every engaged row runs on the CPU.
pub(crate) fn plans_canvas(width: u32, height: u32) -> bool {
    width >= 4 && height >= 4 && width * height > 0
}

/// Build ordered runs for the economic cut and, when requested, clarity/dehaze
/// and the middle tail, walking the table rows in order. An engaged CPU row
/// both closes the current run and enters `breaks_before`, keeping execution
/// order and resident invalidation driven by one plan.
fn plan_economic_with_tail(
    adj: &DevelopSettings,
    ctx: &EconomicCtx,
    include_tail: bool,
) -> ChainPlan {
    let scale = DetailScale::from_factor(ctx.detail_scale);
    // Geometry resolves on the canvas (lens centre, fill zoom, vignette
    // centre); a regional run then binds the canvas window its buffer is cut
    // from (`ChainRun::bind_canvas_window`), so each pixel sits at its canvas
    // coordinate. A full frame is its own canvas.
    let (width, height) = ctx.frame.canvas();
    let mut runs: Vec<ChainRun> = Vec::new();
    let mut breaks_before = Vec::new();
    let mut cur = ChainRun::default();
    if !plans_canvas(width, height) {
        return ChainPlan {
            runs,
            breaks_before,
        };
    }

    for (_, op) in crate::op_table::rows_of(Cut::Economic) {
        let plan = economic_row(op.name, adj, ctx, scale, (width, height));
        place(op.name, plan, adj, &mut cur, &mut runs, &mut breaks_before);
    }

    if include_tail {
        for (_, op) in crate::op_table::rows_of(Cut::ClarityDehaze) {
            let plan = clarity_dehaze_row(op.name, adj, scale);
            place(op.name, plan, adj, &mut cur, &mut runs, &mut breaks_before);
        }

        let geometry = super::middle_tail::GeometryCtx {
            exif_orientation: ctx.exif_orientation,
            width,
            height,
            native: ctx.frame.native(),
        };
        super::middle_tail::append(
            adj,
            scale,
            &mut cur,
            &mut runs,
            &mut breaks_before,
            super::middle_tail::AppendCtx {
                geometry: Some(geometry),
                sharpening_route: NativeDetailRoute::Standard,
                stop: super::middle_tail::Stop::Complete,
            },
        );
    }

    boundary(&mut cur, &mut runs);
    ChainPlan {
        runs,
        breaks_before,
    }
}

/// The device arm of one Economic row. `None` = no arm for this row.
fn economic_row(
    row: &str,
    adj: &DevelopSettings,
    ctx: &EconomicCtx,
    scale: DetailScale,
    (width, height): (u32, u32),
) -> Option<RowPlan> {
    match row {
        "demosaic_sharpen" => {
            if ctx.demosaic_sharpen {
                return Some(RowPlan::Op(OpPayload::DemosaicSharpen(scale)));
            }
        }
        "capture_sharpen_early" => {
            if adj.capture_sharpen.early_pipeline {
                let params = CaptureSharpenParams::from_settings(&adj.capture_sharpen);
                if !crate::operators::detail::capture_sharpen::is_identity(&params) {
                    return Some(RowPlan::Op(OpPayload::CaptureSharpen { params, scale }));
                }
            }
        }
        // noise_reduction — mirrors nr_gpu::try_apply_preview_stage2 (same
        // sensor noise model, same plans).
        "noise_reduction" => {
            if noise_reduction::plan(&adj.noise_reduction, &adj.color_noise_reduction, scale)
                .is_some()
            {
                return Some(RowPlan::Op(OpPayload::Nr {
                    luma: adj.noise_reduction.clone(),
                    chroma: adj.color_noise_reduction.clone(),
                    scale,
                    noise: SensorNoise::for_frame(
                        ctx.camera_make,
                        ctx.camera_model,
                        ctx.iso,
                        ctx.sensor_to_buffer,
                    ),
                    canvas: None,
                }));
            }
        }
        // lens_profile — mirrors lens_gpu::try_apply_preview_profile: resolved
        // profile + enable flag, develop-time scales, identity filters.
        "lens_profile" => {
            if let Some(profile) = ctx
                .lens_profile
                .filter(|_| adj.lens_corrections.enable_profile_corrections)
            {
                let lc = &adj.lens_corrections;
                let vignetting = lens_gpu::resolve_vignette(profile, lc);
                let (distortion, lateral_ca) = profile.remap_models(lc);
                let terms = lens::resolved_remap_terms(
                    width as usize,
                    height as usize,
                    distortion,
                    lateral_ca,
                );
                if vignetting.is_some() || terms.is_some() {
                    return Some(RowPlan::Op(OpPayload::LensProfile {
                        vignetting,
                        terms,
                        auto_scale: lc.auto_scale,
                        window: None,
                    }));
                }
            }
        }
        "lens_manual_vignette" => {
            if let Some(payload) =
                lens_vignette_gpu::resolve(&adj.lens_corrections.manual, width, height)
            {
                return Some(RowPlan::Op(OpPayload::LensManualVignette(payload)));
            }
        }
        // lens_distortion_ca — engagement mirrors the operator's `nothing`
        // identity guard (manual sliders only).
        "lens_distortion_ca" => {
            if !crate::op_table::CHROMATIC_ABERRATION_DISABLED {
                let manual = &adj.lens_corrections.manual;
                let ca = &adj.lens_corrections.chromatic_aberration;
                // Parametric terms: identical to what the CPU op resolves
                // (dims-only read of the image).
                let probe = LinearImage {
                    width,
                    height,
                    pixels: Vec::new(),
                };
                if let Some(terms) = lens::manual_remap_terms(&probe, manual, ca) {
                    return Some(RowPlan::Op(OpPayload::LensCa {
                        resolved: terms,
                        window: None,
                    }));
                }
            }
        }
        "film_negative" => {
            if let Some(kernel) = film_negative::resolve(&adj.film_negative) {
                return Some(RowPlan::Op(OpPayload::FilmNegative(kernel)));
            }
        }
        "white_balance" => {
            if let Some(payload) = white_balance_gpu::resolve_with_white(
                adj.temperature,
                adj.tint,
                ctx.as_shot_cct,
                ctx.as_shot_tint,
                ctx.capture_white,
                crate::op_table::camera_hue_sat(adj, ctx.camera_hue_sat),
            ) {
                return Some(RowPlan::Op(OpPayload::WhiteBalance(payload)));
            }
        }
        "camera_profile_baseline" => {
            match camera_profile_gpu::resolve(baseline_from_profile(&adj.camera_profile)) {
                camera_profile_gpu::Resolution::Identity => {}
                camera_profile_gpu::Resolution::Gpu(payload) => {
                    return Some(RowPlan::Op(OpPayload::CameraProfile(payload)));
                }
            }
        }
        // starved_chroma — resident.
        "starved_chroma" => {
            if let Some(admission) = ctx.starved_chroma {
                return Some(RowPlan::Op(OpPayload::StarvedChroma {
                    admission: admission.clone(),
                    scale,
                    threshold: starved_chroma_gpu::ThresholdSource::Measure(Default::default()),
                }));
            }
        }
        // defringe — mirrors defringe_gpu::try_apply_preview_stage2.
        "defringe" => {
            let (purple, green) = hue_bands(&adj.lens_corrections.defringe);
            let automatic = crate::operators::detail::defringe::auto_enabled(adj);
            if automatic || purple.is_some() || green.is_some() {
                return Some(RowPlan::Op(OpPayload::Defringe {
                    settings: adj.lens_corrections.defringe,
                    automatic,
                    scale,
                    window: None,
                }));
            }
        }
        _ => return None,
    }
    Some(RowPlan::Identity)
}

/// The device arm of one ClarityDehaze row. `None` = no arm for this row.
fn clarity_dehaze_row(row: &str, adj: &DevelopSettings, scale: DetailScale) -> Option<RowPlan> {
    match row {
        "lc_texture_clarity" => {
            if let Some(params) = crate::op_table::clarity_params(adj) {
                return Some(RowPlan::Op(OpPayload::Clarity {
                    params,
                    mode: adj.clarity_mode,
                    scale,
                    window: None,
                }));
            }
        }
        "lc_dehaze" => {
            if let Some(amount) = crate::op_table::dehaze_amount(adj) {
                return Some(RowPlan::Op(OpPayload::Dehaze {
                    amount,
                    scale,
                    window: None,
                    ambient: dehaze_gpu::AmbientSource::Measure(Default::default()),
                }));
            }
        }
        _ => return None,
    }
    Some(RowPlan::Identity)
}

pub(crate) fn plan_economic_with_breaks(adj: &DevelopSettings, ctx: &EconomicCtx) -> ChainPlan {
    plan_economic_with_tail(adj, ctx, false)
}

pub fn plan_economic(adj: &DevelopSettings, ctx: &EconomicCtx) -> Vec<ChainRun> {
    plan_economic_with_tail(adj, ctx, false).runs
}

/// Plan the (single) run of the `Cut::ClarityDehaze` cut, its rows in table order.
/// Engagement mirrors the solo carve-outs (both product modes, solo-positive
/// clarity, activity thresholds).
pub fn plan_clarity_dehaze(adj: &DevelopSettings, scale: DetailScale) -> ChainRun {
    let mut run = ChainRun::default();
    for (_, op) in crate::op_table::rows_of(Cut::ClarityDehaze) {
        match clarity_dehaze_row(op.name, adj, scale) {
            Some(RowPlan::Op(payload)) => run.ops.push(payload),
            Some(_) => {}
            // One run cannot reach across a row the device does not know.
            None if crate::op_table::rows_are_identity(op.name, op.name, adj) => {}
            None => break,
        }
    }
    run
}

pub fn plan_export_tail(adj: &DevelopSettings, ctx: &EconomicCtx) -> ChainPlan {
    plan_economic_with_tail(adj, ctx, true)
}

pub(crate) use super::middle_tail::plan_after_point_color as plan_middle_tail_after_point_color;
pub(crate) use super::middle_tail::plan_before_colorist as plan_middle_tail_before_colorist;
pub(crate) use super::middle_tail::plan_before_colour_rows as plan_middle_tail_before_colour_rows;
pub(crate) use super::middle_tail::plan_before_masks as plan_middle_tail_before_masks;
pub(crate) use super::middle_tail::plan_before_point_color as plan_middle_tail_before_point_color;

/// Geometry-only runs that carry a mask selection plane from the Masks row to
/// the display seam through the kernels the frame took. `None` = one stage has
/// no device arm (upright-needs-pixels): the caller runs the CPU
/// kernels for every plane, so no selection mixes two implementations.
pub(crate) fn plan_selection_geometry(
    orientation: Option<u16>,
    transform: &redlnx_common::TransformSettings,
    width: u32,
    height: u32,
    scale: crate::operators::detail::DetailScale,
    native: Option<(u32, u32)>,
) -> Option<Vec<ChainRun>> {
    let mut runs = Vec::new();
    let (mut width, mut height) = (width, height);
    if let Some(payload) = orientation_gpu::resolve(orientation, width, height) {
        (width, height) = payload.output_dimensions();
        runs.push(ChainRun {
            ops: vec![OpPayload::Orientation(payload)],
            ..ChainRun::default()
        });
    }
    match transform_gpu::resolve(transform, width, height, scale, native) {
        transform_gpu::Resolution::Identity => {}
        transform_gpu::Resolution::Gpu(payload) => runs.push(ChainRun {
            ops: vec![OpPayload::Transform(Box::new(payload))],
            ..ChainRun::default()
        }),
        transform_gpu::Resolution::Cpu => return None,
    }
    Some(runs)
}

pub use super::middle_tail::{
    GeometryCtx, plan as plan_middle_tail, plan_with_geometry as plan_middle_tail_with_geometry,
    plan_with_sharpening as plan_middle_tail_with_sharpening,
};

/// The display tail as one run. It opens with ToneLog when tone levers are
/// engaged, with the ChromaMap-only row when only the scene-chroma lever is,
/// otherwise at the CAM ODT. Identity rows are left out: a row absent from
/// `tables` is identity on this profile, and so is its CPU row.
///
/// The CAM ODT always writes (exposure+contrast drive its J axis), so the run
/// is never empty. `odt` comes from the caller's resolved
/// `display_domain::DisplayTailTarget`, the same one the CPU fallback takes, so
/// both arms close on the same primaries.
pub fn plan_display_tail(
    params: tone_log_gpu::ToneLogParams,
    curve: &UnifiedToneCurve,
    chroma_scale: ChromaScaleParams,
    tables: &DisplayCurveTables,
    post_luts: &[PostLut],
    odt: OutputProfile,
    local_curves: Option<&crate::operators::curve::local::Stack>,
) -> ChainRun {
    let mut ops = Vec::new();
    match tone_log_gpu::resolve(params) {
        Some(tone_log) => ops.push(OpPayload::ToneLog {
            tone_log,
            chroma_scale: Box::new(chroma_scale),
            analysed: None,
        }),
        None if chroma_scale.is_active() => {
            ops.push(OpPayload::ChromaMap(Box::new(chroma_scale)));
        }
        None => {}
    }
    ops.push(OpPayload::CamOdt(cam_odt_gpu::resolve_owned(curve, odt)));
    ops.extend(display_seam_ops(tables, post_luts, odt, local_curves));
    ChainRun {
        ops,
        ..ChainRun::default()
    }
}

/// The regional display tail: [`plan_display_tail`] with the ToneLog/chroma
/// analysis resolved by the caller on the full canvas and sliced to the
/// region. The EIGF, frame anchor and chroma plane are never derived from the
/// region itself.
pub fn plan_display_tail_resolved(
    params: tone_log_gpu::ToneLogParams,
    analysis: tone_log_gpu::ResolvedAnalysis,
    curve: &UnifiedToneCurve,
    tables: &DisplayCurveTables,
    post_luts: &[PostLut],
    odt: OutputProfile,
    local_curves: Option<&crate::operators::curve::local::Stack>,
) -> ChainRun {
    let mut ops = Vec::new();
    match tone_log_gpu::resolve(params) {
        Some(tone_log) => ops.push(OpPayload::ToneLogResolved {
            tone_log,
            analysis: Box::new(analysis),
        }),
        None => {
            if let Some(scales) = analysis.chroma_scales {
                ops.push(OpPayload::ChromaMapResolved(scales));
            }
        }
    }
    ops.push(OpPayload::CamOdt(cam_odt_gpu::resolve_owned(curve, odt)));
    ops.extend(display_seam_ops(tables, post_luts, odt, local_curves));
    ChainRun {
        ops,
        ..ChainRun::default()
    }
}

pub fn plan_post_lut(post_luts: &[PostLut]) -> ChainRun {
    let ops = post_lut_gpu::any_engaged(post_luts)
        .then(|| OpPayload::PostLut(post_luts.to_vec()))
        .into_iter()
        .collect();
    ChainRun {
        ops,
        ..ChainRun::default()
    }
}

/// The seam past the CAM ODT, in the order `apply_display_referred_seam` runs
/// it. Shared by the planner and by the caller that has to know which CPU rows
/// the run stood in for.
pub(super) fn display_seam_ops(
    tables: &DisplayCurveTables,
    post_luts: &[PostLut],
    odt: OutputProfile,
    local_curves: Option<&crate::operators::curve::local::Stack>,
) -> Vec<OpPayload> {
    let mut ops = Vec::with_capacity(4);
    if let Some(look) = &tables.dcp
        && (look.table.is_some() || !look.tone_curve.is_empty())
    {
        ops.push(OpPayload::DcpProfile(look.clone(), odt));
    }
    let local_curves = local_curves.filter(|stack| stack.is_active());
    let active = tables.profile.is_some()
        || tables.tone.is_some()
        || tables.point.is_some()
        || local_curves.is_some();
    if active {
        ops.push(OpPayload::CurveInput(
            crate::operators::curve::matrices(odt).0,
        ));
    }
    if let Some(profile) = tables.profile.clone() {
        ops.push(OpPayload::ProfileCurve(Box::new(profile)));
    }
    if let Some(tone) = tables.tone.clone() {
        ops.push(OpPayload::ToneCurve(tone));
    }
    if let Some(point) = tables.point.clone() {
        ops.push(OpPayload::PointCurves(Box::new(point)));
    }
    if let Some(stack) = local_curves {
        let mut stack = stack.clone();
        stack.luma = crate::operators::curve::LUMA;
        ops.push(OpPayload::LocalCurves(stack));
    }
    if active {
        let identity = UnifiedToneCurve::build(
            &crate::operators::colour::tone_curve_unified::ToneCurveParams::NEUTRAL,
            true,
        )
        .with_rendered_source(true);
        ops.push(OpPayload::CurveOutput(
            crate::operators::curve::return_to_working(odt),
            cam_odt_gpu::resolve_owned(&identity, odt),
        ));
    }
    if post_lut_gpu::any_engaged(post_luts) {
        ops.push(OpPayload::PostLut(post_luts.to_vec()));
    }
    ops
}

pub fn try_apply_cam_odt(
    image: &mut LinearImage,
    curve: &UnifiedToneCurve,
    chroma_scales: Option<&[f32]>,
    odt: OutputProfile,
) -> (bool, ChainTimings, GpuRoutingReason) {
    let Some(ctx) = context::current() else {
        let reason = if context::external_compute_paused() {
            GpuRoutingReason::AdmissionRefused
        } else {
            GpuRoutingReason::NoDevice
        };
        record_routing(reason, "cam-odt");
        return (false, ChainTimings::default(), reason);
    };
    match cam_odt_gpu::apply_linear(&ctx, image, curve, chroma_scales, odt) {
        Ok(timings) => {
            record_routing(GpuRoutingReason::GpuPlanned, "cam-odt");
            (true, timings, GpuRoutingReason::GpuPlanned)
        }
        Err(err) => {
            record_routing(GpuRoutingReason::GpuErrorFallback, "cam-odt");
            log_gpu_failure("cam-odt", &err);
            (
                false,
                ChainTimings::default(),
                GpuRoutingReason::GpuErrorFallback,
            )
        }
    }
}

/// Execute one run resident: one upload, every op in pipeline order, one
/// readback into `image`. Only that readback writes `image`, so on error it is
/// untouched and the caller re-runs the whole run on the CPU rows.
pub fn execute_run(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
) -> Result<ChainTimings, String> {
    let mut timings = ChainTimings::default();
    if run.is_empty() || image.pixels.is_empty() {
        return Ok(timings);
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    timings.upload = t.elapsed();
    execute_owned(ctx, image, run, gpu_img, timings).map(|(timings, _)| timings)
}

fn execute_owned(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    frame: GpuImage,
    mut timings: ChainTimings,
) -> Result<(ChainTimings, GpuImage), String> {
    match run.ops.as_slice() {
        [OpPayload::Orientation(payload)] => {
            let started = Instant::now();
            let frame = orientation_gpu::apply_resident(ctx, frame, *payload)?;
            timings.ops = started.elapsed();
            download_transition(ctx, image, &frame, &mut timings)?;
            Ok((timings, frame))
        }
        [OpPayload::Transform(payload)] => {
            let started = Instant::now();
            let frame = transform_gpu::apply_resident(ctx, frame, payload)?;
            timings.ops = started.elapsed();
            download_transition(ctx, image, &frame, &mut timings)?;
            Ok((timings, frame))
        }
        _ => {
            let timings = execute_on(ctx, image, run, &frame, timings)?;
            Ok((timings, frame))
        }
    }
}

fn execute_owned_cancellable(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    frame: GpuImage,
    timings: ChainTimings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<(ChainTimings, GpuImage)>, String> {
    if should_abort() {
        return Ok(None);
    }
    if run.output_dimensions().is_some() {
        return execute_owned(ctx, image, run, frame, timings).map(Some);
    }
    execute_on_cancellable(ctx, image, run, &frame, timings, should_abort)
        .map(|outcome| outcome.map(|timings| (timings, frame)))
}

/// Every op of a run on `frame`, left on the device: a geometry payload hands
/// back its new frame, every other run writes `frame` in place. `Ok(None)` =
/// cancelled between two ops.
pub(crate) fn execute_resident(
    ctx: &GpuContext,
    run: &ChainRun,
    frame: GpuImage,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<(GpuImage, Duration)>, String> {
    let started = Instant::now();
    match run.ops.as_slice() {
        [OpPayload::Orientation(payload)] => orientation_gpu::apply_resident(ctx, frame, *payload)
            .map(|frame| Some((frame, started.elapsed()))),
        [OpPayload::Transform(payload)] => transform_gpu::apply_resident(ctx, frame, payload)
            .map(|frame| Some((frame, started.elapsed()))),
        _ => Ok(apply_run_ops_cancellable(ctx, &frame, run, should_abort)?.map(|ops| (frame, ops))),
    }
}

fn download_transition(
    ctx: &GpuContext,
    image: &mut LinearImage,
    frame: &GpuImage,
    timings: &mut ChainTimings,
) -> Result<(), String> {
    let mut output = LinearImage {
        width: frame.width,
        height: frame.height,
        pixels: vec![[0.0; 3]; (frame.width as usize) * (frame.height as usize)],
    };
    crate::phase_marks::mark("gpu_transition_allocated");
    let readback = frame.download_into(ctx, &mut output)?;
    timings.readback_wait = readback.wait;
    timings.readback_copy = readback.copy;
    *image = output;
    crate::phase_marks::mark("gpu_transition_committed");
    Ok(())
}

fn execute_on(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    gpu_img: &GpuImage,
    mut timings: ChainTimings,
) -> Result<ChainTimings, String> {
    timings.ops = apply_run_ops(ctx, gpu_img, run)?;

    let readback = gpu_img.download_into(ctx, image)?;
    timings.readback_wait = readback.wait;
    timings.readback_copy = readback.copy;
    Ok(timings)
}

fn execute_on_cancellable(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    gpu_img: &GpuImage,
    mut timings: ChainTimings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<ChainTimings>, String> {
    let Some(ops) = apply_run_ops_cancellable(ctx, gpu_img, run, should_abort)? else {
        return Ok(None);
    };
    timings.ops = ops;
    if should_abort() {
        return Ok(None);
    }
    let readback = gpu_img.download_into(ctx, image)?;
    timings.readback_wait = readback.wait;
    timings.readback_copy = readback.copy;
    Ok(Some(timings))
}

/// What [`execute_banded`] ran: its leading `count` ops, their timings, and
/// the error that stopped it, if one did. The image holds the result of
/// exactly those ops: a segment writes it back only once all its bands ran.
struct Banded {
    count: usize,
    timings: ChainTimings,
    error: Option<String>,
}

/// A run larger than the device holds, on horizontal bands. Each band carries
/// its ops' halo and writes back only its interior, so every pixel sees its
/// full-frame neighbourhood. Frame-global statistics (dehaze ambient, starved
/// chroma threshold, ToneLog/chroma analysis, the statistics the mask layers
/// read) are resolved on the whole frame first. Bands stop before an op that
/// needs the whole frame; the caller skips the rows that ran. Band height =
/// what `budget` holds at the ops' largest per-row need. `None` = cancelled.
fn execute_banded(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    budget: u64,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Banded> {
    use redlnx_common::resource_budget::need;
    let canvas = (image.width, image.height);
    let mut ops = run.ops.clone();
    let mut timings = ChainTimings::default();
    let mut spare = Vec::new();
    let mut done = 0;
    while done < ops.len() {
        let analysis = match resolve_frame_global(ctx, image, &mut ops[done], budget) {
            Ok(Some(analysis)) => analysis,
            Ok(None) => break,
            Err(error) => {
                return Some(Banded {
                    count: done,
                    timings,
                    error: Some(error),
                });
            }
        };
        let resident: u64 = analysis.as_ref().map_or(0, |analysis| {
            analysis
                .ev
                .iter()
                .chain(&analysis.chroma)
                .chain(analysis.coarse.as_ref().map(|coarse| &coarse.plane.buffer))
                .chain(analysis.context.as_ref().map(|context| &context.buffer))
                .map(wgpu::Buffer::size)
                .sum()
        }) + ops
            .iter()
            .map(|op| match op {
                OpPayload::Masks(plan) => plan.mapped_bytes(),
                _ => 0,
            })
            .sum::<u64>();
        let budget = budget.saturating_sub(resident);
        // Each op adds its reach and may raise the bytes of a band row; a
        // segment closes once its halo would take more than half of every
        // band. One op alone may take all but a row. What an op uploads whole
        // into every band (its rasters) comes off the budget once.
        let mut support = (0_u32, 1_u32);
        let mut row_bytes = need::bytes(need::CHAIN, canvas.0, 1);
        let mut fixed = 0_u64;
        let mut count = 0;
        for op in &ops[done..] {
            let Some((reach, align)) = op_band_support(op, canvas) else {
                break;
            };
            let next_fixed = fixed.max(op_fixed_bytes(op));
            let next_row_bytes = row_bytes.max(op_row_bytes(op, canvas));
            let rows = band_rows(budget.saturating_sub(next_fixed), next_row_bytes);
            let next = (
                support.0.saturating_add(reach),
                super::plumbing::lcm(support.1, align),
            );
            let limit = if count == 0 {
                rows.saturating_sub(1)
            } else {
                rows / 2
            };
            if next.0.saturating_mul(2).saturating_add(next.1) > limit {
                break;
            }
            support = next;
            fixed = next_fixed;
            row_bytes = next_row_bytes;
            count += 1;
        }
        // Keep atomic spans (`film_sim..=masks`, `tone/chroma..=cam_odt`,
        // `dcp/curve_input..=curve_output`) intact within one segment so no
        // band boundary drops kept colours, chroma scales or the curve domain.
        while count > 0
            && let Some(span) = atomic_span_covering(&ops, done + count)
        {
            count = span.start.saturating_sub(done);
        }
        if count == 0 {
            break;
        }
        let segment = ChainRun {
            ops: ops[done..done + count].to_vec(),
            ..ChainRun::default()
        };
        match run_bands(
            ctx,
            image,
            &segment,
            support,
            band_rows(budget.saturating_sub(fixed), row_bytes),
            analysis.as_ref(),
            &mut spare,
            should_abort,
        ) {
            Ok(Some(band_timings)) => timings.accumulate(band_timings),
            Ok(None) => return None,
            Err(error) => {
                return Some(Banded {
                    count: done,
                    timings,
                    error: Some(error),
                });
            }
        }
        done += count;
    }
    Some(Banded {
        count: done,
        timings,
        error: None,
    })
}

/// The rows of a band that `budget` holds at `row_bytes` a row.
fn band_rows(budget: u64, row_bytes: u64) -> u32 {
    u32::try_from(budget / row_bytes.max(1)).unwrap_or(u32::MAX)
}

/// The bytes one row of `canvas` takes in a band of `op`: its declared peak
/// less what it uploads whole into every band ([`op_fixed_bytes`]), spread
/// over the canvas rows.
fn op_row_bytes(op: &OpPayload, (width, height): (u32, u32)) -> u64 {
    op_scratch_bytes(op, width, height).map_or(0, |bytes| {
        bytes
            .saturating_sub(op_fixed_bytes(op))
            .div_ceil(u64::from(height.max(1)))
    })
}

/// Whether bands can start at `op`: it has a band support, or the frame
/// statistic it reads is resolved on the whole frame first
/// ([`resolve_frame_global`]).
fn bands_from(op: &OpPayload, canvas: (u32, u32)) -> bool {
    match op {
        OpPayload::Dehaze {
            amount,
            ambient: dehaze_gpu::AmbientSource::Measure(_),
            ..
        } if *amount >= 0.0 => true,
        OpPayload::StarvedChroma {
            threshold: starved_chroma_gpu::ThresholdSource::Measure(_),
            ..
        } => true,
        OpPayload::ToneLog { .. } | OpPayload::ChromaMap(_) => true,
        OpPayload::Masks(plan) if plan.measurable(canvas) => true,
        _ => op_band_support(op, canvas).is_some(),
    }
}

/// Resolve the frame-global statistic `op` reads on the whole frame: the
/// ambient is given to the op, the analysis stays on the device for the bands
/// to crop, the mask row maps what its layers measured
/// ([`super::ops::masks::measure_resident`]). `None` = the whole frame does
/// not fit to resolve it, or no analysis lets its row go in bands.
fn resolve_frame_global(
    ctx: &GpuContext,
    image: &LinearImage,
    op: &mut OpPayload,
    budget: u64,
) -> Result<Option<Option<tone_log_gpu::ResidentAnalysis>>, String> {
    use redlnx_common::resource_budget::need;
    let canvas = (image.width, image.height);
    let fits = |per_pixel| need::bytes(per_pixel, image.width, image.height) <= budget;
    let empty = || tone_log_gpu::ResolvedAnalysis {
        ev_map: None,
        anchor: 0.0,
        chroma_scales: None,
        stats: None,
        coarse: None,
        context: None,
    };
    match op {
        OpPayload::Dehaze {
            amount,
            scale,
            ambient: ambient @ dehaze_gpu::AmbientSource::Measure(_),
            ..
        } if *amount >= 0.0 => {
            if !fits(dehaze_gpu::MEASURE_BYTES_PER_PIXEL) {
                return Ok(None);
            }
            let frame = GpuImage::upload(ctx, image)?;
            let measured = dehaze_gpu::measure_ambient_resident(ctx, &frame, *scale)?;
            // Published as the whole-frame run would: the preview's checkpoint
            // carries it for the regions of its tier.
            if let dehaze_gpu::AmbientSource::Measure(sink) = ambient {
                sink.publish(measured);
            }
            *ambient = dehaze_gpu::AmbientSource::Given(measured);
            Ok(Some(None))
        }
        OpPayload::StarvedChroma {
            scale,
            threshold: threshold @ starved_chroma_gpu::ThresholdSource::Measure(_),
            ..
        } => {
            if !fits(starved_chroma_gpu::MEASURE_BYTES_PER_PIXEL) {
                return Ok(None);
            }
            let frame = GpuImage::upload(ctx, image)?;
            let measured = starved_chroma_gpu::measure_threshold_resident(ctx, &frame, *scale)?;
            // Published as the whole-frame run would: the preview keeps it on
            // the base for the regions of its canvas.
            if let starved_chroma_gpu::ThresholdSource::Measure(sink) = threshold {
                sink.publish(measured.clone());
            }
            *threshold = starved_chroma_gpu::ThresholdSource::Given(measured);
            Ok(Some(None))
        }
        OpPayload::ToneLog {
            tone_log,
            chroma_scale,
            ..
        } => {
            if !fits(tone_log_gpu::analyse_bytes_per_pixel(tone_log.params())) {
                return Ok(None);
            }
            let payload = *tone_log;
            let frame = GpuImage::upload(ctx, image)?;
            let analysis =
                tone_log_gpu::analyse_resident(ctx, &frame, payload.params(), **chroma_scale)?;
            *op = OpPayload::ToneLogResolved {
                tone_log: payload,
                analysis: Box::new(empty()),
            };
            Ok(Some(Some(analysis)))
        }
        OpPayload::ChromaMap(chroma_scale) => {
            if !fits(tone_log_gpu::ANALYSE_BYTES_PER_PIXEL) {
                return Ok(None);
            }
            let frame = GpuImage::upload(ctx, image)?;
            let chroma = tone_log_gpu::chroma_map_resident(ctx, &frame, **chroma_scale)?;
            *op = OpPayload::ChromaMapResolved(tone_log_gpu::ResolvedPlane::Host(Vec::new()));
            Ok(Some(Some(tone_log_gpu::ResidentAnalysis {
                ev: None,
                anchor: 0.0,
                chroma,
                stats: None,
                coarse: None,
                context: None,
            })))
        }
        OpPayload::Masks(plan) if plan.region_support(canvas).is_none() => {
            use super::ops::masks::ToneReference;
            if !plan.measurable(canvas) || plan.analysis_bytes(image.width, image.height) > budget {
                return Ok(None);
            }
            // Kept as the whole-frame run would: the preview's checkpoint
            // carries a capturing row's measures for the regions of its tier.
            let capture = match &plan.tone_reference {
                ToneReference::Capture(capture) => std::sync::Arc::clone(capture),
                ToneReference::Measure | ToneReference::Mapped(_) => std::sync::Arc::default(),
            };
            // Every measured layer edits its own copy of the same frame: one
            // upload copied on the device where the budget holds the extra
            // frame, an upload per layer otherwise.
            let shared = (plan.measured_layers() > 1
                && plan.analysis_bytes(image.width, image.height)
                    + need::bytes(need::FRAME, image.width, image.height)
                    <= budget)
                .then(|| GpuImage::upload(ctx, image))
                .transpose()?;
            super::ops::masks::measure_resident(
                ctx,
                &|| match &shared {
                    Some(frame) => frame.copy_checked(ctx, frame.width, frame.height),
                    None => GpuImage::upload(ctx, image),
                },
                plan,
                &capture,
            )?;
            plan.tone_reference = ToneReference::Mapped(capture);
            Ok(Some(None))
        }
        _ => Ok(Some(None)),
    }
}

/// One banded segment: every op of `run` can carry a band of `rows` rows with
/// `support`. Bands read the image as the segment found it and write `spare`,
/// which becomes the image once every band ran: a failed band leaves the
/// image as it was. Every row is written, so `spare` holds no copy of it.
#[allow(clippy::too_many_arguments)]
fn run_bands(
    ctx: &GpuContext,
    image: &mut LinearImage,
    run: &ChainRun,
    (halo, align): (u32, u32),
    rows: u32,
    analysis: Option<&tone_log_gpu::ResidentAnalysis>,
    spare: &mut Vec<[f32; 3]>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<ChainTimings>, String> {
    let (width, height) = (image.width, image.height);
    let step = rows.saturating_sub(halo.saturating_mul(2).saturating_add(align));
    if run.is_empty() || step == 0 {
        return Err(format!("{rows} rows cannot carry a {halo}-row halo"));
    }
    let offset = |y: u32| y as usize * width as usize;
    spare.resize(image.pixels.len(), [0.0; 3]);
    let mut timings = ChainTimings::default();
    let mut written = 0;
    while written < height {
        let end = written.saturating_add(step).min(height);
        let top = written.saturating_sub(halo) / align * align;
        let bottom = end.saturating_add(halo).min(height);
        let region = FrameRegion::new(0, top, width, bottom - top);
        let mut band = LinearImage {
            width,
            height: bottom - top,
            pixels: image.pixels[offset(top)..offset(bottom)].to_vec(),
        };
        let mut band_run = run.clone();
        band_run.bind_canvas_window((width, height), region);
        if let Some(analysis) = analysis {
            crop_analysis(ctx, &mut band_run, analysis, width, region)?;
        }
        let started = Instant::now();
        let frame = GpuImage::upload(ctx, &band)?;
        let upload = ChainTimings {
            upload: started.elapsed(),
            ..ChainTimings::default()
        };
        let Some(band_timings) =
            execute_on_cancellable(ctx, &mut band, &band_run, &frame, upload, should_abort)?
        else {
            return Ok(None);
        };
        timings.accumulate(band_timings);
        spare[offset(written)..offset(end)]
            .copy_from_slice(&band.pixels[offset(written - top)..offset(end - top)]);
        written = end;
    }
    std::mem::swap(&mut image.pixels, spare);
    Ok(Some(timings))
}

/// Hand a band the rows of the whole-frame analysis it covers.
fn crop_analysis(
    ctx: &GpuContext,
    run: &mut ChainRun,
    analysis: &tone_log_gpu::ResidentAnalysis,
    canvas_width: u32,
    region: FrameRegion,
) -> Result<(), String> {
    let crop = |plane: &wgpu::Buffer| {
        super::plumbing::crop_rows(ctx, plane, canvas_width, region, 4, "redlnx-band-analysis").map(
            |buffer| tone_log_gpu::ResolvedPlane::Device {
                buffer,
                len: region.width as usize * region.height as usize,
            },
        )
    };
    for op in &mut run.ops {
        match op {
            OpPayload::ToneLogResolved { analysis: slot, .. } => {
                **slot = tone_log_gpu::ResolvedAnalysis {
                    ev_map: analysis.ev.as_ref().map(crop).transpose()?,
                    anchor: analysis.anchor,
                    chroma_scales: analysis.chroma.as_ref().map(crop).transpose()?,
                    stats: analysis.stats,
                    coarse: analysis
                        .coarse
                        .as_ref()
                        .map(|coarse| coarse.shifted((region.x0, region.y0))),
                    context: analysis
                        .context
                        .as_ref()
                        .map(|context| context.shifted((region.x0, region.y0))),
                };
            }
            OpPayload::ChromaMapResolved(plane) => {
                if let Some(chroma) = &analysis.chroma {
                    *plane = crop(chroma)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}
/// Every op of a run in pipeline order on the resident frame, no final
/// readback. Shared by [`execute_on`] and [`PlannedChains::advance_terminal`].
/// The chroma plane is loop-local: only the ToneLog/ChromaMap → CamOdt pair
/// touches it.
fn apply_run_ops(ctx: &GpuContext, gpu_img: &GpuImage, run: &ChainRun) -> Result<Duration, String> {
    apply_run_ops_inner(ctx, gpu_img, run, None)
        .map(|timing| timing.expect("a non-cancellable run cannot abort"))
}

fn apply_run_ops_cancellable(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    run: &ChainRun,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<Duration>, String> {
    apply_run_ops_inner(ctx, gpu_img, run, Some(should_abort))
}

/// From `film_sim` to the masks whose Range selection reads film_sim's input,
/// Point Color's output, which the run keeps on the device between them.
fn kept_colours_span(ops: &[OpPayload]) -> Option<std::ops::Range<usize>> {
    let film_sim = ops
        .iter()
        .position(|op| matches!(op, OpPayload::FilmSimulation(_)))?;
    let masks = ops
        .iter()
        .position(|op| matches!(op, OpPayload::Masks(plan) if plan.keeps_colours))?;
    Some(film_sim..masks)
}

/// From `ToneLog`/`ChromaMap` through `CamOdt`: the chroma-scale plane lives
/// only inside one run or banded segment.
fn tone_odt_span(ops: &[OpPayload]) -> Option<std::ops::Range<usize>> {
    let start = ops.iter().position(|op| {
        matches!(
            op,
            OpPayload::ToneLog { .. }
                | OpPayload::ToneLogResolved { .. }
                | OpPayload::ChromaMap(_)
                | OpPayload::ChromaMapResolved(_)
        )
    })?;
    let end = ops
        .iter()
        .rposition(|op| matches!(op, OpPayload::CamOdt(_)))?;
    (start < end).then_some(start..end)
}

/// From the first display-seam op (`DcpProfile` or `CurveInput`) through
/// `CurveOutput`: `CurveInput`/`CurveOutput` bracket the ProPhoto curve
/// domain, and `display_seam_covered` treats the curve stack as one unit.
fn display_curves_span(ops: &[OpPayload]) -> Option<std::ops::Range<usize>> {
    let start = ops
        .iter()
        .position(|op| matches!(op, OpPayload::DcpProfile(..) | OpPayload::CurveInput(_)))?;
    let end = ops
        .iter()
        .rposition(|op| matches!(op, OpPayload::CurveOutput(..)))?;
    (start < end).then_some(start..end)
}

/// The atomic op span (`start..end`, inclusive of `end`) that `cut` would
/// sever (`start < cut <= end`), if any.
fn atomic_span_covering(ops: &[OpPayload], cut: usize) -> Option<std::ops::Range<usize>> {
    [
        kept_colours_span(ops),
        tone_odt_span(ops),
        display_curves_span(ops),
    ]
    .into_iter()
    .flatten()
    .find(|span| span.start < cut && cut <= span.end)
}

fn apply_run_ops_inner(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    run: &ChainRun,
    should_abort: Option<&(dyn Fn() -> bool + Sync)>,
) -> Result<Option<Duration>, String> {
    let _run = crate::gpu::memory::RunScope::enter(ctx, gpu_img.width, gpu_img.height);
    let _planes = super::plumbing::PlanePool::enter(ctx, (gpu_img.width, gpu_img.height));
    let t = Instant::now();
    let mut chroma_scales = None;
    let mut index = 0;
    let mut colour_fallback_until = 0;
    let keep_at = kept_colours_span(&run.ops).map(|span| span.start);
    let mut colours: Option<GpuImage> = None;
    while index < run.ops.len() {
        if should_abort.is_some_and(|probe| probe()) {
            return Ok(None);
        }
        if keep_at == Some(index) {
            colours = Some(gpu_img.copy_checked(ctx, gpu_img.width, gpu_img.height)?);
        }
        let op = &run.ops[index];
        if index >= colour_fallback_until && colour_rank(op.kind()).is_some() {
            // A fused slice must not run through the op whose input is kept.
            let end = colour_slice_end(&run.ops, index);
            let end = keep_at
                .filter(|at| (index + 1..end).contains(at))
                .unwrap_or(end);
            let kinds: Vec<_> = run.ops[index..end].iter().map(OpPayload::kind).collect();
            match classify_colour_kinds(&kinds).expect("colour-only slice") {
                ColourDispatch::Fused => {
                    colour_stack_gpu::apply_resident(
                        ctx,
                        gpu_img,
                        colour_stack_payload(&run.ops[index..end]),
                    )?;
                    if should_abort.is_some_and(|probe| probe()) {
                        return Ok(None);
                    }
                    index = end;
                    continue;
                }
                ColourDispatch::LegacyFallback => {
                    tracing::warn!(
                        ?kinds,
                        "non-canonical GPU colour sequence uses individual dispatches"
                    );
                    colour_fallback_until = end;
                }
                ColourDispatch::Individual => {}
            }
        }
        match op {
            OpPayload::Masks(plan) => {
                super::ops::masks::apply_resident(ctx, gpu_img, plan, colours.take().as_ref())?
            }
            OpPayload::LensBlur(plan) => super::ops::lens_blur::apply_resident(ctx, gpu_img, plan)?,
            OpPayload::DemosaicSharpen(scale) => {
                let never = || false;
                if !super::ops::demosaic_sharpen::apply_resident_cancellable(
                    ctx,
                    gpu_img,
                    *scale,
                    should_abort.unwrap_or(&never),
                )? {
                    return Ok(None);
                }
            }
            OpPayload::CaptureSharpen { params, scale } => {
                capture_sharpen_gpu::apply_resident(ctx, gpu_img, params, *scale)?;
            }
            OpPayload::Nr {
                luma,
                chroma,
                scale,
                noise,
                canvas,
            } => match should_abort {
                Some(probe) => {
                    if !nr_gpu::apply_resident_cancellable(
                        ctx,
                        gpu_img,
                        luma,
                        chroma,
                        *scale,
                        *noise,
                        canvas.as_ref(),
                        probe,
                    )? {
                        return Ok(None);
                    }
                }
                None => nr_gpu::apply_resident_on(
                    ctx,
                    gpu_img,
                    luma,
                    chroma,
                    *scale,
                    *noise,
                    canvas.as_ref(),
                )?,
            },
            OpPayload::LensProfile {
                vignetting,
                terms,
                auto_scale,
                window,
            } => {
                let (cx, cy, half, distortion, lateral_ca) = terms.unwrap_or((
                    0.0,
                    0.0,
                    1.0,
                    RadialDistortion::Poly3 { k1: 0.0 },
                    LateralCa::Linear { kr: 1.0, kb: 1.0 },
                ));
                lens_gpu::apply_terms_resident_with_auto_scale(
                    ctx,
                    gpu_img,
                    cx,
                    cy,
                    half,
                    distortion,
                    lateral_ca,
                    *vignetting,
                    *auto_scale,
                    *window,
                )?;
            }
            OpPayload::LensManualVignette(payload) => {
                lens_vignette_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::LensCa { resolved, window } => {
                let (cx, cy, half, distortion, lateral_ca) = *resolved;
                lens_gpu::apply_terms_resident(
                    ctx, gpu_img, cx, cy, half, distortion, lateral_ca, None, *window,
                )?;
            }
            OpPayload::FilmNegative(kernel) => {
                super::ops::film_negative::apply_resident(ctx, gpu_img, kernel)?;
            }
            OpPayload::WhiteBalance(payload) => {
                white_balance_gpu::apply_resident(ctx, gpu_img, payload)?;
            }
            OpPayload::CameraProfile(payload) | OpPayload::ProfileLightness(payload) => {
                camera_profile_gpu::apply_resident(ctx, gpu_img, **payload)?;
            }
            OpPayload::StarvedChroma {
                admission,
                scale,
                threshold,
            } => {
                starved_chroma_gpu::apply_resident(ctx, gpu_img, admission, *scale, threshold)?;
            }
            OpPayload::Defringe {
                settings,
                automatic,
                scale,
                window,
            } => {
                defringe_gpu::apply_family_resident(
                    ctx, gpu_img, settings, *automatic, *scale, *window,
                )?;
            }
            OpPayload::Clarity {
                params,
                mode,
                scale,
                window,
            } => {
                let (canvas, origin) = super::plumbing::window_of(*window, gpu_img);
                match should_abort {
                    Some(probe) => {
                        if !clarity_bands::apply_resident_cancellable(
                            ctx,
                            gpu_img,
                            params.texture,
                            params.clarity,
                            *mode,
                            *scale,
                            canvas,
                            origin,
                            probe,
                        )? {
                            return Ok(None);
                        }
                    }
                    None => clarity_bands::apply_resident(
                        ctx,
                        gpu_img,
                        params.texture,
                        params.clarity,
                        *mode,
                        *scale,
                        canvas,
                        origin,
                    )?,
                }
            }
            OpPayload::Dehaze {
                amount,
                scale,
                window,
                ambient,
            } => {
                // Both branches stay on the device: haze removal probes the
                // ambient on the device (or takes its canvas's), and the veil
                // composites the resident glow gather. No host mirror of the
                // frame is taken.
                dehaze_gpu::apply_resident_in(
                    ctx,
                    gpu_img,
                    &DehazeParams { amount: *amount },
                    *scale,
                    ambient,
                    *window,
                )?;
            }
            OpPayload::ContrastEqualizer(payload) => match should_abort {
                Some(probe) => {
                    if !contrast_equalizer_gpu::apply_resident_payload_cancellable(
                        ctx, gpu_img, *payload, probe,
                    )? {
                        return Ok(None);
                    }
                }
                None => contrast_equalizer_gpu::apply_resident_payload(ctx, gpu_img, *payload)?,
            },
            OpPayload::Retouch(payload) => {
                retouch_gpu::apply_resident(ctx, gpu_img, payload)?;
            }
            OpPayload::VibranceSaturation(payload) => {
                vibrance_saturation_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::Hsl(payload) => {
                hsl_gpu::apply_resident(ctx, gpu_img, payload)?;
            }
            OpPayload::Calibration(payload) => {
                calibration_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::Colorist(payload) => {
                colorist_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::ColorGrading(payload) => {
                color_grading_gpu::apply_resident(ctx, gpu_img, **payload)?;
            }
            OpPayload::PointColor(plan) => {
                super::ops::native_point_color::apply_in_place_resident(ctx, gpu_img, plan)?;
            }
            OpPayload::FilmSimulation(payload) => {
                film_simulation_gpu::apply_resident(ctx, gpu_img, payload)?;
            }
            OpPayload::Soften(payload) => {
                soften_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::Bloom(payload) => {
                bloom_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::Halation(payload) => {
                halation_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::Anamorphic(payload) => {
                super::ops::anamorphic::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::ProMist(payload)
            | OpPayload::DarkOrton(payload)
            | OpPayload::Crisp(payload) => {
                super::ops::diffusion::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::LightWrap(payload) => {
                super::ops::light_wrap::apply_resident(ctx, gpu_img, payload)?
            }
            OpPayload::Grain(payload) => {
                grain_gpu::apply_resident(ctx, gpu_img, payload)?;
            }
            OpPayload::Sharpen {
                params,
                scale,
                route,
                window,
            } => {
                sharpen_gpu::apply_resident_in_window(
                    ctx, gpu_img, params, *scale, route, *window,
                )?;
            }
            OpPayload::Orientation(_) | OpPayload::Transform(_) => {
                return Err("geometry transitions must be standalone runs".to_owned());
            }
            OpPayload::OutputSharpen { params, scale } => {
                output_sharpen_gpu::apply_resident(ctx, gpu_img, params, *scale)?;
            }
            OpPayload::Vignette(payload) => {
                vignette_gpu::apply_resident(ctx, gpu_img, *payload)?;
            }
            OpPayload::ToneLog {
                tone_log,
                chroma_scale,
                analysed,
            } => {
                let output = tone_log_gpu::apply_resident(
                    ctx,
                    gpu_img,
                    *tone_log,
                    Some(**chroma_scale),
                    analysed.as_deref(),
                )?;
                chroma_scales = output.chroma_scales;
            }
            OpPayload::ToneLogResolved { tone_log, analysis } => {
                chroma_scales =
                    tone_log_gpu::apply_resolved_resident(ctx, gpu_img, *tone_log, analysis)?;
            }
            OpPayload::ChromaMap(chroma_scale) => {
                chroma_scales = tone_log_gpu::chroma_map_resident(ctx, gpu_img, **chroma_scale)?;
            }
            OpPayload::ChromaMapResolved(scales) => {
                chroma_scales = Some(tone_log_gpu::resolved_chroma_scales(ctx, scales)?);
            }
            OpPayload::CamOdt(payload) => {
                cam_odt_gpu::apply_resident(ctx, gpu_img, payload, chroma_scales.as_ref())?;
            }
            OpPayload::ProfileCurve(tables) | OpPayload::PointCurves(tables) => {
                // The display seam passes `preserve_headroom: false`: the buffer
                // is [0,1] by the time the CAM ODT is done.
                curves_gpu::apply_channel_luts_resident(ctx, gpu_img, tables, false)?;
            }
            OpPayload::DcpProfile(look, space) => {
                super::ops::dcp::apply_resident(ctx, gpu_img, look, *space, 1.0)?;
            }
            OpPayload::ToneCurve(table) => {
                curves_gpu::apply_tone_resident(ctx, gpu_img, table)?;
            }
            OpPayload::LocalCurves(stack) => {
                super::ops::local_curves::apply_resident(ctx, gpu_img, stack)?;
            }
            OpPayload::PostLut(post_luts) => {
                post_lut_gpu::apply_resident(ctx, gpu_img, post_luts)?;
            }
            OpPayload::CurveInput(matrix) => {
                curves_gpu::apply_primary_remap_resident(ctx, gpu_img, *matrix)?;
            }
            OpPayload::CurveOutput(matrix, payload) => {
                curves_gpu::apply_primary_remap_resident(ctx, gpu_img, *matrix)?;
                cam_odt_gpu::apply_resident(ctx, gpu_img, payload, None)?;
            }
        }
        if should_abort.is_some_and(|probe| probe()) {
            return Ok(None);
        }
        index += 1;
    }
    Ok(Some(t.elapsed()))
}

/// Preview-facing wrapper over the planned runs of one cut: `advance(op)`
/// executes the selected run starting at `op` (once) and reports whether
/// `op` is covered, so the caller skips its CPU row. Failure is loud (log)
/// and atomic: the covered flags stay false and every row runs on CPU.
pub struct PlannedChains {
    runs: Vec<ChainRun>,
    done: Vec<ChainOpKind>,
    timings: ChainTimings,
    last_routing_reason: Option<GpuRoutingReason>,
    /// Parked, not owned: the frame outlives the lease of the run that made it,
    /// so an external-compute pause has to be able to reach it (see
    /// [`context::ResidentSlot`]).
    resident: ResidentSlot<GpuImage>,
    lifetime: ResidentLifetime,
    /// The photo's device permits; without them each run waits for its own.
    residency: Option<crate::gpu::export_admission::Residency>,
    /// Set by [`Self::defer_host`]: the RAM render part's MiB for the frame
    /// the deferred host checkpoint keeps beside the caller's image.
    deferred: Option<redlnx_common::resource_budget::Permit>,
    /// The last run's result in mapped host memory, not yet repacked into the
    /// caller's image: the image is stale while this is `Some`.
    host: Option<super::plumbing::MappedFrame>,
    /// A deferred checkpoint could not be read: the caller's image is not the
    /// frame, and the render must fail instead of finishing on it.
    host_lost: bool,
    /// The device refused the last whole run of a photo for memory
    /// ([`Self::retry_refused`]).
    refused: bool,
}

/// [`PlannedChains::settle_host`] on its fields, for a caller that holds a run.
fn settle_host(
    host: &mut Option<super::plumbing::MappedFrame>,
    host_lost: &mut bool,
    timings: &mut ChainTimings,
    image: &mut LinearImage,
) -> bool {
    let Some(frame) = host.take() else {
        return !*host_lost;
    };
    match frame.write_into(image) {
        Ok(copy) => {
            timings.readback_copy += copy;
            true
        }
        Err(error) => {
            tracing::error!(%error, "deferred host checkpoint lost");
            *host_lost = true;
            false
        }
    }
}

/// The caller chooses whether a successful run owns its device frame only for
/// that run or until an explicit invalidation/ownership transfer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResidentLifetime {
    Run,
    Caller,
}

impl PlannedChains {
    pub fn new(runs: Vec<ChainRun>, lifetime: ResidentLifetime) -> Self {
        Self {
            runs,
            done: Vec::new(),
            timings: ChainTimings::default(),
            last_routing_reason: None,
            resident: ResidentSlot::new(),
            lifetime,
            residency: None,
            deferred: None,
            host: None,
            host_lost: false,
            refused: false,
        }
    }

    /// Keep each run's result as mapped host memory instead of repacking it
    /// into the caller's image: the copy to the host still ends every run, so
    /// the atomic fallback keeps its checkpoint, but the 16 -> 12 B/px repack
    /// runs only when a host row or the fallback reads the image. `held` is
    /// the RAM the mapped frame takes beside the image. Only for a caller that
    /// parks the frame across runs and settles before reading the image
    /// itself ([`Self::settle_host`]).
    pub fn defer_host(&mut self, held: redlnx_common::resource_budget::Permit) {
        if self.lifetime == ResidentLifetime::Caller {
            self.deferred = Some(held);
        }
    }

    /// Bring the caller's image up to the last run's result. `false` = the
    /// deferred checkpoint could not be read and the image is not the frame.
    pub fn settle_host(&mut self, image: &mut LinearImage) -> bool {
        settle_host(
            &mut self.host,
            &mut self.host_lost,
            &mut self.timings,
            image,
        )
    }

    /// Drop the deferred checkpoint: the caller's image moved past it.
    pub fn discard_host(&mut self) {
        self.host = None;
    }

    /// Hand `other`'s deferred host checkpoint to `self` alongside its parked
    /// resident frame so a banded run or fallback still settles real pixels.
    pub(crate) fn adopt_host_from(&mut self, other: &mut Self) {
        if let Some(frame) = other.host.take() {
            self.host = Some(frame);
        }
    }

    /// The first op of the next planned run that has not run yet, used to
    /// advance split display-seam runs in order.
    pub(crate) fn next_pending_start(&self) -> Option<ChainOpKind> {
        self.runs
            .iter()
            .filter_map(|run| run.ops.first().map(OpPayload::kind))
            .find(|kind| !self.done(*kind))
    }

    /// The extent the caller's image has once settled, without settling it.
    pub fn host_extent(&self) -> Option<(u32, u32)> {
        self.host.as_ref().map(|frame| (frame.width, frame.height))
    }

    pub fn host_lost(&self) -> bool {
        self.host_lost
    }

    /// The largest need of the planned runs on a `width`×`height` frame.
    pub fn device_need(&self, width: u32, height: u32) -> u64 {
        self.runs
            .iter()
            .map(|run| run.device_need(width, height))
            .max()
            .unwrap_or(0)
    }

    /// Permits for one run: the photo's residency covers it, otherwise the run
    /// waits for its own share of the editor's or the render part.
    /// `Err(())` = cancelled while waiting.
    fn admit_run(
        &self,
        run: &ChainRun,
        width: u32,
        height: u32,
        should_abort: &dyn Fn() -> bool,
    ) -> Result<Option<crate::gpu::export_admission::Residency>, ()> {
        use crate::gpu::export_admission::{enter, interactive_part};
        if self.residency.is_some() {
            return Ok(None);
        }
        let need = run.device_need(width, height);
        enter(need, interactive_part(need), should_abort)
            .map(Some)
            .ok_or(())
    }

    /// Adopt the frame the export's CFA stage left on the device for the first
    /// run this plan executes. Only the caller knows the device copy still
    /// matches the image (any CPU row in between makes it stale); the dims
    /// check below is the only guard here.
    pub fn adopt_resident(&mut self, frame: GpuImage) {
        self.resident.park(frame);
    }

    pub fn attach_residency(&mut self, residency: crate::gpu::export_admission::Residency) {
        self.residency = Some(residency);
    }

    pub fn take_residency(&mut self) -> Option<crate::gpu::export_admission::Residency> {
        self.residency.take()
    }

    pub fn release_resident(&mut self) {
        self.resident.clear();
    }

    /// Whether a frame is still parked for the next run: an external-compute
    /// pause may have taken it.
    pub fn holds_resident(&self) -> bool {
        self.resident.map(|_| ()).is_some()
    }

    /// Transfer the current frame to a longer-lived owner without exposing any
    /// operator internals; it can later return through [`Self::adopt_resident`].
    pub fn take_resident(&mut self) -> Option<GpuImage> {
        self.resident.take()
    }

    pub fn starts_run(&self, op: ChainOpKind) -> bool {
        self.runs
            .iter()
            .any(|run| run.ops.first().map(OpPayload::kind) == Some(op))
    }

    pub fn done(&self, op: ChainOpKind) -> bool {
        self.done.contains(&op)
    }

    /// Whether any planned run carries `op`, i.e. the planner found its row
    /// engaged. A row neither planned nor a CPU break is the identity.
    pub(crate) fn plans(&self, op: ChainOpKind) -> bool {
        self.runs
            .iter()
            .any(|run| run.ops.iter().any(|payload| payload.kind() == op))
    }

    /// Notes the reason a row at `op` has no run to start. A row the planner
    /// carries inside a run repeats that run's outcome on the trace; a row it
    /// never planned is the identity or a CPU row and leaves no trace line.
    fn note_unavailable_run(&mut self, op: ChainOpKind, target: &'static str) {
        if self.plans(op) {
            let reason = self
                .last_routing_reason
                .unwrap_or(GpuRoutingReason::UnsupportedCase);
            note_routing(&mut self.last_routing_reason, reason, target);
        } else {
            self.last_routing_reason = Some(GpuRoutingReason::UnsupportedCase);
        }
    }

    /// Transport/execution split of the runs executed so far. All zero when no
    /// run was taken or a failed run returned its rows to the CPU.
    pub fn timings(&self) -> ChainTimings {
        self.timings
    }

    pub fn last_routing_reason(&self) -> Option<GpuRoutingReason> {
        self.last_routing_reason
    }

    /// Called at `op`'s row position. Executes the run whose first op is `op`
    /// when an active context and admission permit it.
    /// Returns [`Self::done`] for `op`.
    pub fn advance(&mut self, op: ChainOpKind, image: &mut LinearImage) -> bool {
        self.advance_inner(op, image, None).unwrap_or(false)
    }

    pub fn advance_cancellable(
        &mut self,
        op: ChainOpKind,
        image: &mut LinearImage,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Option<bool> {
        self.advance_inner(op, image, Some(should_abort))
    }

    fn advance_inner(
        &mut self,
        op: ChainOpKind,
        image: &mut LinearImage,
        should_abort: Option<&(dyn Fn() -> bool + Sync)>,
    ) -> Option<bool> {
        if should_abort.is_some_and(|probe| probe()) {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain",
            );
            return None;
        }
        if self.done(op) {
            return Some(true);
        }
        let Some(index) = self
            .runs
            .iter()
            .position(|r| r.ops.first().map(OpPayload::kind) == Some(op))
        else {
            self.note_unavailable_run(op, "chain");
            return Some(false);
        };
        if image.pixels.is_empty() {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::UnsupportedCase,
                "chain",
            );
            return Some(false);
        }
        let Some(mut ctx) = context::current() else {
            settle_host(
                &mut self.host,
                &mut self.host_lost,
                &mut self.timings,
                image,
            );
            let reason = if context::external_compute_paused() {
                GpuRoutingReason::AdmissionRefused
            } else {
                GpuRoutingReason::NoDevice
            };
            note_routing(&mut self.last_routing_reason, reason, "chain");
            return Some(false);
        };
        let never = || false;
        let abort: &(dyn Fn() -> bool + Sync) = should_abort.unwrap_or(&never);
        let (width, height) = self.host_extent().unwrap_or((image.width, image.height));
        let need = self.runs[index].device_need(width, height);
        self.refused = false;
        if let Some(budget) = self
            .residency
            .as_ref()
            .and_then(|residency| residency.bands_for(need))
        {
            if bands_from(&self.runs[index].ops[0], (width, height))
                && let std::ops::ControlFlow::Break(outcome) =
                    self.advance_export_banded(&ctx, index, image, budget, abort)
            {
                return outcome;
            }
            // An op (or atomic span) the bands cannot carry runs whole on the
            // device, alone; the ops after it are a run of their own at their row.
            self.split_front_unit(index);
        }
        let run = &self.runs[index];
        let Ok(_permit) = self.admit_run(run, width, height, abort) else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain",
            );
            return None;
        };
        let resident = self
            .resident
            .take()
            .filter(|frame| frame.width == width && frame.height == height);
        let mut upload = Duration::ZERO;
        let frame = match resident {
            Some(frame) => frame,
            None => {
                if !settle_host(
                    &mut self.host,
                    &mut self.host_lost,
                    &mut self.timings,
                    image,
                ) {
                    return Some(false);
                }
                let t = Instant::now();
                let frame = match GpuImage::upload(&ctx, image) {
                    Ok(frame) => frame,
                    Err(err) => {
                        note_routing(
                            &mut self.last_routing_reason,
                            GpuRoutingReason::GpuErrorFallback,
                            "chain",
                        );
                        self.log_failure(&err);
                        return Some(false);
                    }
                };
                upload = t.elapsed();
                frame
            }
        };
        let chain_timings = ChainTimings {
            upload,
            ..ChainTimings::default()
        };
        if self.deferred.is_some() {
            return self.advance_deferred(&ctx, op, image, frame, chain_timings, abort);
        }
        let mut outcome = match should_abort {
            Some(probe) => execute_owned_cancellable(&ctx, image, run, frame, chain_timings, probe),
            None => execute_owned(&ctx, image, run, frame, chain_timings).map(Some),
        };
        // A run the device failed for another reason than memory runs again on
        // the device from the image, which still holds its input: on a new
        // device when the driver lost the one it ran on (`context::current`
        // opens it).
        if let Err(error) = &outcome
            && !out_of_memory(error)
        {
            tracing::warn!(
                target: "redlnx_render::gpu",
                kinds = ?run.kinds(),
                %error,
                "GPU run failed; running it again on the GPU"
            );
            if (context::lost() || context::replaced(&ctx))
                && let Some(fresh) = context::current()
            {
                ctx = fresh;
            }
            outcome = GpuImage::upload(&ctx, image).and_then(|frame| match should_abort {
                Some(probe) => execute_owned_cancellable(
                    &ctx,
                    image,
                    run,
                    frame,
                    ChainTimings::default(),
                    probe,
                ),
                None => execute_owned(&ctx, image, run, frame, ChainTimings::default()).map(Some),
            });
        }
        match outcome {
            Ok(Some((timings, frame))) => {
                redlnx_common::trace_event!(
                    "run",
                    "where=gpu-whole path=export {}",
                    run_fields(&run.kinds(), &timings)
                );
                self.timings.accumulate(timings);
                self.done.extend(run.kinds());
                if self.lifetime == ResidentLifetime::Caller {
                    self.resident.park(frame);
                }
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuPlanned,
                    "chain",
                );
                GPU_PATH_LOGGED.get_or_init(|| {
                    redlnx_common::trace_event!(
                        "gpu_chain_resident",
                        "backend={} adapter={}",
                        redlnx_common::trace::quoted(&ctx.backend.to_string()),
                        redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                    );
                });
            }
            Ok(None) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::Cancelled,
                    "chain",
                );
                return None;
            }
            Err(err) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                if out_of_memory(&err) {
                    self.note_failure(run.output_dimensions().is_none(), &err);
                } else {
                    tracing::error!(
                        target: "redlnx_render::gpu",
                        kinds = ?run.kinds(),
                        error = %err,
                        "bug: a GPU run failed twice; its rows run on the CPU"
                    );
                }
            }
        }
        Some(self.done(op))
    }

    /// Log a failed whole run, or note that the device refused it for memory
    /// so the caller can develop it in bands ([`Self::retry_refused`]): only a
    /// photo's run with its grant, geometry runs aside.
    fn note_failure(&mut self, bandable: bool, error: &str) {
        self.refused = bandable && self.residency.is_some() && out_of_memory(error);
        if self.refused {
            redlnx_common::trace_event!(
                "export_run_refused",
                "error={}",
                redlnx_common::trace::quoted(error)
            );
        } else {
            self.log_failure(error);
        }
    }

    /// Whether the device refused the last whole run for memory: the caller
    /// brings the image to that run's input and calls [`Self::retry_refused`].
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// The run starting at `op` again, in bands of `image`, after the device
    /// refused it whole for memory, as the preview does. `false` = the bands
    /// cannot start from its first op or failed too: its rows run on the CPU.
    pub fn retry_refused(&mut self, op: ChainOpKind, image: &mut LinearImage) -> bool {
        self.refused = false;
        let Some(index) = self
            .runs
            .iter()
            .position(|run| run.ops.first().map(OpPayload::kind) == Some(op))
        else {
            return false;
        };
        let (Some(ctx), Some(budget)) = (
            context::current(),
            self.residency
                .as_ref()
                .map(crate::gpu::export_admission::band_budget),
        ) else {
            return false;
        };
        if !bands_from(&self.runs[index].ops[0], (image.width, image.height)) {
            self.split_front_unit(index);
            self.log_failure("refused for memory, and the bands cannot start from its first op");
            return false;
        }
        match self.advance_export_banded(&ctx, index, image, budget, &|| false) {
            std::ops::ControlFlow::Break(outcome) => outcome.unwrap_or(false),
            std::ops::ControlFlow::Continue(()) => {
                self.split_front_unit(index);
                self.log_failure("refused for memory, and its first op does not fit a band");
                false
            }
        }
    }

    /// [`Self::advance`] on a run larger than the photo's device budget, in
    /// bands of the host image. The ops the bands carried are done and the
    /// rest become a run of their own, which the device takes at its row: an
    /// op the bands cannot carry runs there whole. A failed segment leaves the
    /// image at the segments before it, and only the rest returns to the CPU
    /// rows. `Continue` = not even the first op fits a band: the caller runs
    /// it whole, alone.
    fn advance_export_banded(
        &mut self,
        ctx: &GpuContext,
        index: usize,
        image: &mut LinearImage,
        budget: u64,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> std::ops::ControlFlow<Option<bool>> {
        use std::ops::ControlFlow::{Break, Continue};

        if !settle_host(
            &mut self.host,
            &mut self.host_lost,
            &mut self.timings,
            image,
        ) {
            return Break(Some(false));
        }
        self.resident.clear();
        let run = &self.runs[index];
        let kinds = run.kinds();
        let Some(banded) = execute_banded(ctx, image, run, budget, should_abort) else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain-bands",
            );
            return Break(None);
        };
        redlnx_common::trace_event!(
            "run",
            "where=gpu-bands budget_mib={} count={} {}",
            budget >> 20,
            banded.count,
            run_fields(&kinds[..banded.count], &banded.timings)
        );
        self.timings.accumulate(banded.timings);
        self.done.extend_from_slice(&kinds[..banded.count]);
        if let Some(error) = banded.error {
            if banded.count > 0 {
                self.split_run(index, banded.count);
            } else {
                self.split_front_unit(index);
            }
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::GpuErrorFallback,
                "chain-bands",
            );
            self.log_failure(&error);
            return Break(Some(banded.count > 0));
        }
        if banded.count == 0 {
            return Continue(());
        }
        note_routing(
            &mut self.last_routing_reason,
            GpuRoutingReason::GpuPlanned,
            "chain-bands",
        );
        self.split_run(index, banded.count);
        Break(Some(true))
    }

    /// The run starting at `op` on `frame` with the deferred host checkpoint:
    /// its result is copied to mapped host memory and the caller's image is
    /// left stale. A failed run settles the image from the previous run's
    /// checkpoint, so the rows it gives back run on the frame it started from.
    fn advance_deferred(
        &mut self,
        ctx: &GpuContext,
        op: ChainOpKind,
        image: &mut LinearImage,
        frame: GpuImage,
        mut timings: ChainTimings,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Option<bool> {
        let run = self
            .runs
            .iter()
            .find(|run| run.ops.first().map(OpPayload::kind) == Some(op))?;
        let kinds = run.kinds();
        let run_whole_frame = run.output_dimensions().is_none();
        let outcome = execute_resident(ctx, run, frame, should_abort).and_then(|done| {
            done.map(|(frame, ops)| {
                frame
                    .download_mapped(ctx)
                    .map(|(mapped, wait)| (frame, ops, mapped, wait))
            })
            .transpose()
        });
        match outcome {
            Ok(Some((frame, ops, mapped, wait))) => {
                timings.ops = ops;
                timings.readback_wait = wait;
                redlnx_common::trace_event!(
                    "run",
                    "where=gpu-whole path=deferred {}",
                    run_fields(&kinds, &timings)
                );
                self.timings.accumulate(timings);
                self.done.extend(kinds);
                self.host = Some(mapped);
                self.resident.park(frame);
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuPlanned,
                    "chain",
                );
            }
            Ok(None) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::Cancelled,
                    "chain",
                );
                return None;
            }
            Err(err) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                self.note_failure(run_whole_frame, &err);
                self.settle_host(image);
            }
        }
        Some(self.done(op))
    }

    /// [`Self::advance_cancellable`] on a preview cut's working frame, without
    /// the final readback: the result stays on the device until a CPU row or
    /// the caller asks for host pixels. The working frame is, in order, the
    /// cut's device frame, a device copy of a checkpoint, or an upload of the
    /// host side. `None` = cancelled or pixels lost (the frame says which); a
    /// device refusal keeps the host side and returns `Some(false)` so the CPU
    /// row runs. A whole-frame run too large for the device develops in bands
    /// ([`Self::advance_banded`]).
    pub(crate) fn advance_frame(
        &mut self,
        op: ChainOpKind,
        frame: &mut crate::preview_frame::CutFrame,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Option<bool> {
        use crate::preview_frame::{Working, WorkingSource};

        if should_abort() {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain",
            );
            return None;
        }
        if self.done(op) {
            return Some(true);
        }
        let Some(index) = self
            .runs
            .iter()
            .position(|r| r.ops.first().map(OpPayload::kind) == Some(op))
        else {
            self.note_unavailable_run(op, "chain");
            return Some(false);
        };
        if frame.is_empty() {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::UnsupportedCase,
                "chain",
            );
            return Some(false);
        }
        let Some(ctx) = context::current() else {
            let reason = if context::external_compute_paused() {
                GpuRoutingReason::AdmissionRefused
            } else {
                GpuRoutingReason::NoDevice
            };
            note_routing(&mut self.last_routing_reason, reason, "chain");
            return Some(false);
        };
        let (width, height) = frame.dimensions();
        let Ok(permit) = self.admit_run(&self.runs[index], width, height, should_abort) else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain",
            );
            return None;
        };
        // A whole-frame run goes whole when the device's room holds it once
        // its caches let go; past that room, or past the user's whole share
        // of the device, it develops in bands. A device that refuses a whole
        // run for memory anyway gets it again in bands.
        let bandable = permit.is_some() && !self.runs[index].regional;
        let need = self.runs[index].device_need(width, height);
        // One reading of the device's room decides bands and whether the
        // whole run fits. The cut's own device frame is the run's frame: the
        // job holds those bytes already, so the room is asked only the rest.
        let held = frame.owned_device_bytes();
        let room = if bandable {
            crate::gpu::export_admission::room_for(need.saturating_sub(held))
                .map(|room| room.saturating_add(held))
        } else {
            None
        };
        if let Some(permit) = permit.as_ref().filter(|_| bandable)
            && let Some(budget) = crate::gpu::export_admission::bands(need, room, permit.bytes())
            && let std::ops::ControlFlow::Break(outcome) =
                self.advance_banded(&ctx, index, frame, budget, should_abort)
        {
            return outcome;
        }
        if bandable
            && !crate::gpu::export_admission::fits_interactive(need, room)
            && frame.keep_host().is_none()
        {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::GpuErrorFallback,
                "chain",
            );
            return None;
        }
        let started = Instant::now();
        let (working, source) = match frame.working(&ctx) {
            Working::Frame(working, source) => (working, source),
            Working::Refused(err) => {
                if bandable && out_of_memory(&err) {
                    return self.retry_banded(
                        &ctx,
                        index,
                        frame,
                        permit.as_ref(),
                        &err,
                        should_abort,
                    );
                }
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                self.log_failure(&err);
                return Some(false);
            }
            Working::Lost => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                return None;
            }
        };
        let upload = if source == WorkingSource::Owned {
            Duration::ZERO
        } else {
            started.elapsed()
        };
        let run = &self.runs[index];
        match execute_resident(&ctx, run, working, should_abort) {
            Ok(Some((result, ops))) => {
                redlnx_common::trace_event!(
                    "run",
                    "where=gpu-whole path=preview {}",
                    run_fields(
                        &run.kinds(),
                        &ChainTimings {
                            upload,
                            ops,
                            ..ChainTimings::default()
                        }
                    )
                );
                self.timings.accumulate(ChainTimings {
                    upload,
                    ops,
                    ..ChainTimings::default()
                });
                self.done.extend(run.kinds());
                frame.commit_device(result);
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuPlanned,
                    "chain",
                );
                GPU_PATH_LOGGED.get_or_init(|| {
                    redlnx_common::trace_event!(
                        "gpu_chain_resident",
                        "backend={} adapter={}",
                        redlnx_common::trace::quoted(&ctx.backend.to_string()),
                        redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                    );
                });
                if frame.is_lost() {
                    return None;
                }
            }
            Ok(None) => {
                frame.abandon_run(source);
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::Cancelled,
                    "chain",
                );
                return None;
            }
            Err(err) => {
                frame.abandon_run(source);
                if bandable && out_of_memory(&err) && !frame.is_lost() {
                    return self.retry_banded(
                        &ctx,
                        index,
                        frame,
                        permit.as_ref(),
                        &err,
                        should_abort,
                    );
                }
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                self.log_failure(&err);
                if frame.is_lost() {
                    return None;
                }
            }
        }
        Some(self.done(op))
    }

    /// The run at `index` again, in bands, after the device refused it whole
    /// for memory (`error`). The frame holds the pixels the run started from:
    /// a refused run left the host side as it was, kept the checkpoint frame
    /// it copied, or consumed a device frame the host kept
    /// ([`crate::preview_frame::CutFrame::keep_host`]). An op the bands cannot
    /// start from, and a banded run that fails too, go to the CPU rows.
    fn retry_banded(
        &mut self,
        ctx: &GpuContext,
        index: usize,
        frame: &mut crate::preview_frame::CutFrame,
        permit: Option<&crate::gpu::export_admission::Residency>,
        error: &str,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Option<bool> {
        let (width, height) = frame.dimensions();
        redlnx_common::trace_event!(
            "preview_run_refused",
            "width={} height={} error={}",
            width,
            height,
            redlnx_common::trace::quoted(error)
        );
        let budget = permit.map_or(0, crate::gpu::export_admission::band_budget);
        match self.advance_banded(ctx, index, frame, budget, should_abort) {
            std::ops::ControlFlow::Break(outcome) => outcome,
            std::ops::ControlFlow::Continue(()) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "chain",
                );
                self.log_failure(error);
                Some(false)
            }
        }
    }

    /// [`Self::advance_frame`] on a whole-frame run in bands, on the cut's host
    /// pixels within `budget`: after a whole-frame refusal, or when the need
    /// exceeds the user's whole device share. The banded ops' result stays on
    /// the host; the remaining ops become a run of their own at their row. An
    /// op bands cannot start from (a frame statistic no whole-frame analysis
    /// hands down, e.g. a mask's defringe or a fix's skin medians, or the
    /// whole canvas: retouch, lens blur, the glows) is split off alone and left
    /// to the caller: `Continue`.
    fn advance_banded(
        &mut self,
        ctx: &GpuContext,
        index: usize,
        frame: &mut crate::preview_frame::CutFrame,
        budget: u64,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> std::ops::ControlFlow<Option<bool>> {
        use std::ops::ControlFlow::{Break, Continue};

        let canvas = frame.dimensions();
        if !bands_from(&self.runs[index].ops[0], canvas) {
            self.split_front_unit(index);
            return Continue(());
        }
        let Some(image) = frame.host_mut() else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::GpuErrorFallback,
                "chain-bands",
            );
            return Break(None);
        };
        let run = &self.runs[index];
        let kinds = run.kinds();
        let need = run.device_need(canvas.0, canvas.1);
        let Some(banded) = execute_banded(ctx, image, run, budget, should_abort) else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "chain-bands",
            );
            return Break(None);
        };
        redlnx_common::trace_event!(
            "run",
            "where=gpu-bands budget_mib={} count={} {}",
            budget >> 20,
            banded.count,
            run_fields(&kinds[..banded.count], &banded.timings)
        );
        self.timings.accumulate(banded.timings);
        self.done.extend_from_slice(&kinds[..banded.count]);
        if let Some(error) = banded.error {
            if banded.count > 0 {
                self.split_run(index, banded.count);
            } else {
                self.split_front_unit(index);
            }
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::GpuErrorFallback,
                "chain-bands",
            );
            self.log_failure(&error);
            return Break(Some(banded.count > 0));
        }
        if banded.count == 0 {
            self.split_front_unit(index);
            return Continue(());
        }
        redlnx_common::trace_event!(
            "preview_run_developed",
            "width={} height={} need_mib={} budget_mib={} banded={:?} left={:?}",
            canvas.0,
            canvas.1,
            need >> 20,
            budget >> 20,
            &kinds[..banded.count],
            &kinds[banded.count..]
        );
        note_routing(
            &mut self.last_routing_reason,
            GpuRoutingReason::GpuPlanned,
            "chain-bands",
        );
        self.split_run(index, banded.count);
        Break(Some(true))
    }

    /// Split off the unbandable front of `runs[index]` (one op, or the whole
    /// atomic span starting at index 0) so the ops after it keep their own run.
    fn split_front_unit(&mut self, index: usize) {
        let at = atomic_span_covering(&self.runs[index].ops, 1).map_or(1, |span| span.end + 1);
        self.split_run(index, at);
    }

    /// Make the ops of the run at `index` from `at` on the next run, which the
    /// device takes at its first op's row. A split never cuts an atomic span.
    fn split_run(&mut self, index: usize, at: usize) {
        let run = &mut self.runs[index];
        if at == 0 || at >= run.ops.len() || atomic_span_covering(&run.ops, at).is_some() {
            return;
        }
        let rest = ChainRun {
            ops: run.ops.split_off(at),
            regional: run.regional,
        };
        self.runs.insert(index + 1, rest);
    }

    /// The presenter's fast path: execute the run whose first op is `op` and
    /// hand the frame back on the device, without the final readback. Same
    /// admission contract as [`Self::advance`]; a refusal returns `None` with
    /// `image` untouched, so the caller re-runs the rows on the readback path.
    /// A geometry run is never terminal: its frame would not match the CPU
    /// mirror's dimensions.
    pub fn advance_terminal(
        &mut self,
        op: ChainOpKind,
        image: &LinearImage,
        should_abort: &dyn Fn() -> bool,
    ) -> Option<GpuImage> {
        if self.done(op) {
            return self.resident.take();
        }
        let (index, ctx, _permit) = self.terminal_run(
            op,
            image.width,
            image.height,
            image.pixels.is_empty(),
            should_abort,
        )?;
        let t = Instant::now();
        let frame = match self
            .resident
            .take()
            .filter(|f| f.width == image.width && f.height == image.height)
        {
            Some(frame) => frame,
            None => match GpuImage::upload(&ctx, image) {
                Ok(frame) => frame,
                Err(err) => {
                    note_routing(
                        &mut self.last_routing_reason,
                        GpuRoutingReason::GpuErrorFallback,
                        "terminal-chain",
                    );
                    self.log_failure(&err);
                    return None;
                }
            },
        };
        let upload = t.elapsed();
        self.finish_terminal(&ctx, index, frame, upload)
    }

    /// [`Self::advance_terminal`] on a frame the caller already holds on the
    /// device — a region cut from a resident canvas: no host image and no
    /// upload.
    pub fn advance_terminal_resident(
        &mut self,
        op: ChainOpKind,
        frame: GpuImage,
        should_abort: &dyn Fn() -> bool,
    ) -> Option<GpuImage> {
        let (index, ctx, _permit) =
            self.terminal_run(op, frame.width, frame.height, false, should_abort)?;
        self.finish_terminal(&ctx, index, frame, Duration::ZERO)
    }

    /// The run a terminal advance executes, the device it runs on, and the
    /// permits it holds: `None` = refused or cancelled while waiting for its
    /// permits, reason noted.
    fn terminal_run(
        &mut self,
        op: ChainOpKind,
        width: u32,
        height: u32,
        empty: bool,
        should_abort: &dyn Fn() -> bool,
    ) -> Option<(
        usize,
        context::GpuLease,
        Option<crate::gpu::export_admission::Residency>,
    )> {
        let Some(index) = self
            .runs
            .iter()
            .position(|r| r.ops.first().map(OpPayload::kind) == Some(op))
        else {
            self.note_unavailable_run(op, "terminal-chain");
            return None;
        };
        let run = &self.runs[index];
        if run.output_dimensions().is_some() || run.is_empty() || empty {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::UnsupportedCase,
                "terminal-chain",
            );
            return None;
        }
        let Some(ctx) = context::current() else {
            let reason = if context::external_compute_paused() {
                GpuRoutingReason::AdmissionRefused
            } else {
                GpuRoutingReason::NoDevice
            };
            note_routing(&mut self.last_routing_reason, reason, "terminal-chain");
            return None;
        };
        let Ok(permit) = self.admit_run(&self.runs[index], width, height, should_abort) else {
            note_routing(
                &mut self.last_routing_reason,
                GpuRoutingReason::Cancelled,
                "terminal-chain",
            );
            return None;
        };
        Some((index, ctx, permit))
    }

    fn finish_terminal(
        &mut self,
        ctx: &GpuContext,
        index: usize,
        frame: GpuImage,
        upload: Duration,
    ) -> Option<GpuImage> {
        let run = &self.runs[index];
        match apply_run_ops(ctx, &frame, run) {
            Ok(ops) => {
                redlnx_common::trace_event!(
                    "run",
                    "where=gpu-whole path=terminal {}",
                    run_fields(
                        &run.kinds(),
                        &ChainTimings {
                            upload,
                            ops,
                            ..ChainTimings::default()
                        }
                    )
                );
                self.timings.accumulate(ChainTimings {
                    upload,
                    ops,
                    ..ChainTimings::default()
                });
                self.done.extend(run.kinds());
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuPlanned,
                    "terminal-chain",
                );
                GPU_PATH_LOGGED.get_or_init(|| {
                    redlnx_common::trace_event!(
                        "gpu_chain_terminal_run",
                        "backend={} adapter={}",
                        redlnx_common::trace::quoted(&ctx.backend.to_string()),
                        redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                    );
                });
                Some(frame)
            }
            Err(err) => {
                note_routing(
                    &mut self.last_routing_reason,
                    GpuRoutingReason::GpuErrorFallback,
                    "terminal-chain",
                );
                self.log_failure(&err);
                None
            }
        }
    }

    fn log_failure(&self, err: &str) {
        log_gpu_failure("chain", err);
    }
}

/// Whether a device run failed because the device refused memory: the words
/// the error scopes of the spatial path give wgpu's out-of-memory filter
/// (`plumbing::allocate`, the frame copy, the crop and the submission scopes,
/// the retouch pass). Every other failure keeps the CPU fallback.
fn out_of_memory(error: &str) -> bool {
    error.contains("out-of-memory") || error.contains("out of memory")
}

fn log_gpu_failure(target: &'static str, err: &str) {
    if GPU_ERROR_LOGGED.set(()).is_ok() {
        tracing::warn!("GPU {target} failed ({err}); the whole run falls back to CPU");
    } else {
        redlnx_common::trace_event!(
            "gpu_retry_failed",
            "msg=\"GPU {target} failed again ({err}), CPU fallback\""
        );
    }
}

#[cfg(test)]
#[path = "chain_display_tail_planning.rs"]
mod display_tail_planning;
