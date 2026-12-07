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
// GPU arm of EXIF orientation. The tag resolves to an integer source-index
// permutation; tags 5..=8 allocate the swapped geometry. It does not own EXIF
// parsing, transform-panel flips, or interpolation.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};

use crate::frame_context::FrameRegion;
use crate::gpu::context::GpuContext;
use crate::operators::orientation;
use crate::pipeline::LinearImage;

use super::super::plumbing::{self, GpuImage, make_step_params};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    tag: u16,
    width: u32,
    height: u32,
    region: Option<Placement>,
}

/// A regional run's buffers: the `source` rectangle of the `width` x `height`
/// canvas in, the `output` rectangle of the oriented canvas out.
#[derive(Clone, Copy, Debug)]
struct Placement {
    source: FrameRegion,
    output: FrameRegion,
}

impl Payload {
    pub(crate) fn output_dimensions(self) -> (u32, u32) {
        self.region.map_or_else(
            || self.canvas_output_dimensions(),
            |placement| placement.output.extent(),
        )
    }

    /// The oriented canvas, whatever the run's placement.
    pub(crate) fn canvas_output_dimensions(self) -> (u32, u32) {
        orientation::display_dimensions(self.width, self.height, self.tag)
    }

    /// The source pixel the oriented pixel `(x, y)` takes, on the canvas: the
    /// shader's permutation.
    fn source_pixel(self, x: u32, y: u32) -> (u32, u32) {
        let (w, h) = (self.width, self.height);
        match self.tag {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            8 => (w - 1 - y, x),
            _ => (x, y),
        }
    }

    /// The source rectangle an `output` rectangle of the oriented canvas takes:
    /// the permutation maps rectangles onto rectangles, so its two corners
    /// bound it. `None` = `output` is not a region of the oriented canvas.
    pub(crate) fn source_region(self, output: FrameRegion) -> Option<FrameRegion> {
        let output = output.validated(self.canvas_output_dimensions()).ok()?;
        let (ax, ay) = self.source_pixel(output.x0, output.y0);
        let (bx, by) =
            self.source_pixel(output.x0 + output.width - 1, output.y0 + output.height - 1);
        Some(FrameRegion::new(
            ax.min(bx),
            ay.min(by),
            ax.abs_diff(bx) + 1,
            ay.abs_diff(by) + 1,
        ))
    }

    /// The run on the `source` rectangle of the canvas, writing the `output`
    /// rectangle of the oriented canvas. `None` = `output` takes a pixel
    /// `source` does not hold.
    pub(crate) fn in_region(self, source: FrameRegion, output: FrameRegion) -> Option<Self> {
        let source = source.validated((self.width, self.height)).ok()?;
        source
            .contains(&self.source_region(output)?)
            .then_some(Self {
                region: Some(Placement { source, output }),
                ..self
            })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OrientationParams {
    src_dims: [u32; 4],
    dst_dims: [u32; 4],
    canvas: [u32; 4],
    origin: [u32; 4],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OrientationTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-orientation",
            include_str!("../shaders/orientation.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "orientation")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(tag: Option<u16>, width: u32, height: u32) -> Option<Payload> {
    let tag = tag.filter(|tag| matches!(tag, 2..=8))?;
    (width > 0 && height > 0).then_some(Payload {
        tag,
        width,
        height,
        region: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: GpuImage,
    payload: Payload,
) -> Result<GpuImage, String> {
    let (source, origin) =
        payload
            .region
            .map_or(((payload.width, payload.height), [0; 4]), |placement| {
                (
                    placement.source.extent(),
                    [
                        placement.source.x0,
                        placement.source.y0,
                        placement.output.x0,
                        placement.output.y0,
                    ],
                )
            });
    if (frame.width, frame.height) != source {
        return Err("orientation source geometry changed after planning".to_owned());
    }
    let (width, height) = payload.output_dimensions();
    let output = GpuImage::allocate(ctx, width, height)?;
    let params = OrientationParams {
        src_dims: [frame.width, frame.height, u32::from(payload.tag), 0],
        dst_dims: [width, height, 0, 0],
        canvas: [payload.width, payload.height, 0, 0],
        origin,
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf), (2, &output.buf)],
        (width, height),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    Ok(output)
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    tag: u16,
) -> Result<OrientationTimings, String> {
    let Some(payload) = resolve(Some(tag), image.width, image.height) else {
        return Ok(OrientationTimings::default());
    };
    let mut timings = OrientationTimings::default();
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    let output = apply_resident(ctx, frame, payload)?;
    timings.submit = started.elapsed();
    let (width, height) = payload.output_dimensions();
    let mut result = LinearImage {
        width,
        height,
        pixels: vec![[0.0; 3]; (width as usize) * (height as usize)],
    };
    let started = Instant::now();
    output.download_into(ctx, &mut result)?;
    timings.readback = started.elapsed();
    *image = result;
    Ok(timings)
}
