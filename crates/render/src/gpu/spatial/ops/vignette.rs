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
// GPU arm of the post-crop vignette (`operators::effect::vignette`, the
// reference). Sliders resolve to falloff terms on the CPU; the kernel evaluates
// the radial weight and one of the three styles.
//
// The payload carries no plan-time geometry. The vignette is the last develop
// row, so it executes after orientation/transform: the centre and half-extents
// come from the frame the run holds. A regional run binds the canvas window
// its buffer is cut from; the falloff is then centred on that canvas and each
// pixel sits at its canvas coordinate, as in the CPU `apply_in`.

use bytemuck::{Pod, Zeroable};
use redlnx_common::VignetteSettings;

use crate::color::{LUMA_B, LUMA_G, LUMA_R};
use crate::operators::effect::vignette::{
    COLOR_PRIORITY_SAT_K, Mode as VignetteMode, VIGNETTE_MAX_STOPS, half_extents,
    resolve as resolve_terms,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

const MODE_HIGHLIGHT_PRIORITY: u32 = 0;
const MODE_COLOR_PRIORITY: u32 = 1;
const MODE_PAINT_OVERLAY: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    mode: u32,
    inner: f32,
    outer: f32,
    exponent: f32,
    circle: f32,
    strength: f32,
    hl_contrast: f32,
    paint: f32,
    linear_gain: f32,
    /// `(canvas, region)` of a buffer cut from a larger canvas; `None` = the
    /// buffer is its own canvas.
    window: plumbing::CanvasWindow,
}

impl Payload {
    pub(crate) fn in_window(
        self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VignetteParams {
    dims: [u32; 4],
    geom: [f32; 4],
    curve: [f32; 4],
    look: [f32; 4],
    luma: [f32; 4],
    origin: [u32; 4],
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::module(
            &ctx.device,
            "redlnx-gpu-vignette",
            include_str!("../shaders/vignette.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "vignette")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(settings: &VignetteSettings, exposure_ev: f32) -> Option<Payload> {
    // The CPU owns the slider normalization and falloff geometry; this payload
    // only carries the resolved terms to the shader.
    let terms = resolve_terms(settings, exposure_ev)?;
    Some(Payload {
        mode: match terms.mode {
            VignetteMode::ColorPriority => MODE_COLOR_PRIORITY,
            VignetteMode::PaintOverlay => MODE_PAINT_OVERLAY,
            VignetteMode::HighlightPriority => MODE_HIGHLIGHT_PRIORITY,
        },
        inner: terms.inner,
        outer: terms.outer,
        exponent: terms.exponent,
        circle: terms.circle,
        strength: terms.strength,
        hl_contrast: terms.hl_contrast,
        paint: terms.paint,
        linear_gain: terms.linear_gain,
        window: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    // The window applies to the buffer it was bound for; a frame of other dims
    // (a geometry row resized it) is its own canvas, as on the CPU.
    let (canvas, origin) = plumbing::window_of(payload.window, frame);

    let center_x = canvas.0 as f32 * 0.5;
    let center_y = canvas.1 as f32 * 0.5;
    let (extent_x, extent_y) = half_extents(canvas, payload.circle);
    let params = VignetteParams {
        dims: [frame.width, frame.height, payload.mode, 0],
        geom: [center_x, center_y, extent_x, extent_y],
        curve: [
            payload.inner,
            payload.outer,
            payload.exponent,
            payload.strength,
        ],
        look: [
            payload.hl_contrast,
            payload.paint,
            COLOR_PRIORITY_SAT_K,
            VIGNETTE_MAX_STOPS,
        ],
        luma: [LUMA_R, LUMA_G, LUMA_B, payload.linear_gain],
        origin: [origin.0, origin.1, 0, 0],
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &VignetteSettings,
) -> Result<(), String> {
    let Some(payload) = resolve(settings, 0.0) else {
        return Ok(());
    };
    if image.pixels.is_empty() {
        return Ok(());
    }
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
