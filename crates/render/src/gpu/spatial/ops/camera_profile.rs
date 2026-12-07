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
// GPU arm of the Layer-4d camera-profile baseline. Plan-time selects and packs
// the CPU reference preset; the shader applies its pointwise colour character.
// Neutral is an exact identity and never reaches the device.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};

use crate::operators::colour::camera_profile_presets::{
    CalibrationAdjustments, CameraProfileBaseline, CameraProfilePreset, HUE_BAND_EDGE, LANDSCAPE,
    LightnessSaturation, MONOCHROME_ACROS_STANDARD, MonochromePreset, PORTRAIT,
    SHADOW_PUSH_FOLIAGE_FULL_CHROMA, SHADOW_PUSH_FOLIAGE_HALF_WIDTH_DEG,
    SHADOW_PUSH_FOLIAGE_HUE_DEG, STANDARD, STANDARD_COMPATIBLE, exposure_lightness,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

const FLAG_SKIN: u32 = 1;
const FLAG_CALIBRATION: u32 = 2;
const FLAG_LIGHTNESS_SATURATION: u32 = 4;
const FLAG_LIGHTNESS_RATIO: u32 = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CameraProfileParams {
    header: [u32; 4],
    global: [f32; 4],
    pushes: [f32; 4],
    bands: [[f32; 4]; 8],
    skin_primary: [f32; 4],
    skin_effect: [f32; 4],
    monochrome: [f32; 4],
    calibration_axes: [[f32; 4]; 3],
    calibration_values: [f32; 4],
    lightness_saturation: [[f32; 4]; 2],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    params: CameraProfileParams,
}

#[derive(Debug)]
pub(crate) enum Resolution {
    Identity,
    Gpu(Box<Payload>),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CameraProfileTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::module(
            &ctx.device,
            "redlnx-gpu-camera-profile",
            include_str!("../shaders/camera_profile.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "camera_profile")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(baseline: CameraProfileBaseline) -> Resolution {
    match baseline {
        CameraProfileBaseline::Neutral => Resolution::Identity,
        CameraProfileBaseline::Standard => Resolution::Gpu(Box::new(Payload::colour(&STANDARD))),
        CameraProfileBaseline::StandardCompatible => {
            Resolution::Gpu(Box::new(Payload::colour(&STANDARD_COMPATIBLE)))
        }
        CameraProfileBaseline::Landscape => Resolution::Gpu(Box::new(Payload::colour(&LANDSCAPE))),
        CameraProfileBaseline::Portrait => Resolution::Gpu(Box::new(Payload::colour(&PORTRAIT))),
        CameraProfileBaseline::Monochrome => {
            Resolution::Gpu(Box::new(Payload::monochrome(&MONOCHROME_ACROS_STANDARD)))
        }
    }
}

/// The CPU's `camera_profile_presets::apply_lightness_exposure`: the gain of
/// the saturation that follows lightness after the Exposure slider over its
/// gain at Exposure 0. `None` = identity.
pub(crate) fn resolve_lightness_exposure(
    baseline: CameraProfileBaseline,
    exposure_ev: f32,
) -> Option<Box<Payload>> {
    let (at_zero, exposed) = exposure_lightness(baseline, exposure_ev)?;
    Some(Box::new(Payload::lightness_ratio(at_zero, exposed)))
}

impl Payload {
    fn colour(preset: &CameraProfilePreset) -> Self {
        let mut bands = [[0.0; 4]; 8];
        for (index, band) in preset.hue_bands.iter().enumerate() {
            if let Some(band) = band {
                bands[index * 2] = [
                    band.center_deg,
                    band.half_width_deg,
                    band.sat_mul,
                    band.hue_shift_deg,
                ];
                bands[index * 2 + 1] = [band.lum_mul, 1.0, HUE_BAND_EDGE, 0.0];
            }
        }

        let (skin_primary, skin_effect, skin_flag) =
            preset.skin_wedge.map_or(([0.0; 4], [0.0; 4], 0), |skin| {
                (
                    [
                        skin.primary_center_deg,
                        skin.primary_half_width_deg,
                        skin.secondary_center_deg,
                        skin.secondary_half_width_deg,
                    ],
                    [skin.sat_protection, skin.warm_shadow_lift, 0.0, 0.0],
                    FLAG_SKIN,
                )
            });
        let (calibration_axes, calibration_values, calibration_flag) = preset
            .calibration
            .map_or(([[0.0; 4]; 3], [0.0; 4], 0), resolve_calibration);
        let (lightness_saturation, lightness_flag) =
            preset
                .lightness_saturation
                .map_or(([[0.0; 4]; 2], 0), |by| {
                    (
                        [
                            [by.from, by.to, by.dark, by.bright],
                            [by.hue_center_deg, by.hue_half_width_deg, 0.0, 0.0],
                        ],
                        FLAG_LIGHTNESS_SATURATION,
                    )
                });

        Self {
            params: CameraProfileParams {
                header: [0, 0, 0, skin_flag | calibration_flag | lightness_flag],
                global: [
                    preset.saturation_overall,
                    SHADOW_PUSH_FOLIAGE_HUE_DEG,
                    SHADOW_PUSH_FOLIAGE_HALF_WIDTH_DEG,
                    SHADOW_PUSH_FOLIAGE_FULL_CHROMA,
                ],
                pushes: [
                    preset.shadow_chroma_push.direction_deg.to_radians(),
                    preset.shadow_chroma_push.magnitude,
                    preset.highlight_chroma_push.direction_deg.to_radians(),
                    preset.highlight_chroma_push.magnitude,
                ],
                bands,
                skin_primary,
                skin_effect,
                monochrome: [0.0; 4],
                calibration_axes,
                calibration_values,
                lightness_saturation,
            },
        }
    }

    /// Only the saturation ratio of [`resolve_lightness_exposure`]: the shared
    /// hue band and gains, the knots after Exposure in `[0].xy` and at
    /// Exposure 0 in `[1].zw`.
    fn lightness_ratio(at_zero: LightnessSaturation, exposed: LightnessSaturation) -> Self {
        Self {
            params: CameraProfileParams {
                header: [0, 0, 0, FLAG_LIGHTNESS_SATURATION | FLAG_LIGHTNESS_RATIO],
                global: [1.0, 0.0, 0.0, 0.0],
                pushes: [0.0; 4],
                bands: [[0.0; 4]; 8],
                skin_primary: [0.0; 4],
                skin_effect: [0.0; 4],
                monochrome: [0.0; 4],
                calibration_axes: [[0.0; 4]; 3],
                calibration_values: [0.0; 4],
                lightness_saturation: [
                    [exposed.from, exposed.to, exposed.dark, exposed.bright],
                    [
                        exposed.hue_center_deg,
                        exposed.hue_half_width_deg,
                        at_zero.from,
                        at_zero.to,
                    ],
                ],
            },
        }
    }

    fn monochrome(preset: &MonochromePreset) -> Self {
        Self {
            params: CameraProfileParams {
                header: [0, 0, 1, 0],
                global: [1.0, 0.0, 0.0, 0.0],
                pushes: [0.0; 4],
                bands: [[0.0; 4]; 8],
                skin_primary: [0.0; 4],
                skin_effect: [0.0; 4],
                monochrome: [preset.r_weight, preset.g_weight, preset.b_weight, 0.0],
                calibration_axes: [[0.0; 4]; 3],
                calibration_values: [0.0; 4],
                lightness_saturation: [[0.0; 4]; 2],
            },
        }
    }
}

fn resolve_calibration(cal: CalibrationAdjustments) -> ([[f32; 4]; 3], [f32; 4], u32) {
    // Pinned primary axes and strengths belong to camera_profile_primaries::apply; packing
    // their resolved coefficients keeps the shader independent of sliders.
    const PRIMARY_AB: [[f32; 2]; 3] = [
        [0.872633, 0.488376],
        [-0.793304, 0.608826],
        [-0.103625, -0.994616],
    ];
    let hues = [cal.red_hue, cal.green_hue, cal.blue_hue];
    let saturations = [cal.red_sat, cal.green_sat, cal.blue_sat];
    let axes = std::array::from_fn(|index| {
        let phi = hues[index].clamp(-100.0, 100.0) / 100.0 * 0.12;
        [
            PRIMARY_AB[index][0],
            PRIMARY_AB[index][1],
            phi.cos() - 1.0,
            phi.sin(),
        ]
    });
    let values = [
        saturations[0].clamp(-100.0, 100.0) / 100.0 * 0.40,
        saturations[1].clamp(-100.0, 100.0) / 100.0 * 0.40,
        saturations[2].clamp(-100.0, 100.0) / 100.0 * 0.40,
        cal.shadow_tint.clamp(-100.0, 100.0) / 100.0 * 0.06,
    ];
    (axes, values, FLAG_CALIBRATION)
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let mut params = payload.params;
    params.header[0] = frame.width;
    params.header[1] = frame.height;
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
    baseline: CameraProfileBaseline,
) -> Result<CameraProfileTimings, String> {
    let mut timings = CameraProfileTimings::default();
    let payload = match resolve(baseline) {
        Resolution::Identity => return Ok(timings),
        Resolution::Gpu(payload) => *payload,
    };
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    apply_resident(ctx, &frame, payload)?;
    timings.submit = started.elapsed();
    let started = Instant::now();
    frame.download_into(ctx, image)?;
    timings.readback = started.elapsed();
    Ok(timings)
}
