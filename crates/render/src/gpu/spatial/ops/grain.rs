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
// GPU arm of the deterministic film-grain operator. Grain parameters and the
// photographic-paper response LUT resolve on the CPU at plan time; the shader
// reproduces the reference's fixed-seed simplex field and Oklab-L perturbation.
// The CPU operator remains the reference and fallback.

use std::sync::{Arc, OnceLock};

use bytemuck::{Pod, Zeroable};
use redlnx_common::GrainSettings;
use wgpu::util::BufferInitDescriptor;

use crate::operators::effect::grain::{
    GRAD3, GRAIN_LIGHTNESS_STRENGTH_SCALE, PERM256, preset, response_lut,
};
use crate::pipeline::LinearImage;

use super::super::super::context::{GpuContext, ResidentSlot};
use super::super::plumbing::{self, GpuImage, make_step_params};

/// The reference tables in the widths the uniform buffer requires: gradients
/// pad to vec4, permutation widens to u32. Derived so neither can drift.
const GRADIENTS: [[f32; 4]; 12] = {
    let mut out = [[0.0; 4]; 12];
    let mut i = 0;
    while i < 12 {
        out[i] = [GRAD3[i][0], GRAD3[i][1], GRAD3[i][2], 0.0];
        i += 1;
    }
    out
};

const PERMUTATION: [u32; 256] = {
    let mut out = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        out[i] = PERM256[i] as u32;
        i += 1;
    }
    out
};

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    strength: f32,
    zoom: f32,
    tilt: f32,
    l_gain: f32,
    lut: Arc<[f32]>,
    /// `(canvas, region)` of a buffer cut from a larger canvas; `None` = the
    /// buffer is its own canvas.
    window: plumbing::CanvasWindow,
}

impl Payload {
    pub(crate) fn in_window(
        &self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self.clone()
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GrainParams {
    dims: [u32; 4],
    noise: [f32; 4],
    exposure: [f32; 4],
}

#[derive(Default)]
struct Tables {
    responses: Vec<(usize, Arc<[f32]>, wgpu::Buffer)>,
    permutation: Option<wgpu::Buffer>,
    gradients: Option<wgpu::Buffer>,
}
static TABLES: OnceLock<ResidentSlot<Tables>> = OnceLock::new();

fn upload<T: Pod>(ctx: &GpuContext, label: &str, values: &[T]) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(values),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let source = [
            include_str!("../shaders/colour_common.wgsl"),
            "\n",
            include_str!("../shaders/simplex_noise.wgsl"),
            "\n",
            include_str!("../shaders/grain.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "redlnx-gpu-grain", &source);
        plumbing::pipeline(&ctx.device, &module, "grain")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(settings: &GrainSettings, exposure_ev: f32) -> Option<Payload> {
    if crate::operators::effect::grain::is_identity(settings) {
        return None;
    }
    let (_, size_multiplier, roughness_tilt) = preset(settings.film_type);
    let strength = (settings.amount / 100.0).clamp(0.0, 1.0) * GRAIN_LIGHTNESS_STRENGTH_SCALE;
    let size = ((settings.size / 100.0).clamp(0.0, 1.0) * size_multiplier).clamp(0.0, 1.5);
    let zoom = (1.0 + 8.0 * size) / 800.0;
    let tilt = ((settings.roughness / 100.0).clamp(0.0, 1.0) + roughness_tilt).clamp(0.0, 1.0);
    let l_gain = crate::operators::effect::recipe::linear_ev_gain(exposure_ev).cbrt();
    Some(Payload {
        strength,
        zoom,
        tilt,
        l_gain,
        lut: response_lut(settings.film_type),
        window: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let mut cache = TABLES
        .get_or_init(ResidentSlot::new)
        .take()
        .unwrap_or_default();
    let key = Arc::as_ptr(&payload.lut) as *const f32 as usize;
    let index = if let Some(index) = cache.responses.iter().position(|(id, _, _)| *id == key) {
        index
    } else {
        let buffer = upload(ctx, "grain-response", payload.lut.as_ref())?;
        cache.responses.push((key, payload.lut.clone(), buffer));
        cache.responses.len() - 1
    };
    if cache.permutation.is_none() {
        cache.permutation = Some(upload(ctx, "grain-permutation", &PERMUTATION)?);
        cache.gradients = Some(upload(ctx, "grain-gradients", &GRADIENTS)?);
    }
    let lut = &cache.responses[index].2;
    let permutation = cache.permutation.as_ref().expect("uploaded permutation");
    let gradients = cache.gradients.as_ref().expect("uploaded gradients");
    // The canvas window of a regional run (see the vignette); a frame of other
    // dims is its own canvas, as on the CPU.
    let (canvas, origin) = plumbing::window_of(payload.window, frame);

    let params = GrainParams {
        dims: [frame.width, frame.height, origin.0, origin.1],
        noise: [
            1.0 / canvas.0.min(canvas.1).max(1) as f32,
            payload.strength,
            payload.zoom,
            payload.tilt,
        ],
        exposure: [payload.l_gain, 1.0 / payload.l_gain, 0.0, 0.0],
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf), (2, lut), (3, permutation), (4, gradients)],
        (frame.width, frame.height),
    )?;
    let result = plumbing::submit_steps(ctx, &[step]);
    TABLES.get().expect("initialized tables").park(cache);
    result
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    settings: &GrainSettings,
) -> Result<(), String> {
    let Some(payload) = resolve(settings, 0.0) else {
        return Ok(());
    };
    if image.pixels.is_empty() {
        return Ok(());
    }
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, &payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
