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
// Fused GPU execution for the contiguous MiddleTail colour operators.
// CPU-resolved payloads remain authoritative; this module only packs them.
// Individual operator pipelines remain the fallback and audit oracle.

use bytemuck::{Pod, Zeroable};

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};
use super::{calibration, color_grading, colorist, film_simulation, hsl, vibrance_saturation};

pub(in crate::gpu::spatial) const VIBRANCE_BIT: u32 = 1;
pub(in crate::gpu::spatial) const HSL_BIT: u32 = 2;
pub(in crate::gpu::spatial) const CALIBRATION_BIT: u32 = 4;
pub(in crate::gpu::spatial) const COLOR_GRADING_BIT: u32 = 8;
pub(in crate::gpu::spatial) const FILM_SIMULATION_BIT: u32 = 16;
pub(in crate::gpu::spatial) const COLORIST_BIT: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    enabled: [u32; 4],
    vibrance_saturation: [f32; 4],
    calibration_axes: [[f32; 4]; 3],
    calibration_values: [f32; 4],
    colorist: colorist::Uniform,
    color_grading: color_grading::Tables,
    film_flags: [u32; 4],
    film_base: [f32; 4],
    film_bw: [f32; 4],
    film_toning: [f32; 4],
    film_shifts: [[f32; 4]; 8],
}

#[derive(Clone, Copy)]
pub(in crate::gpu::spatial) struct Payload<'a> {
    vibrance_saturation: Option<vibrance_saturation::Payload>,
    hsl: Option<&'a hsl::Payload>,
    calibration: Option<calibration::Payload>,
    colorist: Option<colorist::Payload>,
    color_grading: Option<color_grading::Payload>,
    film_simulation: Option<&'a film_simulation::Payload>,
    enable_mask: u32,
}

impl<'a> Payload<'a> {
    pub(in crate::gpu::spatial) fn new(
        vibrance_saturation: Option<vibrance_saturation::Payload>,
        hsl: Option<&'a hsl::Payload>,
        calibration: Option<calibration::Payload>,
        colorist: Option<colorist::Payload>,
        color_grading: Option<color_grading::Payload>,
        film_simulation: Option<&'a film_simulation::Payload>,
    ) -> Self {
        let enabled = |present, bit| if present { bit } else { 0 };
        let enable_mask = enabled(vibrance_saturation.is_some(), VIBRANCE_BIT)
            | enabled(hsl.is_some(), HSL_BIT)
            | enabled(calibration.is_some(), CALIBRATION_BIT)
            | enabled(colorist.is_some(), COLORIST_BIT)
            | enabled(color_grading.is_some(), COLOR_GRADING_BIT)
            | enabled(film_simulation.is_some(), FILM_SIMULATION_BIT);
        Self {
            vibrance_saturation,
            hsl,
            calibration,
            colorist,
            color_grading,
            film_simulation,
            enable_mask,
        }
    }

    #[cfg(feature = "render-audit")]
    pub(in crate::gpu::spatial) fn with_enable_mask(mut self, enable_mask: u32) -> Self {
        self.enable_mask = enable_mask;
        self
    }

    pub(super) fn len(self) -> usize {
        self.enable_mask.count_ones() as usize
    }

    fn params(self, frame: &GpuImage) -> Params {
        let calibration = self.calibration;
        let color_grading = self.color_grading;
        Params {
            dims: [frame.width, frame.height, 0, 0],
            enabled: [self.enable_mask, 0, 0, 0],
            vibrance_saturation: self
                .vibrance_saturation
                .map_or([0.0; 4], vibrance_saturation::Payload::values),
            calibration_axes: calibration.map_or([[0.0; 4]; 3], calibration::Payload::axes),
            calibration_values: calibration.map_or([0.0; 4], calibration::Payload::values),
            colorist: self
                .colorist
                .map_or_else(Zeroable::zeroed, colorist::Payload::uniform),
            color_grading: color_grading
                .map_or_else(Zeroable::zeroed, color_grading::Payload::tables),
            film_flags: self
                .film_simulation
                .map_or([0; 4], film_simulation::Payload::flags),
            film_base: self
                .film_simulation
                .map_or([0.0; 4], film_simulation::Payload::base),
            film_bw: self
                .film_simulation
                .map_or([0.0; 4], film_simulation::Payload::bw),
            film_toning: self
                .film_simulation
                .map_or([0.0; 4], film_simulation::Payload::toning),
            film_shifts: self
                .film_simulation
                .map_or([[0.0; 4]; 8], film_simulation::Payload::shifts),
        }
    }
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "redlnx-gpu-colour-stack",
            include_str!("../shaders/colour_stack.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "colour_stack")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(in crate::gpu::spatial) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload<'_>,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 || payload.len() == 0 {
        return Ok(());
    }
    // Spatial HSL stays resident between the two pointwise spans.
    if payload.enable_mask & HSL_BIT != 0 {
        let before = Payload {
            enable_mask: payload.enable_mask & VIBRANCE_BIT,
            ..payload
        };
        apply_resident(ctx, frame, before)?;
        if let Some(hsl) = payload.hsl {
            super::hsl::apply_resident(ctx, frame, hsl)?;
        }
        let after = Payload {
            enable_mask: payload.enable_mask & !(VIBRANCE_BIT | HSL_BIT),
            ..payload
        };
        return apply_resident(ctx, frame, after);
    }
    let params = payload.params(frame);
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}
