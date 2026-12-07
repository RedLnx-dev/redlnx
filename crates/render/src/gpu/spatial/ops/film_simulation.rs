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
// GPU arm of Film Simulation. Preset selection and strength resolution stay on
// the CPU; the shader receives one compact per-simulation parameter block.

use bytemuck::{Pod, Zeroable};
use redlnx_common::FilmSimulation;

use crate::color::REC709_LUMA;
use crate::operators::film_simulation;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

const FLAG_BW: u32 = 1;
const FLAG_TONING: u32 = 2;
const FLAG_HUE_SHIFTS: u32 = 4;

use crate::operators::film_simulation::{FilmPreset, ID, preset_for};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    flags: [u32; 4],
    base: [f32; 4],
    bw: [f32; 4],
    toning: [f32; 4],
    shifts: [[f32; 4]; 8],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    params: Params,
}

impl Payload {
    pub(super) fn flags(&self) -> [u32; 4] {
        self.params.flags
    }

    pub(super) fn base(&self) -> [f32; 4] {
        self.params.base
    }

    pub(super) fn bw(&self) -> [f32; 4] {
        self.params.bw
    }

    pub(super) fn toning(&self) -> [f32; 4] {
        self.params.toning
    }

    pub(super) fn shifts(&self) -> [[f32; 4]; 8] {
        self.params.shifts
    }
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "redlnx-gpu-film-simulation",
            include_str!("../shaders/film_simulation.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "film_simulation")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(
    simulation: Option<FilmSimulation>,
    strength: i32,
    convert_to_grayscale: bool,
) -> Option<Box<Payload>> {
    if film_simulation::is_identity(simulation, convert_to_grayscale) {
        return None;
    }
    let mut preset = simulation.map_or(
        FilmPreset {
            saturation: 0.0,
            // No contrast: before Exposure it crushes a pushed RAW (CPU arm).
            contrast: 0.0,
            bw_weights: Some(REC709_LUMA),
            ..ID
        },
        preset_for,
    );
    if convert_to_grayscale {
        preset.saturation = 0.0;
        preset.bw_weights.get_or_insert(REC709_LUMA);
    }

    let intensity = 1.0 + strength.clamp(-100, 100) as f32 / 100.0 * 0.5;
    let mut flags = 0;
    let bw = preset.bw_weights.map_or([0.0; 4], |weights| {
        flags |= FLAG_BW;
        [weights[0], weights[1], weights[2], 0.0]
    });
    let toning = preset.toning.map_or([0.0, 0.0, 0.0, intensity], |tone| {
        flags |= FLAG_TONING;
        [tone[0], tone[1], tone[2], intensity]
    });
    let mut shifts = [[0.0; 4]; 8];
    for (index, entry) in preset.hue_shifts.into_iter().enumerate() {
        if let Some(entry) = entry {
            flags |= FLAG_HUE_SHIFTS;
            shifts[index * 2] = [
                entry.center_deg,
                entry.half_width_deg,
                entry.sat_mul,
                entry.hue_shift_deg,
            ];
            shifts[index * 2 + 1] = [entry.lum_mul, 1.0, 0.0, 0.0];
        }
    }
    Some(Box::new(Payload {
        params: Params {
            dims: [0; 4],
            flags: [flags, 0, 0, 0],
            base: [
                1.0 + (preset.saturation - 1.0) * intensity,
                preset.contrast * intensity,
                preset.warmth * intensity * 0.05,
                preset.shadow_lift * intensity * 0.5,
            ],
            bw,
            toning,
            shifts,
        },
    }))
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let mut params = payload.params;
    params.dims[0] = frame.width;
    params.dims[1] = frame.height;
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
    simulation: Option<FilmSimulation>,
    strength: i32,
    convert_to_grayscale: bool,
) -> Result<(), String> {
    let Some(payload) = resolve(simulation, strength, convert_to_grayscale) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, &payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
