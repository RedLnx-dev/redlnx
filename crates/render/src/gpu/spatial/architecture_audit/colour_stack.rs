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
// Typed parity, routing, and completion-time audit for the fused colour stack.
// Product dispatch has no toggle; legacy selection and sabotage live only here.
// Upload, reset, and readback are excluded from reported kernel measurements.

use std::time::Instant;

use redlnx_common::{DevelopSettings, FilmSimulation, HSLChannel};

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::chain::{self, ChainOpKind, ColourDispatch};
use crate::gpu::spatial::ops::{
    calibration, color_grading, colour_stack, film_simulation, hsl, vibrance_saturation,
};
use crate::gpu::spatial::plumbing::GpuImage;
use crate::operators::basic::vibrance_saturation::VibranceSaturationParams;
use crate::operators::colour::color_grading::ColorGradingParams;
use crate::pipeline::LinearImage;

pub const VIBRANCE_BIT: u32 = colour_stack::VIBRANCE_BIT;
pub const HSL_BIT: u32 = colour_stack::HSL_BIT;
pub const CALIBRATION_BIT: u32 = colour_stack::CALIBRATION_BIT;
pub const COLOR_GRADING_BIT: u32 = colour_stack::COLOR_GRADING_BIT;
pub const FILM_SIMULATION_BIT: u32 = colour_stack::FILM_SIMULATION_BIT;

const WARMUP_SAMPLES: usize = 3;
const SIZES: [ColourStackSize; 3] = [
    ColourStackSize {
        label: "2048",
        width: 2048,
        height: 1365,
    },
    ColourStackSize {
        label: "24MP",
        width: 6000,
        height: 4000,
    },
    ColourStackSize {
        label: "45MP",
        width: 8256,
        height: 5504,
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Execution {
    Legacy,
    Fused,
    FusedEnableMask(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DispatchRoute {
    None,
    Individual,
    Fused,
    LegacyFallback,
}

#[derive(Clone, Copy, Debug)]
pub struct ColourStackSize {
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct ColourStackMeasurement {
    pub size: ColourStackSize,
    pub samples: usize,
    pub legacy_p50_ms: f64,
    pub fused_p50_ms: f64,
}

impl ColourStackMeasurement {
    pub fn speedup(&self) -> f64 {
        self.legacy_p50_ms / self.fused_p50_ms
    }
}

pub fn classify(kinds: &[ChainOpKind]) -> DispatchRoute {
    match chain::classify_colour_kinds(kinds) {
        None => DispatchRoute::None,
        Some(ColourDispatch::Individual) => DispatchRoute::Individual,
        Some(ColourDispatch::Fused) => DispatchRoute::Fused,
        Some(ColourDispatch::LegacyFallback) => DispatchRoute::LegacyFallback,
    }
}

pub fn apply(
    ctx: &GpuContext,
    image: &mut LinearImage,
    adjustments: &DevelopSettings,
    execution: Execution,
) -> Result<usize, String> {
    let resolved = Resolved::new(adjustments);
    if resolved.len() == 0 {
        return Ok(0);
    }
    let frame = GpuImage::upload(ctx, image)?;
    let dispatches = resolved.apply(ctx, &frame, execution)?;
    frame.download_into(ctx, image)?;
    Ok(dispatches)
}

pub fn measure(ctx: &GpuContext, samples: usize) -> Result<Vec<ColourStackMeasurement>, String> {
    if samples == 0 {
        return Err("colour-stack audit requires at least one sample".to_owned());
    }
    let adjustments = benchmark_adjustments();
    let resolved = Resolved::new(&adjustments);
    let mut measurements = Vec::with_capacity(SIZES.len());
    for size in SIZES {
        let input = benchmark_input(size.width, size.height);
        let pristine = GpuImage::upload(ctx, &input)?;
        drop(input);
        let frame = GpuImage::allocate(ctx, size.width, size.height)?;

        for execution in [Execution::Legacy, Execution::Fused] {
            for _ in 0..WARMUP_SAMPLES {
                reset(ctx, &pristine, &frame)?;
                resolved.apply(ctx, &frame, execution)?;
                crate::gpu::context::wait_for_device(&ctx.device)?;
            }
        }

        let mut legacy = Vec::with_capacity(samples);
        let mut fused = Vec::with_capacity(samples);
        for _ in 0..samples {
            legacy.push(timed(ctx, &pristine, &frame, &resolved, Execution::Legacy)?);
            fused.push(timed(ctx, &pristine, &frame, &resolved, Execution::Fused)?);
        }
        measurements.push(ColourStackMeasurement {
            size,
            samples,
            legacy_p50_ms: median(&mut legacy),
            fused_p50_ms: median(&mut fused),
        });
    }
    Ok(measurements)
}

struct Resolved {
    vibrance_saturation: Option<vibrance_saturation::Payload>,
    hsl: Option<Box<hsl::Payload>>,
    calibration: Option<calibration::Payload>,
    color_grading: Option<color_grading::Payload>,
    film_simulation: Option<Box<film_simulation::Payload>>,
}

impl Resolved {
    fn new(adjustments: &DevelopSettings) -> Self {
        Self {
            vibrance_saturation: vibrance_saturation::resolve(VibranceSaturationParams {
                vibrance: adjustments.vibrance as f32 / 100.0,
                saturation: adjustments.saturation as f32 / 100.0,
            }),
            hsl: hsl::resolve(
                &adjustments.hsl,
                crate::operators::detail::DetailScale::NATIVE,
                adjustments.exposure,
            ),
            calibration: calibration::resolve(&adjustments.calibration),
            color_grading: color_grading::resolve_with_skin(
                ColorGradingParams::from_adjustments(adjustments),
                adjustments.exposure,
                if adjustments.is_toned() {
                    0.0
                } else {
                    adjustments.colorist.skin
                },
            ),
            film_simulation: film_simulation::resolve(
                adjustments.film_simulation,
                adjustments.film_simulation_strength,
                adjustments.convert_to_grayscale,
            ),
        }
    }

    fn len(&self) -> usize {
        usize::from(self.vibrance_saturation.is_some())
            + usize::from(self.hsl.is_some())
            + usize::from(self.calibration.is_some())
            + usize::from(self.color_grading.is_some())
            + usize::from(self.film_simulation.is_some())
    }

    fn fused_payload(&self) -> colour_stack::Payload<'_> {
        colour_stack::Payload::new(
            self.vibrance_saturation,
            self.hsl.as_deref(),
            self.calibration,
            None,
            self.color_grading,
            self.film_simulation.as_deref(),
        )
    }

    fn apply(
        &self,
        ctx: &GpuContext,
        frame: &GpuImage,
        execution: Execution,
    ) -> Result<usize, String> {
        match execution {
            Execution::Legacy => {
                if let Some(payload) = self.vibrance_saturation {
                    vibrance_saturation::apply_resident(ctx, frame, payload)?;
                }
                if let Some(payload) = self.hsl.as_deref() {
                    hsl::apply_resident(ctx, frame, payload)?;
                }
                if let Some(payload) = self.calibration {
                    calibration::apply_resident(ctx, frame, payload)?;
                }
                if let Some(payload) = self.color_grading {
                    color_grading::apply_resident(ctx, frame, payload)?;
                }
                if let Some(payload) = self.film_simulation.as_deref() {
                    film_simulation::apply_resident(ctx, frame, payload)?;
                }
                Ok(self.len())
            }
            Execution::Fused => {
                colour_stack::apply_resident(ctx, frame, self.fused_payload())?;
                Ok(1)
            }
            Execution::FusedEnableMask(mask) => {
                colour_stack::apply_resident(
                    ctx,
                    frame,
                    self.fused_payload().with_enable_mask(mask),
                )?;
                Ok(1)
            }
        }
    }
}

fn benchmark_adjustments() -> DevelopSettings {
    let mut adjustments = DevelopSettings {
        vibrance: 73,
        saturation: -25,
        color_grading_blending: 100,
        split_toning_balance: 75,
        film_simulation: Some(FilmSimulation::ClassicChrome),
        film_simulation_strength: 65,
        ..DevelopSettings::default()
    };
    adjustments.hsl.red = HSLChannel {
        hue: 100,
        saturation: -80,
        luminance: 65,
    };
    adjustments.hsl.green = HSLChannel {
        hue: -100,
        saturation: 100,
        luminance: -70,
    };
    adjustments.calibration.red_hue = 100.0;
    adjustments.calibration.red_saturation = -80.0;
    adjustments.calibration.green_hue = -100.0;
    adjustments.calibration.green_saturation = 100.0;
    adjustments.calibration.blue_hue = 70.0;
    adjustments.calibration.blue_saturation = 90.0;
    adjustments.calibration.shadows.tint = -75.0;
    adjustments.shadows_tint.hue = 359;
    adjustments.shadows_tint.saturation = 100;
    adjustments.shadows_tint.luminance = -100;
    adjustments
}

fn benchmark_input(width: u32, height: u32) -> LinearImage {
    let pixels = (0..(width as usize * height as usize))
        .map(|index| {
            let x = (index % width as usize) as f32 / width.saturating_sub(1).max(1) as f32;
            let y = (index / width as usize) as f32 / height.saturating_sub(1).max(1) as f32;
            [
                0.01 + 3.0 * x * x,
                0.005 + 1.4 * y,
                0.02 + 2.2 * (1.0 - x) * (0.1 + 0.9 * y),
            ]
        })
        .collect();
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn timed(
    ctx: &GpuContext,
    pristine: &GpuImage,
    frame: &GpuImage,
    resolved: &Resolved,
    execution: Execution,
) -> Result<f64, String> {
    reset(ctx, pristine, frame)?;
    let started = Instant::now();
    resolved.apply(ctx, frame, execution)?;
    crate::gpu::context::wait_for_device(&ctx.device)?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

fn reset(ctx: &GpuContext, pristine: &GpuImage, frame: &GpuImage) -> Result<(), String> {
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-colour-stack-reset"),
        });
    let bytes = u64::from(frame.width) * u64::from(frame.height) * 16;
    encoder.copy_buffer_to_buffer(&pristine.buf, 0, &frame.buf, 0, bytes);
    ctx.queue.submit(std::iter::once(encoder.finish()));
    crate::gpu::context::wait_for_device(&ctx.device)
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}
