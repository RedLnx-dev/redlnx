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
// Render orchestrator. The order of operations is `op_table::OPERATOR_CHAIN`.
//
// The working buffer is scene-referred linear Rec.2020 (D65) — see
// `color.rs::build_cam_to_working`.
// sRGB is only the default output space, reached at the display/encode tail.

use std::borrow::Cow;

use image::{ImageBuffer, Rgb};
use rayon::prelude::*;
use redlnx_common::{DevelopSettings, ExifMetadata};
use redlnx_core::RawLinearFrame;

use crate::Result;
use crate::color::{srgb_encode, srgb_quantize_u8};
use crate::display_domain::{DisplayLinearDomain, SeamRemap};
use crate::operators::basic::film_negative;
use crate::operators::colour;
use crate::operators::colour::camera_profile_presets::CameraProfileBaseline;
use crate::operators::curve;
use crate::operators::detail;
use crate::operators::geometry::lens::MeasuredCa;
use crate::operators::{ai_denoise, ai_denoise_bayer, highlights};

/// Working buffer: linear scene-referred Rec.2020 (D65 primaries), 3 channels,
/// row-major, top-left origin. Values may exceed `[0, 1]` for highlights and
/// fall below `0.0` during intermediate ops; clamping is the encoder's job.
///
/// The struct carries several domains at different seams; producer and consumer
/// must agree on which one is live:
///
/// - camera-linear (DNG List3, demosaic input/output): normalized sensor RGB,
///   can carry recovered-highlight headroom above 1 (`highlight_headroom` is
///   folded in before List3 — see `dng_opcode`);
/// - scene-linear working (the develop chain): linear Rec.2020 D65, signed;
///   negative lobes are out-of-gamut light, not errors;
/// - display-linear at the display-referred seam: `[0, 1]` in the profile
///   named by `display_domain::DisplayLinearDomain` (the resolved output
///   profile, or sRGB when a look/non-raw path pinned it);
/// - encoded output: the OETF (`to_srgb_u8` / `to_output_u8`) and the encoders
///   own that step.
///
/// The monitor transform is never applied to this struct: it belongs to preview
/// presentation only (`app::display_cm`).
#[derive(Clone, Debug)]
pub struct LinearImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f32; 3]>,
}

impl LinearImage {
    pub fn pixel_count(&self) -> usize {
        (self.width as usize) * (self.height as usize)
    }
}

/// Copy `region` out of `canvas` as its own buffer. `region` is in the canvas
/// pixel grid and must already be validated against its extent (see
/// `FrameRegion::validated`): the regional tail is fed this smaller buffer, so
/// the pixels outside the requested region are never developed. The caller
/// keeps the canvas/origin provenance; this returns pixels only.
pub fn region_image(
    canvas: &LinearImage,
    region: crate::frame_context::FrameRegion,
) -> LinearImage {
    debug_assert!(
        region.validated((canvas.width, canvas.height)).is_ok(),
        "region_image: {region:?} is not a region of {}x{}",
        canvas.width,
        canvas.height
    );
    let canvas_w = canvas.width as usize;
    let (x0, y0) = (region.x0 as usize, region.y0 as usize);
    let width = region.width as usize;
    let pixels = fill_rows(width, region.height as usize, |y, row| {
        let start = (y0 + y) * canvas_w + x0;
        row.copy_from_slice(&canvas.pixels[start..start + width]);
    });
    LinearImage {
        width: region.width,
        height: region.height,
        pixels,
    }
}

/// Copy `region` out of a per-pixel row-major map that covers the same canvas
/// (`canvas_width` is that map's row stride). The spatial/global analyses the
/// regional tail depends on (the ToneLog EV map, the chroma scale map) are
/// resolved on the full canvas; this carries their region values to the
/// regional application, which must read exactly the full-frame map.
pub fn region_map(
    map: &[f32],
    canvas_width: u32,
    region: crate::frame_context::FrameRegion,
) -> Vec<f32> {
    let canvas_w = canvas_width as usize;
    let (x0, y0) = (region.x0 as usize, region.y0 as usize);
    let (width, height) = (region.width as usize, region.height as usize);
    let end = (y0 + height) * canvas_w;
    debug_assert!(
        x0 + width <= canvas_w && end >= width && end <= map.len(),
        "region_map: map does not cover {region:?} at stride {canvas_width}"
    );
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        let start = (y0 + y) * canvas_w + x0;
        out.extend_from_slice(&map[start..start + width]);
    }
    out
}

pub(crate) fn resize_dimensions(width: u32, height: u32, max_dim: u32) -> Option<(u32, u32)> {
    let max_side = width.max(height);
    if max_side == 0 || max_side <= max_dim {
        return None;
    }
    let scale = max_dim as f32 / max_side as f32;
    let new_w = ((width as f32 * scale).round() as u32).max(1);
    let new_h = ((height as f32 * scale).round() as u32).max(1);
    Some((new_w, new_h))
}

pub(crate) fn resize_pixels(
    src: &[[f32; 3]],
    src_w: usize,
    src_h: usize,
    new_w: usize,
    new_h: usize,
) -> Vec<[f32; 3]> {
    resize_pixels_cancellable(src, src_w, src_h, new_w, new_h, &|| false)
        .expect("never-abort predicate cannot supersede a resize")
}

/// The source taps of output sample `index` along one axis, `(pixel, weight)`.
///
/// A reducing axis averages the source area the output pixel covers — the box
/// `[index, index + 1) * src / dst` in pixel-edge coordinates, each source
/// pixel weighted by its overlap. Point-sampling four pixels there, as a plain
/// bilinear does, leaves the per-pixel noise at its native amplitude: a 3:1
/// preview of a high-ISO frame then shows aliased grain the full-resolution
/// photo, seen at the same size, does not have. An enlarging axis keeps the
/// pixel-centre bilinear. `resample.wgsl` mirrors both, expression for
/// expression.
fn axis_taps(src: usize, dst: usize, index: usize) -> Vec<(usize, f32)> {
    if src <= dst {
        let centre = (index as f32 + 0.5) * (src as f32) / (dst as f32) - 0.5;
        let floor = centre.floor() as i32;
        let frac = centre - floor as f32;
        let last = src as i32 - 1;
        return vec![
            (floor.clamp(0, last) as usize, 1.0 - frac),
            ((floor + 1).clamp(0, last) as usize, frac),
        ];
    }
    let start = (index as f32) * (src as f32) / (dst as f32);
    let end = ((index + 1) as f32) * (src as f32) / (dst as f32);
    let first = start.floor() as usize;
    let past = (end.ceil() as usize).min(src).max(first + 1);
    let overlap = |pixel: usize| end.min((pixel + 1) as f32) - start.max(pixel as f32);
    let total: f32 = (first..past).map(overlap).sum();
    (first..past)
        .map(|pixel| (pixel.min(src - 1), overlap(pixel) / total))
        .collect()
}

fn resize_pixels_cancellable(
    src: &[[f32; 3]],
    src_w: usize,
    src_h: usize,
    new_w: usize,
    new_h: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<[f32; 3]>> {
    let columns: Vec<Vec<(usize, f32)>> = (0..new_w).map(|x| axis_taps(src_w, new_w, x)).collect();
    fill_rows_cancellable(new_w, new_h, should_abort, |y, row| {
        let rows = axis_taps(src_h, new_h, y);
        for (dst, taps) in row.iter_mut().zip(&columns) {
            let mut out = [0.0_f32; 3];
            for &(sy, wy) in &rows {
                let line = &src[sy * src_w..(sy + 1) * src_w];
                let mut across = [0.0_f32; 3];
                for &(sx, wx) in taps {
                    for c in 0..3 {
                        across[c] += line[sx][c] * wx;
                    }
                }
                for c in 0..3 {
                    out[c] += across[c] * wy;
                }
            }
            *dst = out;
        }
    })
}

/// [`resize_max_dim`] that reads the source pixels and allocates only the
/// destination plane. Callers that must retain a large source avoid cloning it
/// merely to satisfy the mutating resize API.
pub fn resized_max_dim(image: &LinearImage, max_dim: u32) -> LinearImage {
    let Some((new_w, new_h)) = resize_dimensions(image.width, image.height, max_dim) else {
        return image.clone();
    };
    let pixels = resize_pixels(
        &image.pixels,
        image.width as usize,
        image.height as usize,
        new_w as usize,
        new_h as usize,
    );
    LinearImage {
        width: new_w,
        height: new_h,
        pixels,
    }
}

/// Area-averaging downscale on the f32 buffer (see [`axis_taps`]): every
/// output pixel is the mean of the source area it covers, so a reduced preview
/// or export carries the noise the full frame shows at that size.
pub fn resize_max_dim(image: &mut LinearImage, max_dim: u32) {
    let completed = resize_max_dim_cancellable(image, max_dim, &|| false);
    debug_assert!(completed);
}

/// [`resize_max_dim`] under the interactive path's cooperative-abort contract
/// (see [`fill_rows_cancellable`]). `false` = superseded, and `image` is then
/// left exactly as it came in: the destination plane is built to the side and
/// swapped in only on completion, so an abort can never hand a caller a buffer
/// whose dims and pixels disagree.
pub(crate) fn resize_max_dim_cancellable(
    image: &mut LinearImage,
    max_dim: u32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let Some((new_w, new_h)) = resize_dimensions(image.width, image.height, max_dim) else {
        return true;
    };
    let Some(resized) = resize_pixels_cancellable(
        &image.pixels,
        image.width as usize,
        image.height as usize,
        new_w as usize,
        new_h as usize,
        should_abort,
    ) else {
        return false;
    };
    image.width = new_w;
    image.height = new_h;
    image.pixels = resized;
    true
}

/// Crop a sub-rectangle out of a `LinearImage`. Top-left origin, row-major;
/// `(x, y)` is the top-left of the window and `(w, h)` its size, all in pixels.
///
/// The caller must pass a window fully inside the image — this is an internal
/// primitive (the preview ROI path clamps before calling), so it panics on an
/// out-of-bounds window rather than silently clamping. A plain row-slice copy:
/// no resampling, so the cropped pixels are bit-identical to the source's.
pub fn crop_linear(image: &LinearImage, x: u32, y: u32, w: u32, h: u32) -> LinearImage {
    let iw = image.width as usize;
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    debug_assert!(x + w <= image.width as usize && y + h <= image.height as usize);
    let mut pixels = Vec::with_capacity(w * h);
    for row in 0..h {
        let start = (y + row) * iw + x;
        pixels.extend_from_slice(&image.pixels[start..start + w]);
    }
    LinearImage {
        width: w as u32,
        height: h as u32,
        pixels,
    }
}

/// Auxiliary inputs that are not part of `DevelopSettings` but shape the
/// final pixels — EXIF orientation and ISO, camera identity, size cap, denoise
/// inputs, lens correction.
#[derive(Clone, Debug, Default)]
pub struct RenderContext {
    /// EXIF Orientation tag (1..=8) read from the RAW. `None` skips the
    /// rotate/flip pass and the frame stays in sensor coordinates.
    pub exif_orientation: Option<u16>,
    /// EXIF ISO for the Poisson-Gauss sensor noise model (`crate::noise_model`).
    /// `None` uses the fallback ISO in `SensorNoise::for_frame`.
    pub iso: Option<u32>,
    /// EXIF maker/model (rawler `clean_make` / `clean_model`), so the NR
    /// operator resolves the measured per-camera noise profile
    /// (`crate::noise_profiles_db`). `None` ⇒ analytic fallback.
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    /// Optional max long-side dimension. When set, the linear buffer is
    /// downscaled right after demosaic, so every downstream operator runs
    /// on the smaller buffer. `None` keeps native resolution.
    pub max_dimension: Option<u32>,
    /// Enable full-strength in-pipeline AI raw denoise for export/CLI. Develop
    /// preview passes its session-only blend through the preview-base API.
    pub denoise: bool,
    /// Where this photo's denoised plane is stored, so the inference is paid
    /// once. `None` (no catalog behind the render: CLI, tests, batch harness)
    /// recomputes from the setting, which is the same picture at a cost.
    pub denoise_plane: Option<crate::denoise_plane::DenoisePlaneStore>,
    /// Immutable Settings/runtime/GPU projection for every NR consumer.
    /// `None` is valid only while denoise is off (tests and non-product callers).
    pub nr_plan: Option<std::sync::Arc<crate::nr_execution::NrExecutionPlan>>,
    pub nr_model: Option<redlnx_common::AiDenoiseModel>,
    pub source_path: Option<std::path::PathBuf>,
    /// Resolved lens-profile corrections (lensfun coeffs, half-diagonal
    /// normalisation), resolved from EXIF in `redlnx-engine`. `None` = no-op.
    /// Unscaled: the per-edit enable and 0..100 scales come from
    /// `adj.lens_corrections` at develop time.
    pub lens_profile: Option<crate::operators::geometry::lens::ResolvedLensCorrection>,
}

impl RenderContext {
    /// Capture identity: orientation plus the ISO + body `SensorNoise::for_frame`
    /// resolves the noise model from. Export and develop share this one
    /// constructor.
    pub fn from_exif(exif: &ExifMetadata) -> Self {
        Self {
            exif_orientation: exif.orientation,
            iso: exif.iso,
            camera_make: exif.make.clone(),
            camera_model: exif.model.clone(),
            ..Self::default()
        }
    }
}

pub fn render(frame: &RawLinearFrame, adj: &DevelopSettings) -> Result<LinearImage> {
    render_with(frame, adj, &RenderContext::default())
}

// Tonal path: the scene-referred LOG band model (`tone_log::apply`) owns the
// four levers and the display Output Transform is always the CAM ODT.

/// The six tone levers as the unified curve's parameters (`crs:*2012 / 100` for
/// the −100..100 sliders; exposure in EV). One place, so the full render and the
/// preview feed the curve identically.
pub(crate) fn tone_curve_params(
    adj: &DevelopSettings,
) -> colour::tone_curve_unified::ToneCurveParams {
    // The four tonal levers belong to the scene-referred LOG band model
    // (`tone_log::apply`, before the CAM tonescale), so they are zeroed here to
    // avoid double-counting; only exposure + contrast shape the tonescale J.
    // Exception: Whites plus on a raw (`scene_whites`).
    colour::tone_curve_unified::ToneCurveParams {
        exposure_ev: adj.exposure,
        contrast: adj.contrast as f32 / 100.0,
        highlights: 0.0,
        shadows: 0.0,
        whites: adj.whites as f32 / 100.0 - scene_whites(adj),
        blacks: 0.0,
    }
}

/// The Whites the scene-referred tone row applies. On a raw, Whites plus rolls
/// the ODT curve's top toward white instead (`tone_curve_params`): applied as a
/// scene band before the ODT its lift vanished into the shoulder, while the
/// reference brings 10-75% of a bright zone to display 0.95 at +56 (measured on
/// 42 reference renders). A rendered source's output transform has no
/// tonescale, so there all of Whites stays in the row.
pub fn scene_whites(adj: &DevelopSettings) -> f32 {
    let whites = adj.whites as f32 / 100.0;
    if adj.rendered_source {
        whites
    } else {
        whites.min(0.0)
    }
}

pub(crate) fn chroma_scale_params(
    adj: &DevelopSettings,
) -> colour::chroma_lever::ChromaScaleParams {
    colour::chroma_lever::ChromaScaleParams {
        chroma_contrast: adj.chroma_contrast as f32 / 100.0,
        exposure_ev: adj.exposure,
        zones: colour::chroma_lever::TonalZoneTable::from_set(&adj.tonal_zones),
    }
}

/// Revocable immutable device frame of one Tonescale preview checkpoint,
/// keyed on the checkpoint's parameters. It only permits reading in place and
/// a checked device-to-device seed for a disposable display-tail working
/// frame. The checkpoint's host copy, when it has none, is read back from here
/// on demand; once revoked, the checkpoint is a miss recomputed from its
/// spatial input.
#[cfg(feature = "gpu")]
#[derive(Clone)]
pub struct TonescaleDeviceCheckpoint {
    frame: std::sync::Arc<crate::gpu::context::ResidentSlot<crate::gpu::spatial::GpuImage>>,
    params_hash: u64,
    width: u32,
    height: u32,
    /// The ToneLog row's lever-free analysis of the frame, measured on the
    /// first display run that needs it and kept for the checkpoint's life.
    tone: std::sync::Arc<
        std::sync::Mutex<Option<std::sync::Arc<crate::gpu::spatial::tone_log_gpu::FrameAnalysis>>>,
    >,
}

#[cfg(feature = "gpu")]
impl TonescaleDeviceCheckpoint {
    pub(crate) fn park_matching(
        frame: crate::gpu::spatial::GpuImage,
        (width, height): (u32, u32),
        params_hash: u64,
    ) -> Option<Self> {
        if (frame.width, frame.height) != (width, height) {
            return None;
        }
        let slot = crate::gpu::context::ResidentSlot::new();
        if slot.replace_or_keep(frame, |_, _| false).is_some() {
            return None;
        }
        Some(Self {
            frame: std::sync::Arc::new(slot),
            params_hash,
            width,
            height,
            tone: Default::default(),
        })
    }

    /// The ToneLog row's lever-free analysis of the resident frame at
    /// `exposure_ev`: measured once, then reused while the levers move. `None`
    /// = identity miss, revoked mirror or no device.
    fn tone_analysis(
        &self,
        params_hash: u64,
        exposure_ev: f32,
    ) -> Option<std::sync::Arc<crate::gpu::spatial::tone_log_gpu::FrameAnalysis>> {
        let mut slot = self.tone.lock().ok()?;
        if let Some(analysis) = slot
            .as_ref()
            .filter(|analysis| analysis.exposure_ev() == exposure_ev)
        {
            return Some(std::sync::Arc::clone(analysis));
        }
        let ctx = crate::gpu::context::current()?;
        let analysis = self
            .read_matching(params_hash, (self.width, self.height), |frame| {
                crate::gpu::spatial::tone_log_gpu::analyse_frame(&ctx, frame, exposure_ev)
            })?
            .map_err(|error| tracing::warn!(%error, "tone analysis of the checkpoint failed"))
            .ok()?;
        let analysis = std::sync::Arc::new(analysis);
        *slot = Some(std::sync::Arc::clone(&analysis));
        Some(analysis)
    }

    /// The checkpoint this twin is the device side of, with no host copy: it
    /// shares the twin's slot, so one allocation serves both and a revocation
    /// empties both.
    pub(crate) fn slot(
        &self,
    ) -> &std::sync::Arc<crate::gpu::context::ResidentSlot<crate::gpu::spatial::GpuImage>> {
        &self.frame
    }

    pub(crate) fn device_checkpoint(&self) -> crate::preview::PreviewCheckpoint {
        crate::preview::PreviewCheckpoint::device_only(
            std::sync::Arc::clone(&self.frame),
            self.width,
            self.height,
        )
    }

    pub fn resident_bytes(&self) -> usize {
        self.frame
            .map(|_| {
                (self.width as usize)
                    .saturating_mul(self.height as usize)
                    .saturating_mul(std::mem::size_of::<[f32; 4]>())
            })
            .unwrap_or(0)
    }

    /// Run `read` on the resident frame in place, under the same identity check
    /// as [`Self::copy_working`]. `read` must not write the frame: it is the
    /// immutable seed of every later display run. `None` = identity miss or
    /// the mirror was revoked.
    fn read_matching<R>(
        &self,
        params_hash: u64,
        extent: (u32, u32),
        read: impl FnOnce(&crate::gpu::spatial::GpuImage) -> R,
    ) -> Option<R> {
        if self.params_hash != params_hash || (self.width, self.height) != extent {
            return None;
        }
        self.frame.map(read)
    }

    fn copy_working(
        &self,
        params_hash: u64,
        width: u32,
        height: u32,
    ) -> std::result::Result<Option<(crate::gpu::spatial::GpuImage, std::time::Duration)>, String>
    {
        if self.params_hash != params_hash || (self.width, self.height) != (width, height) {
            return Ok(None);
        }
        let Some(ctx) = crate::gpu::context::current() else {
            return Ok(None);
        };
        let started = std::time::Instant::now();
        self.frame
            .map(|frame| frame.copy_checked(&ctx, width, height))
            .transpose()
            .map(|copy| copy.map(|frame| (frame, started.elapsed())))
    }
}

#[cfg(feature = "gpu")]
pub struct ResidentCheckpointDisplay {
    pub frame: crate::presenter::DisplayReadyGpuFrame,
    pub device_copy_us: u128,
    pub display_ops_us: u128,
}

/// The limit gamut a preview display tail closes on: `requested` (the monitor's
/// profile) unless a look LUT pins it to sRGB, resolved on the same LUT set the
/// tail applies so every arm of one render closes on one profile.
pub fn preview_display_target(
    requested: crate::color::OutputProfile,
    adj: &DevelopSettings,
    post_luts: &[crate::PostLut],
) -> crate::display_domain::DisplayTailTarget {
    crate::display_domain::DisplayTailTarget::resolve(
        requested,
        &crate::operators::effect::display_looks::prepend(adj, post_luts),
    )
}

#[cfg(feature = "gpu")]
fn planned_display_tail(
    adj: &DevelopSettings,
    post_luts: &[crate::PostLut],
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::operators::curve::local::Stack>,
) -> Option<(
    crate::gpu::spatial::chain::ChainRun,
    crate::gpu::spatial::chain::ChainOpKind,
)> {
    let effect_luts = crate::operators::effect::display_looks::prepend(adj, post_luts);
    let post_luts = effect_luts.as_ref();
    use crate::gpu::spatial::chain::plan_display_tail;

    let chroma = chroma_scale_params(adj);
    let curve = colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
        .with_rendered_source(adj.rendered_source);
    let profile = colour::camera_profile::baseline_from_profile(&adj.camera_profile);
    let mut tables = curve::display_curve_tables(
        profile,
        &crate::operators::curve::settings_for_treatment(adj),
    );
    tables.dcp = adj.dcp_look.clone();
    let run = plan_display_tail(
        crate::gpu::spatial::tone_log_gpu::ToneLogParams::from_adjustments(adj),
        &curve,
        chroma,
        &tables,
        post_luts,
        odt,
        local_curves,
    );
    let first = run.kinds().first().copied()?;
    Some((run, first))
}

/// Execute the complete display tail into a device-resident terminal frame.
/// The unchanged host checkpoint remains the atomic CPU fallback when planning,
/// device admission, cancellation, or external-compute eviction refuses it.
/// `odt` is the limit gamut from [`preview_display_target`], for every arm of
/// the render; the export resolves its own.
#[cfg(feature = "gpu")]
pub fn render_display_terminal(
    image: &LinearImage,
    adj: &DevelopSettings,
    post_luts: &[crate::PostLut],
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    key: crate::presenter::PreviewFrameKey,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<crate::presenter::DisplayReadyGpuFrame> {
    use crate::gpu::spatial::chain::{PlannedChains, ResidentLifetime};
    use crate::presenter::{DisplayReadyGpuFrame, TerminalStageProof};

    if should_abort() {
        return None;
    }
    // A carrier the device run cannot execute must not silently drop the
    // curve: refuse the resident arm so the caller's CPU tail applies it.
    if local_curves.is_some_and(|stack| stack.is_active() && !curve::local::engages(image, stack)) {
        return None;
    }
    let (run, first) = planned_display_tail(adj, post_luts, odt, local_curves)?;
    let mut display = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let frame = display.advance_terminal(first, image, should_abort)?;
    if should_abort() {
        return None;
    }
    Some(
        DisplayReadyGpuFrame::new(frame, key, TerminalStageProof::mint()).with_display_profile(odt),
    )
}

/// Execute the display tail from an immutable Tonescale device checkpoint of
/// `canvas`'s extent; no host pixels are read. Any identity miss, eviction,
/// cancellation, or copy failure returns `None`, and the caller falls back on
/// the checkpoint's host side (read back on demand) atomically.
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_display_terminal_from_tonescale_checkpoint<'a>(
    checkpoint: &TonescaleDeviceCheckpoint,
    canvas: impl Into<crate::preview::CanvasRef<'a>>,
    adj: &DevelopSettings,
    post_luts: &[crate::PostLut],
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    key: crate::presenter::PreviewFrameKey,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<ResidentCheckpointDisplay> {
    use crate::gpu::spatial::chain::{PlannedChains, ResidentLifetime};
    use crate::presenter::{DisplayReadyGpuFrame, TerminalStageProof};

    if should_abort() {
        return None;
    }
    let (width, height) = canvas.into().extent();
    if local_curves.is_some_and(|stack| {
        stack.is_active() && !curve::local::engages_extent(width, height, stack)
    }) {
        return None;
    }
    let params_hash = crate::param_hash::tonescale_checkpoint_params_hash(adj);
    let (working, copy) = match checkpoint.copy_working(params_hash, width, height) {
        Ok(Some(copy)) => copy,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "GPU tonescale checkpoint copy failed; using host mirror");
            return None;
        }
    };
    if should_abort() {
        return None;
    }
    let (run, first) = planned_display_tail(adj, post_luts, odt, local_curves)?;
    let tone = crate::gpu::spatial::tone_log_gpu::resolve(
        crate::gpu::spatial::tone_log_gpu::ToneLogParams::from_adjustments(adj),
    )
    .and_then(|payload| checkpoint.tone_analysis(params_hash, payload.params().exposure_ev));
    let run = match tone {
        Some(analysis) => run.with_tone_analysis(analysis),
        None => run,
    };
    let mut display = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let frame = display.advance_terminal_resident(first, working, should_abort)?;
    if should_abort() {
        return None;
    }
    Some(ResidentCheckpointDisplay {
        frame: DisplayReadyGpuFrame::new(frame, key, TerminalStageProof::mint())
            .with_display_profile(odt),
        device_copy_us: copy.as_micros(),
        display_ops_us: display.timings().ops.as_micros(),
    })
}

/// The regional shape of [`planned_display_tail`]: the ToneLog EV map, its
/// frame-global anchor and the chroma plane were resolved on the full canvas by
/// the caller and arrive already sliced to the region. No EIGF is re-derived on
/// the cut and no readback is paid to recover the anchor.
#[cfg(feature = "gpu")]
fn planned_display_tail_resolved(
    adj: &DevelopSettings,
    post_luts: &[crate::PostLut],
    local_curves: Option<&crate::operators::curve::local::Stack>,
    analysis: crate::gpu::spatial::tone_log_gpu::ResolvedAnalysis,
    odt: crate::color::OutputProfile,
) -> Option<(
    crate::gpu::spatial::chain::ChainRun,
    crate::gpu::spatial::chain::ChainOpKind,
)> {
    let effect_luts = crate::operators::effect::display_looks::prepend(adj, post_luts);
    let post_luts = effect_luts.as_ref();
    use crate::gpu::spatial::chain::plan_display_tail_resolved;

    let curve = colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
        .with_rendered_source(adj.rendered_source);
    let profile = colour::camera_profile::baseline_from_profile(&adj.camera_profile);
    let mut tables = curve::display_curve_tables(
        profile,
        &crate::operators::curve::settings_for_treatment(adj),
    );
    tables.dcp = adj.dcp_look.clone();
    let run = plan_display_tail_resolved(
        crate::gpu::spatial::tone_log_gpu::ToneLogParams::from_adjustments(adj),
        analysis,
        &curve,
        &tables,
        post_luts,
        odt,
        local_curves,
    );
    let first = run.kinds().first().copied()?;
    Some((run, first))
}

/// The full-canvas analysis a regional display run consumes: the ToneLog EIGF
/// EV map, its frame-global anchor and the chroma scale map, all covering the
/// canvas. Resolved once and reusable for every region of the same canvas and
/// the same analysis inputs: a pan changes the region, not this; an exposure or
/// chroma edit on the same canvas does, and [`RegionAnalysis::serves`] says so.
pub struct RegionAnalysis {
    pub anchor: f32,
    /// [`crate::param_hash::region_analysis_params_hash`] of the edit this was
    /// resolved for. The canvas identity is the holder's: the tonescale slot.
    pub params_hash: u64,
    pub producer: AnalysisProducer,
    canvas: (u32, u32),
    planes: AnalysisPlanes,
}

/// Which arm resolved a [`RegionAnalysis`]. Each regional arm is the crop of
/// its OWN full-frame route: the device display run derives the EIGF, the
/// anchor and the chroma plane on the device, the host tail on the host, and
/// the two agree only within the declared tone-log CPU/GPU bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnalysisProducer {
    Host,
    Device,
}

enum AnalysisPlanes {
    /// Host planes; an empty EV map = the band levers were neutral.
    Host {
        ev_map: Vec<f32>,
        chroma_scales: Option<Vec<f32>>,
    },
    /// Device planes, parked between two render leases like every device
    /// allocation that outlives one: an external-compute pause revokes them and
    /// the analysis stops serving.
    #[cfg(feature = "gpu")]
    Device(crate::gpu::context::ResidentSlot<DevicePlanes>),
}

#[cfg(feature = "gpu")]
struct DevicePlanes {
    ev: Option<wgpu::Buffer>,
    chroma: Option<wgpu::Buffer>,
    stats: Option<crate::gpu::spatial::tone_log_gpu::FrameStats>,
    coarse: Option<crate::gpu::spatial::tone_log_gpu::CoarseTone>,
    context: Option<crate::gpu::spatial::tone_log_gpu::CanvasPlane>,
}

impl RegionAnalysis {
    /// Host bytes, or device bytes for a device analysis: either counts against
    /// the session budget of the slot that holds it, like the device twin.
    pub fn resident_bytes(&self) -> usize {
        match &self.planes {
            AnalysisPlanes::Host {
                ev_map,
                chroma_scales,
            } => {
                std::mem::size_of_val(ev_map.as_slice())
                    + chroma_scales.as_deref().map_or(0, std::mem::size_of_val)
            }
            #[cfg(feature = "gpu")]
            AnalysisPlanes::Device(slot) => slot
                .map(|planes| {
                    [
                        planes.ev.as_ref(),
                        planes.chroma.as_ref(),
                        planes.coarse.as_ref().map(|coarse| &coarse.plane.buffer),
                        planes.context.as_ref().map(|context| &context.buffer),
                    ]
                    .into_iter()
                    .flatten()
                    .map(|buffer| buffer.size() as usize)
                    .sum()
                })
                .unwrap_or(0),
        }
    }

    /// The host planes `(ev_map, chroma_scales)`; `None` for a device analysis.
    pub fn host_planes(&self) -> Option<(&[f32], Option<&[f32]>)> {
        match &self.planes {
            AnalysisPlanes::Host {
                ev_map,
                chroma_scales,
            } => Some((ev_map.as_slice(), chroma_scales.as_deref())),
            #[cfg(feature = "gpu")]
            AnalysisPlanes::Device(_) => None,
        }
    }

    /// Whether this analysis is the one `adj` needs on `canvas`: same analysis
    /// inputs, resolved for a canvas of these dimensions, and still resident. A
    /// stale, mis-sized or revoked analysis is refused whole, never sliced.
    pub fn serves(&self, canvas: &LinearImage, adj: &DevelopSettings) -> bool {
        self.serves_extent((canvas.width, canvas.height), adj)
    }

    /// [`Self::serves`] for a canvas known by its extent (a device-only one).
    pub fn serves_extent(&self, extent: (u32, u32), adj: &DevelopSettings) -> bool {
        self.params_hash == crate::param_hash::region_analysis_params_hash(adj)
            && self.canvas == extent
            && match &self.planes {
                AnalysisPlanes::Host { .. } => true,
                #[cfg(feature = "gpu")]
                AnalysisPlanes::Device(slot) => slot.map(|_| ()).is_some(),
            }
    }
}

/// Resolve [`RegionAnalysis`] on the full canvas with the host reference.
/// `None` = cancelled.
pub fn resolve_region_analysis(
    canvas: &LinearImage,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionAnalysis> {
    if should_abort() {
        return None;
    }
    let chroma_params = chroma_scale_params(adj);
    let chroma_scales = if chroma_params.is_active() {
        Some(colour::chroma_lever::scale_map(canvas, &chroma_params)?)
    } else {
        None
    };
    let (ev_map, anchor) = if colour::tone_log::levers_active(
        adj.highlights as f32 / 100.0,
        adj.shadows as f32 / 100.0,
        scene_whites(adj),
        adj.blacks as f32 / 100.0,
    ) {
        let analysis = colour::tone_log::analyse_cancellable(canvas, adj.exposure, should_abort)?;
        (analysis.ev_map, analysis.anchor)
    } else {
        (Vec::new(), 0.0)
    };
    Some(RegionAnalysis {
        anchor,
        params_hash: crate::param_hash::region_analysis_params_hash(adj),
        producer: AnalysisProducer::Host,
        canvas: (canvas.width, canvas.height),
        planes: AnalysisPlanes::Host {
            ev_map,
            chroma_scales,
        },
    })
}

/// Resolve [`RegionAnalysis`] on the full canvas with the device arm the
/// productive full-frame display run uses: the same EIGF passes, the same
/// frame anchor reduction and the same chroma kernel, on the same canvas
/// pixels, so a regional device run fed with it is the crop of that full-frame
/// run. The EV and chroma planes stay on the device; only the anchor's
/// histogram bins cross to the host, as in the full-frame run. `twin` is the
/// resident mirror of `canvas` when the checkpoint kept one (read in place, no
/// copy); otherwise the canvas host pixels are uploaded.
///
/// `None` = no device, a device refusal, a paused device, or a cancellation;
/// the caller keeps the host resolve as its declared fallback.
#[cfg(feature = "gpu")]
pub fn resolve_region_analysis_on_device<'a>(
    canvas: impl Into<crate::preview::CanvasRef<'a>>,
    twin: Option<&TonescaleDeviceCheckpoint>,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionAnalysis> {
    use crate::gpu::spatial::tone_log_gpu;

    if should_abort() {
        return None;
    }
    let canvas = canvas.into();
    let extent = canvas.extent();
    let tone_log = tone_log_gpu::ToneLogParams::from_adjustments(adj);
    // A device stage of the render's job: served from what the job holds, or
    // admitted like any other stage of the editor, before the device lease.
    let need = redlnx_common::resource_budget::need::bytes(
        tone_log_gpu::analyse_bytes_per_pixel(tone_log),
        extent.0,
        extent.1,
    );
    let part = crate::gpu::export_admission::job_part()
        .unwrap_or_else(|| crate::gpu::export_admission::interactive_part(need));
    let _permit = crate::gpu::export_admission::device_permit(need, part, should_abort)?;
    let ctx = crate::gpu::context::current()?;
    let chroma = chroma_scale_params(adj);
    let analyse = |frame: &crate::gpu::spatial::GpuImage| {
        tone_log_gpu::analyse_resident(&ctx, frame, tone_log, chroma)
    };
    let params_hash = crate::param_hash::tonescale_checkpoint_params_hash(adj);
    let resolved = match twin.and_then(|twin| twin.read_matching(params_hash, extent, analyse)) {
        Some(resolved) => resolved,
        None => crate::gpu::spatial::GpuImage::upload(&ctx, canvas.host()?)
            .and_then(|frame| analyse(&frame)),
    };
    let resolved = match resolved {
        Ok(resolved) => resolved,
        Err(error) => {
            tracing::warn!(%error, "GPU region analysis failed; using the host resolve");
            return None;
        }
    };
    if should_abort() {
        return None;
    }
    let slot = crate::gpu::context::ResidentSlot::new();
    let planes = DevicePlanes {
        ev: resolved.ev,
        chroma: resolved.chroma,
        stats: resolved.stats,
        coarse: resolved.coarse,
        context: resolved.context,
    };
    if slot.replace_or_keep(planes, |_, _| false).is_some() {
        return None;
    }
    Some(RegionAnalysis {
        anchor: resolved.anchor,
        params_hash: crate::param_hash::region_analysis_params_hash(adj),
        producer: AnalysisProducer::Device,
        canvas: extent,
        planes: AnalysisPlanes::Device(slot),
    })
}

/// [`resolve_region_analysis_on_device`] for a regional tonescale input whose
/// canvas was never developed whole (a zoom refine from an earlier cut). The
/// EIGF statistics and the frame anchor come from `reference`, the same edit's
/// tonescale canvas at a lower tier, mapped onto the region by `placement`;
/// only the per-pixel fit and the chroma kernel read the region. The analysis
/// covers the region buffer (its canvas is the region) and approximates the
/// native one: the full frame and the export always resolve their own.
///
/// `None` = no device, a device-only input that was revoked, a device refusal
/// or a cancellation; the caller develops the whole frame instead.
#[cfg(feature = "gpu")]
pub fn resolve_region_analysis_from_reference(
    region: &crate::preview::PreviewCheckpoint,
    region_twin: Option<&TonescaleDeviceCheckpoint>,
    reference: &crate::preview::PreviewCheckpoint,
    reference_twin: Option<&TonescaleDeviceCheckpoint>,
    placement: crate::gpu::spatial::tone_log_gpu::ReferencePlacement,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionAnalysis> {
    use crate::gpu::spatial::tone_log_gpu;

    if should_abort() {
        return None;
    }
    let ctx = crate::gpu::context::current()?;
    let params_hash = crate::param_hash::tonescale_checkpoint_params_hash(adj);
    let tone_log = tone_log_gpu::ToneLogParams::from_adjustments(adj);
    let chroma = chroma_scale_params(adj);
    let resolved =
        read_tonescale_frame(&ctx, params_hash, reference, reference_twin, |reference| {
            read_tonescale_frame(&ctx, params_hash, region, region_twin, |frame| {
                tone_log_gpu::analyse_resident_from_reference(
                    &ctx, frame, reference, placement, tone_log, chroma,
                )
            })
        });
    let resolved = match resolved {
        Ok(resolved) => resolved,
        Err(error) => {
            tracing::warn!(%error, "GPU reference region analysis failed");
            return None;
        }
    };
    if should_abort() {
        return None;
    }
    let slot = crate::gpu::context::ResidentSlot::new();
    let planes = DevicePlanes {
        ev: resolved.ev,
        chroma: resolved.chroma,
        stats: resolved.stats,
        coarse: resolved.coarse,
        context: resolved.context,
    };
    if slot.replace_or_keep(planes, |_, _| false).is_some() {
        return None;
    }
    Some(RegionAnalysis {
        anchor: resolved.anchor,
        params_hash: crate::param_hash::region_analysis_params_hash(adj),
        producer: AnalysisProducer::Device,
        canvas: region.dimensions(),
        planes: AnalysisPlanes::Device(slot),
    })
}

/// Read a tonescale checkpoint's device frame: its twin in place, or an upload
/// of its host pixels when it has no twin.
#[cfg(feature = "gpu")]
fn read_tonescale_frame<R>(
    ctx: &crate::gpu::context::GpuContext,
    params_hash: u64,
    checkpoint: &crate::preview::PreviewCheckpoint,
    twin: Option<&TonescaleDeviceCheckpoint>,
    mut read: impl FnMut(&crate::gpu::spatial::GpuImage) -> std::result::Result<R, String>,
) -> std::result::Result<R, String> {
    let extent = checkpoint.dimensions();
    if let Some(result) = twin.and_then(|twin| twin.read_matching(params_hash, extent, &mut read)) {
        return result;
    }
    let host = checkpoint
        .host()
        .ok_or("tonescale checkpoint has no resident pixels")?;
    read(&crate::gpu::spatial::GpuImage::upload(ctx, host)?)
}

/// The regional device arm of the display tail. `canvas` is the full-frame
/// prefix output; `region` is the rectangle the returned frame covers. The
/// spatial analyses the tail depends on (ToneLog EIGF EV map + frame anchor,
/// chroma scale map) are resolved on the full canvas and their values are
/// handed to the device already sliced, because resolving them on the cut
/// would develop a different photograph. Only the per-pixel stages run on the
/// region.
///
/// `None` = the request cannot be served on the device and the caller keeps its
/// host/whole-frame route: a region that does not fit the canvas, an engaged
/// local-curve carrier, a cancelled analysis, or any device refusal from
/// planning/admission. Nothing partial is ever published.
#[cfg(feature = "gpu")]
pub struct RegionalDisplayTerminal {
    pub frame: crate::presenter::DisplayReadyGpuFrame,
    pub display_ops_us: u128,
}

/// The display tail on `region` of `canvas`, with the canvas analysis
/// ([`resolve_region_analysis`]) resolved by the caller: a pan of the same
/// canvas reuses it and pays only the region's per-pixel work. With `twin`, the resident mirror of
/// `canvas`, the region is cut on the device and nothing is uploaded; a device
/// analysis is cut on the device too.
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_display_terminal_region_resolved<'a>(
    canvas: impl Into<crate::preview::CanvasRef<'a>>,
    twin: Option<&TonescaleDeviceCheckpoint>,
    region: crate::frame_context::FrameRegion,
    adj: &DevelopSettings,
    analysis: &RegionAnalysis,
    post_luts: &[crate::PostLut],
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    key: crate::presenter::PreviewFrameKey,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionalDisplayTerminal> {
    use crate::gpu::spatial::chain::{PlannedChains, ResidentLifetime};
    use crate::gpu::spatial::tone_log_gpu::{ResolvedAnalysis, ResolvedPlane};
    use crate::presenter::{DisplayReadyGpuFrame, TerminalStageProof};

    let canvas = canvas.into();
    let canvas_extent = canvas.extent();
    let canvas_width = canvas_extent.0;
    if should_abort() || !analysis.serves_extent(canvas_extent, adj) {
        return None;
    }
    let region = region.validated(canvas_extent).ok()?;
    // The local-curve weight maps are resolved on the full frame and have no
    // regional translation yet: an engaged carrier refuses the regional arm
    // whole, exactly like the host regional tail. A carrier that does not
    // engage this canvas is dropped, like the full-frame tail's filter.
    if local_curves
        .is_some_and(|stack| curve::local::engages_extent(canvas_extent.0, canvas_extent.1, stack))
    {
        return None;
    }
    let ctx = crate::gpu::context::current()?;
    let pixels = (region.width as usize) * (region.height as usize);
    let resolved = match &analysis.planes {
        AnalysisPlanes::Host {
            ev_map,
            chroma_scales,
        } => ResolvedAnalysis {
            ev_map: (!ev_map.is_empty())
                .then(|| ResolvedPlane::Host(region_map(ev_map, canvas_width, region))),
            anchor: analysis.anchor,
            chroma_scales: chroma_scales
                .as_deref()
                .map(|scales| ResolvedPlane::Host(region_map(scales, canvas_width, region))),
            stats: None,
            coarse: None,
            context: None,
        },
        AnalysisPlanes::Device(slot) => {
            let crop = |plane: &wgpu::Buffer, label: &str| {
                crate::gpu::spatial::plumbing::crop_rows(
                    &ctx,
                    plane,
                    canvas_width,
                    region,
                    std::mem::size_of::<f32>() as u64,
                    label,
                )
                .map(|buffer| ResolvedPlane::Device {
                    buffer,
                    len: pixels,
                })
            };
            let cut = slot.map(|planes| -> std::result::Result<ResolvedAnalysis, String> {
                Ok(ResolvedAnalysis {
                    ev_map: planes
                        .ev
                        .as_ref()
                        .map(|ev| crop(ev, "redlnx-region-ev"))
                        .transpose()?,
                    anchor: analysis.anchor,
                    chroma_scales: planes
                        .chroma
                        .as_ref()
                        .map(|chroma| crop(chroma, "redlnx-region-chroma"))
                        .transpose()?,
                    stats: planes.stats,
                    coarse: planes
                        .coarse
                        .as_ref()
                        .map(|coarse| coarse.shifted((region.x0, region.y0))),
                    context: planes
                        .context
                        .as_ref()
                        .map(|context| context.shifted((region.x0, region.y0))),
                })
            });
            match cut {
                Some(Ok(resolved)) => resolved,
                Some(Err(error)) => {
                    tracing::warn!(%error, "GPU region analysis crop failed");
                    return None;
                }
                None => return None,
            }
        }
    };
    let params_hash = crate::param_hash::tonescale_checkpoint_params_hash(adj);
    let cut_frame = twin
        .and_then(|twin| {
            twin.read_matching(params_hash, canvas_extent, |frame| frame.crop(&ctx, region))
        })
        .and_then(|cut| {
            cut.map_err(|error| tracing::warn!(%error, "GPU region image crop failed"))
                .ok()
        });
    drop(ctx);
    let (run, first) = planned_display_tail_resolved(adj, post_luts, None, resolved, odt)?;
    let mut display = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let frame = match cut_frame {
        Some(frame) => display.advance_terminal_resident(first, frame, should_abort)?,
        None => {
            display.advance_terminal(first, &region_image(canvas.host()?, region), should_abort)?
        }
    };
    if should_abort() {
        return None;
    }
    Some(RegionalDisplayTerminal {
        frame: DisplayReadyGpuFrame::new(frame, key, TerminalStageProof::mint())
            .with_display_profile(odt),
        display_ops_us: display.timings().ops.as_micros(),
    })
}

#[cfg(feature = "render-audit")]
pub fn audit_unified_tone_curve(adj: &DevelopSettings) -> colour::tone_curve_lut::UnifiedToneCurve {
    colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
        .with_rendered_source(adj.rendered_source)
}

/// Render with the default sRGB output profile (preview, test and batch
/// callers).
pub fn render_with(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
) -> Result<LinearImage> {
    render_with_profile(frame, adj, ctx, crate::color::OutputProfile::Srgb)
}

/// Render to a chosen output colour profile. The working space stays linear
/// Rec.2020; `output_profile` changes only the output stage (primaries, gamut
/// boundary) and the encoded TRC/ICC.
pub fn render_with_profile(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    output_profile: crate::color::OutputProfile,
) -> Result<LinearImage> {
    render_core(
        frame,
        adj,
        ctx,
        RenderTail::Display(output_profile),
        &[],
        &crate::operators::masks_semantic::NoRasterSource,
    )
}

/// [`render_with_profile`] plus post-develop LUTs (extracted look, pinned
/// look-pack) at the display-referred seam, after the CAM ODT and before any
/// output-profile remap, as in the preview. Empty slice = bit-identical to
/// [`render_with_profile`].
///
/// A look is baked in sRGB, so an engaged one closes the CAM ODT on sRGB and
/// remaps afterwards: sRGB colour in a wider container, not a wide-gamut render
/// (`display_domain`).
pub fn render_with_profile_luts(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    output_profile: crate::color::OutputProfile,
    post_luts: &[crate::PostLut],
) -> Result<LinearImage> {
    render_with_profile_luts_rasters(
        frame,
        adj,
        ctx,
        output_profile,
        post_luts,
        &crate::operators::masks_semantic::NoRasterSource,
    )
}

/// [`render_with_profile_luts`] with a semantic-mask raster source, so the
/// export resolves the same rasters the preview did. `NoRasterSource` =
/// bit-identical to the raster-less path.
pub fn render_with_profile_luts_rasters(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    output_profile: crate::color::OutputProfile,
    post_luts: &[crate::PostLut],
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<LinearImage> {
    render_core(
        frame,
        adj,
        ctx,
        RenderTail::Display(output_profile),
        post_luts,
        rasters,
    )
}

pub fn render_with_profile_luts_rasters_denoise(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    output_profile: crate::color::OutputProfile,
    post_luts: &[crate::PostLut],
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    denoise_strength: f32,
) -> Result<LinearImage> {
    render_core_with_denoise_strength(
        frame,
        adj,
        ctx,
        RenderTail::Display(output_profile),
        post_luts,
        rasters,
        Some(denoise_strength),
        0.0,
    )
}

/// Render a scene-referred linear buffer: the full develop chain, stopping
/// before the display output transform (no tone map, no output transform, no
/// OETF). The buffer stays linear Rec.2020 (D65): mid-grey 0.18 stays 0.18 and
/// highlights above 1.0 survive. For TIFF-32f / EXR; the encoder tags it via
/// `icc::linear_rec2020_icc`.
pub fn render_scene_linear(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
) -> Result<LinearImage> {
    render_scene_linear_rasters(
        frame,
        adj,
        ctx,
        &crate::operators::masks_semantic::NoRasterSource,
    )
}

pub fn render_scene_linear_rasters(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<LinearImage> {
    render_core(frame, adj, ctx, RenderTail::SceneLinear, &[], rasters)
}

pub fn render_scene_linear_rasters_with_denoise(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    denoise_strength: f32,
) -> Result<LinearImage> {
    render_core_with_denoise_strength(
        frame,
        adj,
        ctx,
        RenderTail::SceneLinear,
        &[],
        rasters,
        Some(denoise_strength),
        0.0,
    )
}

/// Output stage of [`render_core`]: display-referred (tone map + output
/// transform) or scene-referred (skip the tail, keep linear Rec.2020).
#[derive(Clone, Copy)]
enum RenderTail {
    Display(crate::color::OutputProfile),
    SceneLinear,
}

// Per-operator wall-time accounting for the `render ops` line in client.log.
// `timed!` wraps a call expression, records (name, micros) into the given Vec
// and yields the call's value unchanged, so `?` and control flow are untouched.
macro_rules! timed {
    // `$name:expr` (not `:literal`) so the table-driven loop can pass a
    // runtime `op.name`.
    ($v:expr, $name:expr, $call:expr) => {{
        let __t0 = std::time::Instant::now();
        let __r = $call;
        $v.push(($name, __t0.elapsed().as_micros()));
        crate::phase_marks::mark($name);
        __r
    }};
}
// The interactive chain in `preview` fills the same sink for its per-edit cost
// line, so the two breakdowns are comparable row by row.
pub(crate) use timed;

/// Apply each post-develop LUT in order via `apply_3d_lut_weighted` (weight
/// >= 1.0 takes the unweighted fast path). Empty slice = no-op.
fn apply_post_luts(image: &mut LinearImage, post_luts: &[crate::PostLut]) {
    for pl in post_luts {
        crate::operators::lut3d::apply_3d_lut_weighted(image, &pl.lut, pl.weight);
    }
}

/// Which rows of the display seam a resident run already applied. The seam owns
/// the CPU arms of the same rows, and running one over pixels the device has
/// already curved would apply the curve twice.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DisplaySeamCovered {
    pub curves: bool,
    pub local_curves: bool,
    pub post_luts: bool,
}

/// Display-referred seam: profile baseline curve, user tone curve (parametric
/// then point), post-develop LUTs and output-profile remap, on a display-linear
/// [0,1] buffer. Shared by the RAW tail (`render_core`, after the CAM ODT) and
/// the non-raw path (`nonraw`, after the inverse-sRGB decode), so a curve or LUT
/// edit gives the same pixels on both.
///
/// `domain` is the buffer's space and `output_profile` the file's; the remap
/// runs only for the pair that needs it (`display_domain`). A disagreeing pair
/// is a wiring bug and the seam refuses it rather than inventing a conversion.
///
/// The curve stack (profile first, user on top) sits here, not in the
/// scene-linear chain: before the ODT the curve could not reach display
/// DN >= ~201 (scene > 1.0) and its moves landed 2-3 EV below their UI
/// position.
/// `preserve_headroom` is false: no value exceeds 1 at this seam.
///
/// `profile` is a parameter because the callers differ: the RAW tail renders
/// the selected profile, the non-raw path passes Neutral to avoid a second
/// camera baseline.
///
/// Post-develop LUTs declare `colorspace: srgb` and consume display-linear sRGB,
/// which is why an engaged look pins the tail to `SrgbCompatibility` upstream
/// and the remap is the last step.
#[allow(clippy::too_many_arguments)] // the whole seam, and the domain it runs in
pub(crate) fn apply_display_referred_seam(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    profile: CameraProfileBaseline,
    post_luts: &[crate::PostLut],
    output_profile: crate::color::OutputProfile,
    domain: DisplayLinearDomain,
    covered: DisplaySeamCovered,
    local_curves: Option<&crate::operators::curve::local::Stack>,
    timings: &mut Vec<(&'static str, u128)>,
) {
    // A row a resident run already applied reports at zero (`<op>_gpu` = 0.0
    // means covered; the run holds the cost). Pushing nothing would make a
    // covered row indistinguishable from one that never ran.
    let space = match domain {
        DisplayLinearDomain::Output(space) => space,
        DisplayLinearDomain::SrgbCompatibility => crate::color::OutputProfile::Srgb,
    };
    if covered.curves {
        timings.push(("curve_rows_gpu", 0));
        if !covered.local_curves && local_curves.is_some() {
            curve::apply_display_curves(
                image,
                CameraProfileBaseline::Neutral,
                &Default::default(),
                space,
                local_curves,
                timings,
            );
        }
    } else {
        if let Some(look) = &adj.dcp_look {
            crate::operators::dcp::apply_render_look(image, look, space);
        }
        curve::apply_display_curves(
            image,
            profile,
            &crate::operators::curve::settings_for_treatment(adj),
            space,
            local_curves.filter(|_| !covered.local_curves),
            timings,
        );
    }
    #[cfg(feature = "gpu")]
    let post_luts_done = if covered.post_luts {
        timings.push(("post_lut_gpu", 0));
        true
    } else {
        timed!(
            timings,
            "post_lut_gpu",
            crate::gpu::spatial::post_lut_gpu::try_apply(image, post_luts)
        )
    };
    #[cfg(not(feature = "gpu"))]
    let post_luts_done = covered.post_luts;
    if !post_luts_done {
        timed!(timings, "post_luts", apply_post_luts(image, post_luts));
    }
    match domain.remap_for(output_profile) {
        // The transform already closed on the requested primaries: the buffer
        // IS the output, and a remap here would convert it a second time.
        SeamRemap::Nothing => {}
        SeamRemap::Mismatch { carried } => {
            debug_assert!(
                false,
                "display seam: buffer is in {} but the export wants {}",
                carried.token(),
                output_profile.token()
            );
            tracing::error!(
                target: "redlnx_render::color",
                carried = carried.token(),
                requested = output_profile.token(),
                "display seam reached with a mismatched domain — the encoded file would carry \
                 the wrong primaries; not converting on a guess"
            );
        }
        // sRGB ⊆ every target → a plain primary remap, no gamut clip; sRGB needs none.
        SeamRemap::SrgbToOutput => {
            timed!(
                timings,
                "output_profile_remap",
                remap_srgb_to_output(image, output_profile)
            );
        }
    }
}

fn render_core(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    tail: RenderTail,
    post_luts: &[crate::PostLut],
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<LinearImage> {
    render_core_with_denoise_strength(frame, adj, ctx, tail, post_luts, rasters, None, 0.0)
}

/// `sensor_denoised`: the strength TreeNet's camera RGB already went into
/// `frame` at, which the classic noise reduction reads its noise after.
#[allow(clippy::too_many_arguments)] // the render's inputs and the two denoise strengths
fn render_core_with_denoise_strength(
    frame: &RawLinearFrame,
    adj: &DevelopSettings,
    ctx: &RenderContext,
    tail: RenderTail,
    post_luts: &[crate::PostLut],
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    denoise_strength: Option<f32>,
    sensor_denoised: f32,
) -> Result<LinearImage> {
    let effect_luts = crate::operators::effect::display_looks::prepend(adj, post_luts);
    let post_luts = effect_luts.as_ref();
    // Subnormal flush before any FP work: this thread now, the global pool once
    // per process. Covers tests, bins and library consumers that skip `main`.
    crate::fp_mode::install();
    if frame.is_rendered_source() && matches!(tail, RenderTail::SceneLinear) {
        return Err(crate::RenderError::Pipeline(
            "scene-linear float export is RAW-only".into(),
        ));
    }

    let source_bound = crate::nonraw::bind_source_adjustments(adj, frame.is_rendered_source());
    let adj = source_bound.as_ref();
    let resolved_frame = frame.for_dcp_temperature(film_negative::camera_temperature(adj));
    let frame = resolved_frame.as_ref();
    let bound = crate::operators::dcp::bind_look(adj, frame.dcp_profile().map(|p| &p.look));
    let adj = bound.as_ref();

    let export_cancel = crate::export_cancel::current();
    let cancelled = || crate::export_cancel::raised(&export_cancel);
    let effective_denoise_strength = match denoise_strength {
        _ if frame.skips_sensor_denoise() => 0.0,
        Some(strength) => strength.clamp(0.0, 1.0),
        None if ai_denoise::would_apply(ctx.denoise, None) => 1.0,
        None => 0.0,
    };
    #[cfg(feature = "ai-denoise")]
    if crate::cfa_denoise::active(ctx, effective_denoise_strength) {
        return redlnx_common::resource_budget::job(|| -> Result<LinearImage> {
            // One device admission for the photo's whole develop, the denoiser's
            // stages included (`export_chain::admit_photo`), taken after the
            // denoiser's host-only lookup and dropped before its plane is
            // persisted: the device is held while it works for this photo, and
            // the other photos' device work goes on beside those host phases.
            #[cfg(feature = "gpu")]
            let mut device = None;
            let mut admit = || {
                #[cfg(feature = "gpu")]
                if device.is_none() {
                    device = crate::export_chain::admit_photo(
                        frame.width as u32,
                        frame.height as u32,
                        ctx.max_dimension,
                        false,
                    );
                }
            };
            // The model's own RGB stands in for a second demosaic of its re-mosaicked
            // plane, unless a raw-domain row would rewrite the CFA first (raw CA,
            // DNG list 2): the model never saw that correction.
            let rgb = !crate::op_table::raw_pre_demosaic_would_mutate(frame, adj)
                && !crate::operators::pipeline_core::dng_opcode::has_stage2_work(frame, false);
            let prepared = crate::cfa_denoise::prepare(
                ctx,
                frame,
                effective_denoise_strength,
                true,
                rgb,
                &cancelled,
                &mut admit,
            )
            .map_err(crate::RenderError::AiDenoise)?
            .ok_or_else(|| crate::RenderError::Pipeline("export cancelled".into()))?;
            admit();
            let source = prepared.frame.as_ref().unwrap_or(frame);
            // TreeNet's camera RGB goes into the frame whichever way it is carried,
            // over the demosaic or re-mosaicked; Ansel's sensor plane is not read.
            let tree = if ctx.nr_model == Some(redlnx_common::AiDenoiseModel::TreeNet) {
                effective_denoise_strength
            } else {
                0.0
            };
            let result = crate::cfa_denoise::with_model_rgb(prepared.rgb.clone(), || {
                render_core_with_denoise_strength(
                    source,
                    adj,
                    ctx,
                    tail,
                    post_luts,
                    rasters,
                    Some(0.0),
                    tree,
                )
            })?;
            #[cfg(feature = "gpu")]
            drop(device);
            if let Some(pending) = prepared.pending
                && let Err(error) = pending.persist()
            {
                tracing::warn!(%error, "sensor denoise collateral persistence failed");
            }
            Ok(result)
        });
    }
    let mut timings: Vec<(&'static str, u128)> = Vec::with_capacity(32);

    // Pre-demosaic CFA seam: highlight reconstruction (OPPOSED, before
    // interpolation smears clipped channels into magenta) and Bayer raw CA can
    // rewrite the CFA. The plane (~153 MB at 40 MP) is cloned only when one is
    // active; `Cow::to_mut()` clones lazily, at most once.
    let mut raw_frame: Cow<RawLinearFrame> = Cow::Borrowed(frame);
    let dng_list2_work =
        crate::operators::pipeline_core::dng_opcode::has_stage2_work(&raw_frame, false);
    if dng_list2_work {
        timed!(
            timings,
            "dng_opcode_list2",
            crate::operators::pipeline_core::dng_opcode::apply_stage2(raw_frame.to_mut(), false,)
        );
    }
    let raw_ca_enabled = crate::op_table::raw_pre_demosaic_would_mutate(&raw_frame, adj);
    let hl_recon_wanted = !frame.is_rendered_source()
        && crate::operators::pre_demosaic_needs_owned(adj.hl_recon_mode);
    // The resident stage owns highlights -> raw CA -> hotpixels as one atomic
    // span, and reports what the NR Bayer admission reads (clipped highlights);
    // its CPU recovery below reports the same.
    let hotpixels_wanted = !frame.is_rendered_source() && !raw_ca_enabled;
    let mut highlight_outcome = highlights::HighlightOutcome::UNCHANGED;
    let mut highlight_headroom = 1.0;
    let native_long = (raw_frame.width.max(raw_frame.height)) as u32;
    // Everything between demosaic and colour matrix, asked before the demosaic
    // from the rows' own predicates: the export's CFA stage may carry the frame
    // only across rows that are no-ops for this photo. Each term is the row that
    // follows it, in order. The highlight headroom is not among them: the stage
    // owns that row when it owns the rebuild.
    let tail_inert = !ai_denoise::would_apply(ctx.denoise, denoise_strength);
    // Not the plan's adapter identity: the app snapshots it before WGPU is up
    // and never again, so it reads unavailable on a working device. The
    // stage's admission is what asks the live device.
    let mut gpu_stage = crate::export_chain::ExportDemosaic::enter(
        raw_frame.width as u32,
        raw_frame.height as u32,
        tail_inert,
        ctx.max_dimension,
        effective_denoise_strength > 0.0 && ctx.nr_plan.is_some(),
        false,
    );
    // The requested long side selects the same scale-resolved kernel as preview;
    // `Reference` keeps export on the WYSIWYG quality intent.
    let started = std::time::Instant::now();
    let cfa_kind = crate::nr_execution::NrCfa::from_frame(&raw_frame);
    let cache_tier = ctx.max_dimension.unwrap_or(native_long).min(native_long);
    let cached_classic = (effective_denoise_strength > 0.0
        && cfa_kind == crate::nr_execution::NrCfa::Bayer
        && raw_frame.bayer_model_source().is_some())
    .then(|| {
        ctx.denoise_plane.as_ref().and_then(|store| {
            store
                .memory_get_classic(
                    crate::denoise_plane::CLASSIC_CAMERA_RGB_GPU_CACHE_KEY,
                    cache_tier,
                )
                .map(|(image, facts)| (image, facts, crate::nr_execution::NrDemosaic::WgpuRcd))
                .or_else(|| {
                    store
                        .memory_get_classic(
                            crate::denoise_plane::CLASSIC_CAMERA_RGB_CPU_CACHE_KEY,
                            cache_tier,
                        )
                        .map(|(image, facts)| {
                            (
                                image,
                                facts,
                                crate::nr_execution::NrDemosaic::CpuFallback(
                                    "cached-classic-cpu-fallback".to_string(),
                                ),
                            )
                        })
                })
        })
    })
    .flatten();
    if cached_classic.is_some() {
        gpu_stage.release_before_nr();
    }
    // The cached camera RGB was stored after the headroom below: carrying it
    // again, or storing it back, would compound the scale on every render.
    let from_classic_cache = cached_classic.is_some();
    let staged = cached_classic
        .map(|(image, facts, route)| {
            highlight_outcome = facts.highlights;
            ((*image).clone(), route)
        })
        .or_else(|| {
            gpu_stage
                .try_stage_with_raw_ca(
                    &raw_frame,
                    ctx.max_dimension,
                    hl_recon_wanted,
                    raw_ca_enabled,
                    hotpixels_wanted,
                )
                .map(|image| {
                    let route = match cfa_kind {
                        crate::nr_execution::NrCfa::Bayer => {
                            crate::nr_execution::NrDemosaic::WgpuRcd
                        }
                        crate::nr_execution::NrCfa::XTrans => {
                            crate::nr_execution::NrDemosaic::WgpuMarkesteijn
                        }
                        _ => crate::nr_execution::NrDemosaic::CpuFallback(
                            "unsupported-cfa-shader-route".to_string(),
                        ),
                    };
                    (image, route)
                })
        });
    let (mut image, nr_demosaic) = match staged {
        Some((image, route)) => {
            let stage_us = started.elapsed().as_micros();
            let mut raw_us = 0;
            if let Some((_, elapsed)) = gpu_stage.raw_correction_timings(&mut timings) {
                raw_us = elapsed;
            }
            if let Some(outcome) = gpu_stage.highlight_outcome() {
                highlight_outcome = outcome;
            }
            timings.push(("demosaic", stage_us.saturating_sub(raw_us)));
            (image, route)
        }
        None => {
            if hotpixels_wanted {
                timed!(
                    timings,
                    "hotpixels",
                    crate::operators::apply_hotpixels_copy_on_write(&mut raw_frame)
                );
            }
            if hl_recon_wanted {
                highlight_outcome = timed!(
                    timings,
                    "highlights_p0",
                    highlights::apply_with_outcome(raw_frame.to_mut(), adj.hl_recon_mode)
                );
                highlight_headroom = highlight_outcome.headroom;
            }
            if raw_ca_enabled {
                timed!(
                    timings,
                    "bayer_ca_raw",
                    crate::op_table::run_raw_pre_demosaic(raw_frame.to_mut(), adj)
                );
                timed!(
                    timings,
                    "hotpixels",
                    crate::operators::apply_hotpixels_copy_on_write(&mut raw_frame)
                );
            }
            let image = timed!(
                timings,
                "demosaic",
                crate::export_chain::ExportDemosaic::cpu_demosaic(&raw_frame, ctx.max_dimension)
            )?;
            (
                image,
                crate::nr_execution::NrDemosaic::CpuFallback(
                    "shader-unavailable-or-dispatch-failed".to_string(),
                ),
            )
        }
    };
    // Undo the OPPOSED headroom scale: `apply_if_enabled` scaled the recovered
    // CFA into [0,1] to survive the clamping demosaic, so reconstructed
    // neutrals brighter than clip reach the colour matrix at full value.
    // `headroom == 1.0` ⇒ no-op, as after a stage that carried the row on the
    // device.
    if highlight_headroom > 1.0 && !from_classic_cache {
        image.pixels.iter_mut().for_each(|px| {
            px[0] *= highlight_headroom;
            px[1] *= highlight_headroom;
            px[2] *= highlight_headroom;
        });
    }
    // A model RGB the device stage did not take goes over this demosaic.
    #[cfg(feature = "ai-denoise")]
    if let Some(rgb) = crate::cfa_denoise::take_model_rgb() {
        timed!(
            timings,
            "sensor_denoise_rgb",
            crate::cfa_denoise::blend_model_rgb(&mut image, &rgb)
        )
        .map_err(crate::RenderError::AiDenoise)?;
    }
    if effective_denoise_strength > 0.0
        && cfa_kind == crate::nr_execution::NrCfa::Bayer
        && !from_classic_cache
        && let Some(store) = ctx.denoise_plane.as_ref()
    {
        let key = match nr_demosaic {
            crate::nr_execution::NrDemosaic::WgpuRcd => {
                crate::denoise_plane::CLASSIC_CAMERA_RGB_GPU_CACHE_KEY
            }
            _ => crate::denoise_plane::CLASSIC_CAMERA_RGB_CPU_CACHE_KEY,
        };
        store.memory_put_classic(
            key.to_string(),
            cache_tier,
            image.clone(),
            crate::denoise_plane::ClassicFacts {
                highlights: highlight_outcome,
            },
        );
    }
    // The Bayer arm surfaces its own fresh-collateral through ApplyResult.
    let bayer_result = timed!(
        timings,
        "ai_denoise_bayer",
        ai_denoise_bayer::apply_with_strength(
            &mut image,
            &raw_frame,
            effective_denoise_strength,
            ai_denoise_bayer::AdmissionFacts {
                dng_list2_work,
                raw_auto_ca: raw_ca_enabled,
                highlights: highlight_outcome,
            },
            ctx.denoise_plane.as_ref(),
            ctx.nr_plan.as_deref(),
            ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse,
            &cancelled,
        )
    )?;
    // Batch/export has no session seam above it: persist the fresh Bayer
    // plane inline (encode+atomic write, no decode round-trip) so a later
    // cold reopen reuses it. Loud failure, never fatal.
    if let Some(pending) = bayer_result.pending_collateral()
        && let Err(error) = pending.persist()
    {
        tracing::error!(
            target: "redlnx_render::ai_denoise_bayer",
            path = %pending.store_path().display(),
            %error,
            "could not store the Bayer denoise plane; the next render will redo the inference"
        );
    }
    timed!(
        timings,
        "dng_opcode_list3",
        gpu_stage.apply_stage3(&raw_frame, &mut image, false)
    );
    // In-pipeline AI raw denoise (feature `ai-denoise`; no-op at strength
    // zero). The NR plan supplies model/runtime policy. Runs on camera RGB
    // before the colour matrix, round-tripping through linRec2020 (D65).
    let mut linear_telemetry = None;
    if !bayer_result.applied() {
        let telemetry = timed!(
            timings,
            "ai_denoise",
            ai_denoise::apply_with_strength(
                &mut image,
                &raw_frame,
                effective_denoise_strength,
                ctx.denoise_plane.as_ref(),
                ctx.nr_plan.as_deref(),
                &cancelled,
            )
        )?;
        if effective_denoise_strength > 0.0 {
            bayer_result.trace_linear(&telemetry.provider);
            // Batch/export has no session seam above it: persist the fresh
            // plane inline (encode+atomic write, no decode round-trip) so a
            // later cold reopen reuses it. Loud failure, never fatal.
            if let Some(pending) = &telemetry.pending_collateral
                && let Err(error) = pending.persist()
            {
                tracing::error!(
                    target: "redlnx_render::ai_denoise",
                    path = %pending.store_path().display(),
                    %error,
                    "could not store the denoise plane collateral; the next render will redo the inference"
                );
            }
            linear_telemetry = Some(telemetry);
        }
    }
    if effective_denoise_strength > 0.0
        && let Some(plan) = ctx.nr_plan.as_deref()
    {
        let (consumer, provider, nr, session_reused, demosaic) =
            if let Some(provider) = bayer_result.final_provider() {
                (
                    "ai_denoise_bayer",
                    provider,
                    "onnx-bayer",
                    bayer_result.session_reused(),
                    crate::nr_execution::NrDemosaic::OnnxBayer,
                )
            } else {
                (
                    "ai_denoise",
                    linear_telemetry
                        .as_ref()
                        .map_or("unresolved", |telemetry| telemetry.provider.as_str()),
                    "onnx-linear",
                    linear_telemetry
                        .as_ref()
                        .is_some_and(|telemetry| telemetry.session_reused),
                    nr_demosaic,
                )
            };
        crate::nr_execution::NrLedger {
            cfa: cfa_kind,
            demosaic,
            nr,
            consumer,
            provider,
            plan,
            provisional: bayer_result.needs_bayer_refine(),
            session_reused,
            plane_reused: if bayer_result.applied() {
                bayer_result.plane_reused()
            } else {
                linear_telemetry
                    .as_ref()
                    .is_some_and(|telemetry| telemetry.plane_reused)
            },
            tier_reused: if bayer_result.applied() {
                bayer_result.tier_reused()
            } else {
                linear_telemetry
                    .as_ref()
                    .is_some_and(|telemetry| telemetry.tier_reused)
            },
            shader_us: timings
                .iter()
                .find(|(row, _)| *row == "demosaic")
                .map_or(0, |(_, micros)| *micros),
            onnx_us: timings
                .iter()
                .filter(|(row, _)| matches!(*row, "ai_denoise" | "ai_denoise_bayer"))
                .map(|(_, micros)| *micros)
                .sum(),
        }
        .trace();
    }
    let started = std::time::Instant::now();
    let colour_matrix_on_gpu =
        gpu_stage.colour_matrix_after_nr(&raw_frame, &mut image, ctx.max_dimension)?;
    let colour_matrix_row = if colour_matrix_on_gpu {
        "colour_matrix_gpu"
    } else {
        "colour_matrix"
    };
    timings.push((colour_matrix_row, started.elapsed().as_micros()));
    crate::phase_marks::mark(colour_matrix_row);
    // Optional downscale right after demosaic, so every later pass runs on
    // the small buffer. The detail operators' pipe scale is taken here:
    // `render_long / native_long` (1.0 at native), the value
    // `prepare_preview_base` caches on `PreviewBase`. See
    // operators::detail::DetailScale.
    if let Some(max_dim) = ctx.max_dimension
        && !colour_matrix_on_gpu
    {
        timed!(timings, "resize", resize_max_dim(&mut image, max_dim));
    }
    let detail_scale = detail::DetailScale::from_dims(native_long, image.width.max(image.height));
    // Starved-chroma admission, resolved once on the buffer leaving the colour
    // matrix (on the device when the stage left it there). Outside the operator
    // because the GPU planner, which holds no pixels, groups its runs around a
    // CPU row that writes; the preview resolves it at the same seam.
    let starved_chroma = if !crate::op_table::row_enabled("starved_chroma", adj) {
        None
    } else {
        timed!(
            timings,
            "starved_chroma_plan",
            gpu_stage.starved_chroma_plan(&image)
        )
    };
    // Develop chain from `OPERATOR_CHAIN`. `op_ctx` is built once for every
    // row; the white_balance row reads `as_shot_neutral`.
    let (as_shot_cct, as_shot_tint, _) = frame.as_shot_neutral();
    let profile = if raw_frame.dng_opcodes().has_lens_correction()
        && adj.lens_corrections.profile_override.is_none()
    {
        None
    } else {
        ctx.lens_profile
    };
    let measured_ca = if !adj
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration
    {
        MeasuredCa::None
    } else if raw_ca_enabled || crate::operators::geometry::lens::demosaic_registers_ca(frame) {
        MeasuredCa::Raw
    } else {
        MeasuredCa::None
    };
    let lens_profile = crate::operators::geometry::lens::with_measured_ca(profile, measured_ca);
    let lens_profile = lens_profile.as_ref();
    // A presented frame's turn needs its file tag: the entry that reads the
    // EXIF resolves it into the context.
    let exif_orientation = match (frame.orientation_baked(), adj.transform.orientation) {
        (true, None) => None,
        (true, Some(_)) => ctx.exif_orientation,
        (false, edit) => crate::operators::orientation::for_edit(ctx.exif_orientation, None, edit),
    };
    // An automatic Upright is analysed once, on a fitted copy of this frame
    // lens-corrected as the lens rows will correct it, and enters the rows
    // settled: the transform then runs on the device like a manual one.
    let settled;
    let adj = if crate::operators::geometry::transform::upright_needs_pixels(&adj.transform) {
        use crate::operators::geometry::upright;
        let analysed = gpu_stage.fitted_lens_corrected(
            &image,
            upright::ANALYSIS_LONG_SIDE,
            lens_profile,
            &adj.lens_corrections,
        );
        let solution = timed!(
            timings,
            "upright_analysis",
            upright::analyse(analysed, exif_orientation, &adj.transform)
        );
        settled = DevelopSettings {
            transform: upright::settle(&adj.transform, solution.as_ref()),
            ..adj.clone()
        };
        &settled
    } else {
        adj
    };
    let native = Some((raw_frame.width as u32, raw_frame.height as u32));
    let local_curve_capture = std::sync::Arc::new(crate::operators::curve::local::Capture::new(
        &adj.masks,
        image.width,
        image.height,
        native,
    ));
    let camera_hue_sat = crate::operators::dcp::CameraHueSat::for_frame(frame);
    let selection_colours = crate::operators::masks::SelectionColours::default();
    let op_ctx = crate::op_table::OpCtx {
        demosaic_sharpen: detail::demosaic_sharpen::enabled_for(
            frame,
            adj.ai_denoise.render_strength() > 0.0,
        ),
        adj,
        detail_scale,
        output_scale: detail::DetailScale::NATIVE,
        frame: crate::frame_context::FrameContext::full_frame(native, (image.width, image.height)),
        iso: if frame.is_rendered_source() {
            None
        } else {
            ctx.iso
        },
        sensor_to_buffer: (!frame.is_rendered_source()).then(|| {
            detail::noise_reduction::SensorToBuffer::of_frame(frame)
                .after_sensor_denoise(sensor_denoised)
        }),
        camera_make: ctx.camera_make.as_deref(),
        camera_model: ctx.camera_model.as_deref(),
        as_shot_cct: as_shot_cct as f32,
        as_shot_tint,
        capture_white: frame.capture_white(),
        camera_hue_sat: camera_hue_sat.as_ref(),
        exif_orientation,
        lens_profile,
        starved_chroma: starved_chroma.as_ref(),
        rasters,
        cancel_probe: None,
        local_curves: local_curve_capture
            .is_active()
            .then_some(local_curve_capture.clone()),
        selection_colours: crate::op_table::keeps_selection_colours(adj)
            .then_some(&selection_colours),
    };
    // GPU chain residency, planned once for the whole chain (`export_chain`):
    // rows a resident run covers skip their CPU pass. A refusal makes every
    // `covers` false and the range runs as without the feature.
    let mut gpu_chains =
        crate::export_chain::ExportChains::plan(adj, &op_ctx, image.width, image.height, gpu_stage);
    // Economic → ClarityDehaze → MiddleTail, one contiguous range in table
    // order, up to `vignette`, the last develop row; the planner names every
    // row it crosses, so a writing row releases the resident frame at its own
    // position.
    //
    // Tone levers are not rows: exposure is the curve's pre-curve gain and
    // contrast its latitude slope, H/S/W/B belong to the LOG band model. The
    // user tone curve runs in the display seam after the ODT: on this
    // scene-linear buffer its [0,1] domain would end at display DN ~201,
    // leaving the top ~21% of the range one constant gain.
    for idx in crate::op_table::op_range("noise_reduction", "vignette") {
        if cancelled() {
            return Err(crate::export_cancel::error());
        }
        let op = &crate::op_table::OPERATOR_CHAIN[idx];
        if gpu_chains.covers(op.name, &mut image, &mut timings) {
            continue;
        }
        if (op.enabled)(adj) {
            gpu_chains.settle(&mut image);
        }
        timed!(
            timings,
            op.name,
            crate::op_table::apply_op(idx, &mut image, &op_ctx)
        );
    }
    // The develop chain ends here. A display tail starts its run on the frame
    // the last develop run parked; any other tail lets it go now.
    if !matches!(tail, RenderTail::Display(_)) {
        gpu_chains.release_resident(&mut image);
    }
    if !gpu_chains.host_intact() {
        return Err(crate::RenderError::Pipeline(
            "export lost the host checkpoint of a device run".to_owned(),
        ));
    }
    // The mask selections were measured on the frozen pre-mask source, before
    // orientation and transform. They cross the same geometry the frame just
    // crossed — same kernels, same output dimensions — so the display seam sees
    // a selection aligned to the pixels it is about to curve.
    local_curve_capture.apply_geometry(op_ctx.exif_orientation, &adj.transform, detail_scale)?;
    let local_curve_stack = local_curve_capture.snapshot();
    // Display output transform: leaves the buffer display-linear in [0,1], in
    // the space `display_target.domain` names; the encoders apply its OETF.
    // Last step before encoding, so every operator above works in unclamped
    // HDR. Skipped for `RenderTail::SceneLinear` (see `render_scene_linear`).
    //
    // The limit gamut is resolved here, once, before the GPU planner: the
    // resident run, the device CAM ODT and the CPU fallback must close on the
    // same gamut or the colour depends on which arm ran.
    let display_target = match tail {
        RenderTail::Display(profile) => Some(crate::display_domain::DisplayTailTarget::resolve(
            profile, post_luts,
        )),
        RenderTail::SceneLinear => None,
    };
    let chroma_params = matches!(tail, RenderTail::Display(_)).then(|| chroma_scale_params(adj));
    let mut chroma_scales = None;
    let tone_curve = matches!(tail, RenderTail::Display(_)).then(|| {
        colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
            .with_rendered_source(adj.rendered_source)
    });
    if matches!(tail, RenderTail::Display(_)) {
        // The four tonal levers run as the LOG band model (`tone_log::apply`)
        // on the scene-linear buffer before the CAM tonescale; exposure and
        // contrast then drive the CAM ODT's J axis via the monotone-projected
        // curve, built once here (a pure function of the levers, so the preview
        // tail builds the same curve). All four neutral ⇒ `tone_log::apply`
        // skips. The
        // display run reaches past the ODT to the curve stack and look LUTs,
        // so its whole span is resolved here, where the run is planned.
        #[cfg(feature = "gpu")]
        let mut curve_tables = crate::operators::curve::display_curve_tables(
            colour::camera_profile::baseline_from_profile(&adj.camera_profile),
            &crate::operators::curve::settings_for_treatment(adj),
        );
        #[cfg(feature = "gpu")]
        {
            curve_tables.dcp = adj.dcp_look.clone();
        }
        #[cfg(feature = "gpu")]
        let display_run_covered =
            tone_curve
                .as_ref()
                .zip(display_target)
                .is_some_and(|(curve, target)| {
                    timed!(
                        timings,
                        "tonelog_gpu",
                        gpu_chains.display_run(
                            &mut image,
                            crate::gpu::spatial::tone_log_gpu::ToneLogParams::from_adjustments(adj),
                            curve,
                            chroma_params.expect("display tail builds chroma parameters"),
                            &curve_tables,
                            post_luts,
                            target.odt,
                            local_curve_stack.as_ref(),
                        )
                    )
                });
        #[cfg(not(feature = "gpu"))]
        let display_run_covered = false;
        chroma_scales = if display_run_covered {
            None
        } else {
            chroma_params.and_then(|params| colour::chroma_lever::scale_map(&image, &params))
        };
        if !display_run_covered {
            timed!(
                timings,
                "tonelog",
                colour::tone_log::apply(
                    &mut image,
                    adj.highlights as f32 / 100.0,
                    adj.shadows as f32 / 100.0,
                    scene_whites(adj),
                    adj.blacks as f32 / 100.0,
                    adj.exposure,
                )
            );
        }
    }
    if let (RenderTail::Display(output_profile), Some(target)) = (tail, display_target) {
        let curve = tone_curve.expect("display tail builds its tone curve");
        let chroma_slice = chroma_scales.as_deref();
        timed!(timings, "cam_odt_unified", {
            if !gpu_chains.cam_odt(&mut image, &curve, chroma_slice, target.odt) {
                colour::cam_odt::process_cam_odt_unified_linear_for_profile(
                    &mut image.pixels,
                    image.width as usize,
                    &curve,
                    chroma_slice,
                    target.odt,
                );
            }
        });

        apply_display_referred_seam(
            &mut image,
            adj,
            colour::camera_profile::baseline_from_profile(&adj.camera_profile),
            post_luts,
            output_profile,
            target.domain,
            gpu_chains.display_seam_covered(),
            local_curve_stack.as_ref(),
            &mut timings,
        );
    } // end display output transform (RenderTail::Display)

    // One line per photo, operators by cost descending. The GUI subsystem
    // swallows stderr on Windows, so this is the observable develop breakdown.
    // Pairs with `render-to-file done`.
    gpu_chains.fold_timings(&mut timings);
    if effective_denoise_strength > 0.0 && ctx.nr_plan.is_some() {
        redlnx_common::trace_event!(
            "ai_nr_post_model",
            "cfa={} colour_matrix_gpu={} develop_chain_gpu_executed={}",
            cfa_kind.wire_name(),
            colour_matrix_on_gpu,
            gpu_chains.develop_chain_gpu_executed()
        );
    }
    timings.sort_by_key(|t| std::cmp::Reverse(t.1));
    // Not a plain sum of the rows: the transport split decomposes the run its
    // first member already carries, and `edit_cost` owns that invariant.
    // Summing both counts the transport twice.
    let develop_us: u128 = crate::edit_cost::operator_total_us(&timings);
    let breakdown = timings
        .iter()
        .map(|(n, us)| format!("{n}={:.1}", *us as f64 / 1000.0))
        .collect::<Vec<_>>()
        .join(" ");
    tracing::info!(
        target: "redlnx_render::ops",
        develop_ms = (develop_us / 1000) as u64,
        "render ops (ms, desc): {breakdown}"
    );
    redlnx_common::trace_event!("render_ops", "develop_ms={}", (develop_us / 1000) as u64);

    Ok(image)
}

/// Bisection tolerance and step count for the hue-preserving gamut compression.
/// 18 halvings resolve the chroma scale to ~4e-6 — far finer than 8/16-bit
/// output. `GAMUT_EPS` is the in-gamut slack that lets the boundary colour count
/// as inside (the final per-channel clamp mops up the sub-eps overflow).
const GAMUT_EPS: f32 = 1e-4;
const GAMUT_ITERS: usize = 18;

/// Map a display-linear sRGB triplet into the [0,1] sRGB gamut without rotating
/// hue: chroma is reduced at constant Oklab hue and lightness (Ottosson's
/// "preserve chroma" gamut clip), so only the excess saturation is shed. A
/// blend toward the same-luminance grey in linear RGB is a curved path in Oklab
/// and turns a boosted yellow orange at the boundary.
///
/// If the achromatic point at this lightness is itself outside [0,1] (scene
/// super-white/black), the grey is clamped.
#[inline]
pub(crate) fn gamut_map_to_unit(s: [f32; 3]) -> [f32; 3] {
    let s_max = s[0].max(s[1]).max(s[2]);
    let s_min = s[0].min(s[1]).min(s[2]);
    if s_min >= 0.0 && s_max <= 1.0 {
        return s;
    }
    // Oklab from linear sRGB, the space whose cube is being clipped.
    let lab = crate::oklab::linear_srgb_to_oklab(s[0], s[1], s[2]);
    let (big_l, a, b) = (lab[0], lab[1], lab[2]);

    // In-gamut predicate at chroma scale t (a,b scaled by t, L and hue fixed).
    // The set { t : in-gamut } is downward-closed (chroma only grows with t), so
    // bisection finds the largest admissible t.
    let in_gamut = |t: f32| {
        let c = crate::oklab::oklab_to_linear_srgb(big_l, a * t, b * t);
        c[0] >= -GAMUT_EPS
            && c[1] >= -GAMUT_EPS
            && c[2] >= -GAMUT_EPS
            && c[0] <= 1.0 + GAMUT_EPS
            && c[1] <= 1.0 + GAMUT_EPS
            && c[2] <= 1.0 + GAMUT_EPS
    };

    if !in_gamut(0.0) {
        // Achromatic point itself out of range (super-white/black): clamp grey.
        let g = crate::oklab::oklab_to_linear_srgb(big_l, 0.0, 0.0);
        return [
            g[0].clamp(0.0, 1.0),
            g[1].clamp(0.0, 1.0),
            g[2].clamp(0.0, 1.0),
        ];
    }
    let mut lo = 0.0_f32; // always in gamut
    let mut hi = 1.0_f32; // the original colour, out of gamut
    for _ in 0..GAMUT_ITERS {
        let mid = 0.5 * (lo + hi);
        if in_gamut(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let c = crate::oklab::oklab_to_linear_srgb(big_l, a * lo, b * lo);
    [
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
    ]
}

/// Working(Rec.2020) display-linear -> OUTPUT(sRGB) display-linear, in place.
/// Matrix to sRGB primaries, then a per-channel clip, as the display tail of
/// `curve::apply`. Run before the sRGB OETF.
pub fn to_srgb_output(image: &mut LinearImage) {
    use crate::color::{LIN_REC2020_TO_LIN_SRGB, mat3_mul_vec3};
    image.pixels.par_iter_mut().for_each(|px| {
        *px = mat3_mul_vec3(&LIN_REC2020_TO_LIN_SRGB, *px).map(|v| v.clamp(0.0, 1.0));
    });
}

/// Pixels per parallel work unit in the quantizers. Large enough that the
/// rayon scheduling cost disappears, small enough to load-balance 16-50 MP
/// frames across workers.
const QUANTIZE_CHUNK: usize = 4096;

/// Build a `width * height` buffer row by row, in parallel, writing into the
/// final slot (`flat_map_iter().collect()` would build per-thread vectors and
/// copy them again). `fill_row` receives the row index and its slice, so
/// per-row setup stays out of the pixel loop.
pub(crate) fn fill_rows<T: Send + Copy + Default>(
    width: usize,
    height: usize,
    fill_row: impl Fn(usize, &mut [T]) + Sync,
) -> Vec<T> {
    fill_rows_cancellable(width, height, &|| false, fill_row)
        .expect("never-abort predicate cannot supersede a fill")
}

/// [`fill_rows`] with the interactive path's cooperative-abort probe, polled
/// once per row; the first row that sees it fire stops the fill and returns
/// `None`. A partially written buffer never leaves this function.
///
/// `fill_rows` is this function with a never-abort predicate, so both share
/// one row body and write order and never-abort is bit-identical.
pub(crate) fn fill_rows_cancellable<T: Send + Copy + Default>(
    width: usize,
    height: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
    fill_row: impl Fn(usize, &mut [T]) + Sync,
) -> Option<Vec<T>> {
    let mut out = vec![T::default(); width * height];
    if width > 0 {
        out.par_chunks_mut(width)
            .enumerate()
            .try_for_each(|(y, row)| {
                if should_abort() {
                    return None;
                }
                fill_row(y, row);
                Some(())
            })?;
    }
    Some(out)
}

/// Run `encode_px` over every pixel, writing interleaved channels into one
/// exact-size output buffer (no per-thread vectors, no second full-frame copy).
fn quantize_interleaved<T: Send + Copy + Default>(
    pixels: &[[f32; 3]],
    encode_px: impl Fn([f32; 3], &mut [T]) + Sync,
) -> Vec<T> {
    let mut values = vec![T::default(); pixels.len() * 3];
    values
        .par_chunks_mut(3 * QUANTIZE_CHUNK)
        .zip(pixels.par_chunks(QUANTIZE_CHUNK))
        .for_each(|(out, pixels)| {
            for (dst, px) in out.as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
                encode_px(*px, dst);
            }
        });
    values
}

/// Gamma-encode and quantize to 8-bit sRGB. Caller owns the buffer.
pub fn to_srgb_u8(image: &LinearImage) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
    let bytes = quantize_interleaved(&image.pixels, |px, dst| {
        for (d, c) in dst.iter_mut().zip(px) {
            *d = srgb_quantize_u8(c);
        }
    });
    ImageBuffer::from_raw(image.width, image.height, bytes)
        .expect("buffer length matches dimensions")
}

/// Gamma-encode and quantize to 16-bit sRGB (TIFF / PNG 16). The result is
/// gamma-encoded with sRGB primaries.
pub fn to_srgb_u16(image: &LinearImage) -> ImageBuffer<Rgb<u16>, Vec<u16>> {
    let values = quantize_interleaved(&image.pixels, |px, dst| {
        // No transition table here: at 16 bits it needs 65535 f32 thresholds,
        // and the L2 traffic measured slower than the power it would remove
        // (24 MP export: 80.8 ms table vs 76.7 ms powf). See `SrgbQuantizer`.
        let enc = [srgb_encode(px[0]), srgb_encode(px[1]), srgb_encode(px[2])];
        for (d, c) in dst.iter_mut().zip(enc) {
            *d = (c * 65535.0).round().clamp(0.0, 65535.0) as u16;
        }
    });
    ImageBuffer::from_raw(image.width, image.height, values)
        .expect("buffer length matches dimensions")
}

/// Display-linear sRGB -> the profile's display-linear primaries, in place.
/// sRGB ⊆ every target, so a primary remap plus a safety clamp; no-op for sRGB.
///
/// Reached only from `DisplayLinearDomain::SrgbCompatibility` (the non-raw path
/// and a RAW render a look pinned to sRGB). A RAW render that closed its Output
/// Transform on the requested gamut must not arrive here: its pixels would be
/// converted twice.
pub fn remap_srgb_to_output(image: &mut LinearImage, profile: crate::color::OutputProfile) {
    if profile.is_srgb() {
        return;
    }
    use crate::color::mat3_mul_vec3;
    let m = profile.srgb_to_output();
    image.pixels.par_iter_mut().for_each(|px| {
        let o = mat3_mul_vec3(&m, *px);
        *px = [
            o[0].clamp(0.0, 1.0),
            o[1].clamp(0.0, 1.0),
            o[2].clamp(0.0, 1.0),
        ];
    });
}

/// Gamma-encode and quantize to 8-bit using the profile's OETF. sRGB is
/// byte-identical to [`to_srgb_u8`].
pub fn to_output_u8(
    image: &LinearImage,
    profile: crate::color::OutputProfile,
) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
    if profile.is_srgb() {
        return to_srgb_u8(image);
    }
    let bytes = quantize_interleaved(&image.pixels, |px, dst| {
        let enc = [
            profile.oetf(px[0]),
            profile.oetf(px[1]),
            profile.oetf(px[2]),
        ];
        for (d, c) in dst.iter_mut().zip(enc) {
            *d = (c * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    });
    ImageBuffer::from_raw(image.width, image.height, bytes)
        .expect("buffer length matches dimensions")
}

/// The 8-bit export quantization: the profile's OETF, then the viewer's static
/// zero-mean dither ([`crate::color::ign`], under one code) before rounding.
/// Without it a smooth dark gradient that spans a handful of codes (fog under a
/// look that crushes the shadows) posterizes into bands an 8-bit file keeps
/// while the 16-bit export does not. Static, so a render always writes the same
/// bytes. [`to_output_u8`] stays the exact, undithered quantizer.
pub fn to_output_u8_dithered(
    image: &LinearImage,
    profile: crate::color::OutputProfile,
) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
    use crate::color::{ign, quantize_dithered};
    let width = image.width as usize;
    let mut bytes = vec![0_u8; image.pixels.len() * 3];
    bytes
        .par_chunks_exact_mut(width * 3)
        .zip(image.pixels.par_chunks_exact(width))
        .enumerate()
        .for_each(|(y, (row, pixels))| {
            for (x, (dst, px)) in row
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(pixels)
                .enumerate()
            {
                let noise = ign(x as u32, y as u32);
                for (d, c) in dst.iter_mut().zip(px) {
                    *d = quantize_dithered(profile.oetf(*c), noise);
                }
            }
        });
    ImageBuffer::from_raw(image.width, image.height, bytes)
        .expect("buffer length matches dimensions")
}

/// Gamma-encode and quantize to 16-bit using the profile's OETF. sRGB is
/// byte-identical to [`to_srgb_u16`].
pub fn to_output_u16(
    image: &LinearImage,
    profile: crate::color::OutputProfile,
) -> ImageBuffer<Rgb<u16>, Vec<u16>> {
    if profile.is_srgb() {
        return to_srgb_u16(image);
    }
    let values = quantize_interleaved(&image.pixels, |px, dst| {
        let enc = [
            profile.oetf(px[0]),
            profile.oetf(px[1]),
            profile.oetf(px[2]),
        ];
        for (d, c) in dst.iter_mut().zip(enc) {
            *d = (c * 65535.0).round().clamp(0.0, 65535.0) as u16;
        }
    });
    ImageBuffer::from_raw(image.width, image.height, values)
        .expect("buffer length matches dimensions")
}

#[cfg(test)]
#[path = "pipeline_output_tests.rs"]
mod output_tests;

#[cfg(test)]
#[path = "pipeline/output_profile_tail_tests.rs"]
mod output_profile_tail_tests;

#[cfg(test)]
#[path = "pipeline_post_lut_tests.rs"]
mod post_lut_tests;
