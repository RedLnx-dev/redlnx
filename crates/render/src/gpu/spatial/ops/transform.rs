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
// GPU arm of the ported Transform row: panel flips, inverse-homography warp and
// the axis crop resolved by the CPU reference. Upright detection remains CPU
// work; this module consumes only already-resolved geometry.

use std::time::{Duration, Instant};

use redlnx_common::TransformSettings;

use crate::frame_context::FrameRegion;
use crate::gpu::context::GpuContext;
use crate::operators::crop_rect::CropWindow;
use crate::operators::detail::DetailScale;
use crate::operators::geometry::transform as reference;
use crate::pipeline::LinearImage;

use super::super::plumbing::GpuImage;
use super::resample::{self, TransformDispatch};

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    source_width: u32,
    source_height: u32,
    transform: Option<TransformDispatch>,
    crop: Option<CropWindow>,
    output_width: u32,
    output_height: u32,
    region: Option<Placement>,
}

/// A regional run's buffers, each a rectangle of its canvas: `source` of the
/// source canvas in, `intermediate` of the homography's output canvas between
/// the warp and the crop, `output` of the output canvas out.
#[derive(Clone, Copy, Debug)]
struct Placement {
    source: FrameRegion,
    intermediate: FrameRegion,
    output: FrameRegion,
}

/// Margin, in pixels, around the positions a region's gathers compute: the
/// shader evaluates them in f32 and may contract them, the bounds here in f64.
const GATHER_MARGIN: f64 = 2.0;

/// Taps a gather reads before and after the floor of its position: the crop
/// window's bilinear one, and the homography's Lanczos3 one.
const BILINEAR_TAPS: (f64, f64) = (0.0, 1.0);
const LANCZOS3_TAPS: (f64, f64) = (2.0, 3.0);

/// The pixel span `[lo, hi]` of `0..extent` whose `taps` cover the positions
/// `low..=high` (clamped to the edge the gather clamps to), widened by
/// [`GATHER_MARGIN`].
fn tap_span(low: f64, high: f64, extent: u32, (before, after): (f64, f64)) -> Option<(u32, u32)> {
    if !(low.is_finite() && high.is_finite()) || extent == 0 {
        return None;
    }
    let last = f64::from(extent - 1);
    let lo = (low.floor() - before - GATHER_MARGIN).clamp(0.0, last);
    let hi = (high.floor() + after + GATHER_MARGIN).clamp(lo, last);
    Some((lo as u32, hi as u32))
}

fn span_region((x0, x1): (u32, u32), (y0, y1): (u32, u32)) -> FrameRegion {
    FrameRegion::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1)
}

impl Payload {
    pub(crate) fn output_dimensions(&self) -> (u32, u32) {
        self.region
            .map_or((self.output_width, self.output_height), |placement| {
                placement.output.extent()
            })
    }

    /// The output canvas, whatever the run's placement.
    pub(crate) fn canvas_output_dimensions(&self) -> (u32, u32) {
        (self.output_width, self.output_height)
    }

    /// The source canvas.
    pub(crate) fn source_dimensions(&self) -> (u32, u32) {
        (self.source_width, self.source_height)
    }

    /// The homography's output canvas, which the crop window reads.
    fn intermediate_dimensions(&self) -> (u32, u32) {
        self.transform
            .map_or((self.source_width, self.source_height), |plan| {
                (plan.output_width, plan.output_height)
            })
    }

    /// The rectangle of the intermediate canvas the crop window reads for
    /// `output`, from the shader's positions.
    fn intermediate_region(&self, output: FrameRegion) -> Option<FrameRegion> {
        let Some(window) = self.crop.as_ref() else {
            return Some(output);
        };
        let (width, height) = self.intermediate_dimensions();
        let axis = |start: f32, end: f32, extent: u32, first: u32, count: u32, source: u32| {
            let step = (f64::from(end) - f64::from(start)) / f64::from(extent);
            if step.is_nan() || step <= 0.0 {
                return None;
            }
            let position = |x: u32| f64::from(start) + (f64::from(x) + 0.5) * step - 0.5;
            tap_span(
                position(first),
                position(first + count - 1),
                source,
                BILINEAR_TAPS,
            )
        };
        Some(span_region(
            axis(
                window.x0,
                window.x1,
                self.output_width,
                output.x0,
                output.width,
                width,
            )?,
            axis(
                window.y0,
                window.y1,
                self.output_height,
                output.y0,
                output.height,
                height,
            )?,
        ))
    }

    /// The rectangle of the source canvas the homography reads for
    /// `intermediate`. The inverse map is projective: with its denominator of
    /// one sign over the rectangle it takes the rectangle to a convex
    /// quadrilateral, which its four corners bound. A denominator that
    /// changes sign or nears zero there has no bounded source: `None`.
    fn warp_source_region(&self, intermediate: FrameRegion) -> Option<FrameRegion> {
        let Some(plan) = self.transform else {
            return Some(intermediate);
        };
        let (width, height) = (self.source_width, self.source_height);
        let cx = f64::from((width as f32 - 1.0) * 0.5);
        let cy = f64::from((height as f32 - 1.0) * 0.5);
        let half = cx.max(cy).max(1.0);
        let m = plan.inverse.map(|row| row.map(f64::from));
        let x_last = f64::from(width - 1);
        let y_last = f64::from(height - 1);
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut den_sign = 0.0;
        let x1 = intermediate.x0 + intermediate.width - 1;
        let y1 = intermediate.y0 + intermediate.height - 1;
        for (x, y) in [
            (intermediate.x0, intermediate.y0),
            (x1, intermediate.y0),
            (intermediate.x0, y1),
            (x1, y1),
        ] {
            let ux = (f64::from(x) + f64::from(plan.offset_x) - cx) / half;
            let uy = (f64::from(y) + f64::from(plan.offset_y) - cy) / half;
            let den = m[2][0] * ux + m[2][1] * uy + m[2][2];
            if den.is_nan() || den.abs() <= 1.0e-6 || den.signum() * den_sign < 0.0 {
                return None;
            }
            den_sign = den.signum();
            let su = (m[0][0] * ux + m[0][1] * uy + m[0][2]) / den;
            let sv = (m[1][0] * ux + m[1][1] * uy + m[1][2]) / den;
            let mut fx = su * half + cx;
            let mut fy = sv * half + cy;
            if plan.flip_horizontal {
                fx = x_last - fx;
            }
            if plan.flip_vertical {
                fy = y_last - fy;
            }
            low = [low[0].min(fx), low[1].min(fy)];
            high = [high[0].max(fx), high[1].max(fy)];
        }
        // A position off the canvas is written black and reads nothing, so
        // the span clamps to the canvas.
        Some(span_region(
            tap_span(low[0], high[0], width, LANCZOS3_TAPS)?,
            tap_span(low[1], high[1], height, LANCZOS3_TAPS)?,
        ))
    }

    /// The rectangle of the source canvas an `output` rectangle of the output
    /// canvas reads. `None` = `output` is not a region of the output canvas,
    /// or the homography has no bounded source for it.
    pub(crate) fn source_region(&self, output: FrameRegion) -> Option<FrameRegion> {
        let output = output
            .validated((self.output_width, self.output_height))
            .ok()?;
        self.warp_source_region(self.intermediate_region(output)?)
    }

    /// The run on the `source` rectangle of the source canvas, writing the
    /// `output` rectangle of the output canvas. `None` = `output` reads a
    /// pixel `source` does not hold.
    pub(crate) fn in_region(&self, source: FrameRegion, output: FrameRegion) -> Option<Self> {
        let source = source
            .validated((self.source_width, self.source_height))
            .ok()?;
        let output = output
            .validated((self.output_width, self.output_height))
            .ok()?;
        let intermediate = self.intermediate_region(output)?;
        source
            .contains(&self.warp_source_region(intermediate)?)
            .then(|| Self {
                region: Some(Placement {
                    source,
                    intermediate,
                    output,
                }),
                ..self.clone()
            })
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Resolution {
    Identity,
    Gpu(Payload),
    Cpu,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TransformTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

pub(super) fn warm(_ctx: &GpuContext) {}

pub(crate) fn resolve(
    settings: &TransformSettings,
    width: u32,
    height: u32,
    scale: DetailScale,
    native: Option<(u32, u32)>,
) -> Resolution {
    if width == 0 || height == 0 {
        return Resolution::Identity;
    }
    let homography_identity = reference::is_identity_homography(settings);
    if homography_identity && reference::upright_needs_pixels(settings) {
        return Resolution::Cpu;
    }

    let resolved = reference::ResolvedTransform::resolve(width, height, settings, scale, native);
    let inverse = resolved.inverse().copied();
    let fit = resolved.fit();
    let transform_active = inverse.is_some() || settings.flip_horizontal || settings.flip_vertical;
    let transform = transform_active.then(|| {
        let window = fit.unwrap_or(reference::FitWindow {
            x0: 0.0,
            y0: 0.0,
            width: width as usize,
            height: height as usize,
        });
        TransformDispatch {
            inverse: inverse.unwrap_or(reference::identity_homography()),
            output_width: window.width as u32,
            output_height: window.height as u32,
            offset_x: window.x0,
            offset_y: window.y0,
            flip_horizontal: settings.flip_horizontal,
            flip_vertical: settings.flip_vertical,
            clamp_to_source: fit.is_some(),
        }
    });
    let (intermediate_width, intermediate_height) = transform
        .map(|plan| (plan.output_width, plan.output_height))
        .unwrap_or((width, height));
    let crop = resolved.crop_window().cloned();
    if transform.is_none() && crop.is_none() {
        return Resolution::Identity;
    }
    let (output_width, output_height) = crop
        .as_ref()
        .map(|window| (window.width as u32, window.height as u32))
        .unwrap_or((intermediate_width, intermediate_height));
    Resolution::Gpu(Payload {
        source_width: width,
        source_height: height,
        transform,
        crop,
        output_width,
        output_height,
        region: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    mut frame: GpuImage,
    payload: &Payload,
) -> Result<GpuImage, String> {
    if let Some(placement) = payload.region {
        return apply_region(ctx, frame, payload, placement);
    }
    if (frame.width, frame.height) != (payload.source_width, payload.source_height) {
        return Err("transform source geometry changed after planning".to_owned());
    }
    if let Some(plan) = payload.transform {
        frame = resample::transform_resident(ctx, frame, plan)?;
    }
    if let Some(window) = payload.crop.as_ref() {
        frame = resample::window_resident(
            ctx,
            frame,
            [window.x0, window.y0, window.x1, window.y1],
            window.width as u32,
            window.height as u32,
        )?;
    }
    Ok(frame)
}

/// [`apply_resident`] of a placed run: the warp writes the intermediate
/// rectangle from the source one, the crop window the output rectangle from
/// the intermediate one, each at its canvas positions.
fn apply_region(
    ctx: &GpuContext,
    mut frame: GpuImage,
    payload: &Payload,
    placement: Placement,
) -> Result<GpuImage, String> {
    if (frame.width, frame.height) != placement.source.extent() {
        return Err("transform source region changed after planning".to_owned());
    }
    let intermediate_canvas = payload.intermediate_dimensions();
    if let Some(plan) = payload.transform {
        // Without a crop the warp writes the output rectangle itself.
        let destination = if payload.crop.is_some() {
            placement.intermediate
        } else {
            placement.output
        };
        frame = resample::transform_resident_in(
            ctx,
            frame,
            TransformDispatch {
                output_width: destination.width,
                output_height: destination.height,
                ..plan
            },
            Some(resample::ResampleRegion {
                source: (payload.source_dimensions(), placement.source.origin()),
                destination: (intermediate_canvas, destination.origin()),
            }),
        )?;
    }
    if let Some(window) = payload.crop.as_ref() {
        let source = if payload.transform.is_some() {
            placement.intermediate
        } else {
            placement.source
        };
        frame = resample::window_resident_in(
            ctx,
            frame,
            [window.x0, window.y0, window.x1, window.y1],
            placement.output.width,
            placement.output.height,
            Some(resample::ResampleRegion {
                source: (intermediate_canvas, source.origin()),
                destination: (
                    (payload.output_width, payload.output_height),
                    placement.output.origin(),
                ),
            }),
        )?;
    }
    Ok(frame)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &TransformSettings,
    scale: DetailScale,
    native: Option<(u32, u32)>,
) -> Result<TransformTimings, String> {
    let Resolution::Gpu(payload) = resolve(settings, image.width, image.height, scale, native)
    else {
        return Ok(TransformTimings::default());
    };
    let mut timings = TransformTimings::default();
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    let output = apply_resident(ctx, frame, &payload)?;
    timings.submit = started.elapsed();
    let mut result = LinearImage {
        width: output.width,
        height: output.height,
        pixels: vec![[0.0; 3]; (output.width as usize) * (output.height as usize)],
    };
    let started = Instant::now();
    output.download_into(ctx, &mut result)?;
    timings.readback = started.elapsed();
    *image = result;
    Ok(timings)
}
