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
// GPU goldens and CPU<->GPU parity for the whole display tail with the output
// profile in it: Output Transform, curve stack, look LUTs and compatibility
// remap as one resident run, against the host composition of the fallback.
//
// `cam_odt_output_gamut` covers the Output Transform alone; this covers the
// wiring (planner keeping sRGB while the fallback takes the requested limit, a
// remap on one arm only). The matrix crosses profile, curve stack and look
// state, and reads the target from the pipeline's own resolver.

use redlnx_common::ToneCurveSettings;
use redlnx_render::PostLut;
use redlnx_render::color::OutputProfile;
use redlnx_render::display_domain::{DisplayLinearDomain, DisplayTailTarget};
use redlnx_render::gpu::spatial::chain;
use redlnx_render::gpu::spatial::tone_log_gpu;
use redlnx_render::operators::colour::camera_profile_presets::CameraProfileBaseline;
use redlnx_render::operators::colour::chroma_lever::{ChromaScaleParams, TonalZoneTable};
use redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve;
use redlnx_render::operators::colour::tone_curve_unified::ToneCurveParams;
use redlnx_render::operators::curve::display_curve_tables;
use redlnx_render::operators::lut3d::{Lut3D, apply_3d_lut_weighted};
use redlnx_render::operators::{colour::cam_odt, curve};
use redlnx_render::pipeline::{LinearImage, remap_srgb_to_output};
use std::sync::Arc;

use super::{cam_odt_structured, harness};

const PROFILES: [OutputProfile; 4] = [
    OutputProfile::Srgb,
    OutputProfile::AdobeRgb,
    OutputProfile::DisplayP3,
    OutputProfile::Rec2020,
];

/// Measured on RTX 4070 / Vulkan over all 24 cells: worst p99 2.44e-6, max
/// 6.20e-6 (sRGB/Standard/no-look, where the arms interpolate the tone and curve
/// LUTs differently). Bounds ~4x that; an unmeasured driver fails by design.
const TAIL_TOL_P99: f32 = 1e-5;
const TAIL_TOL_MAX: f32 = 2.5e-5;

const NEUTRAL_CHROMA: ChromaScaleParams = ChromaScaleParams {
    chroma_contrast: 0.0,
    exposure_ev: 0.0,
    zones: TonalZoneTable::EMPTY,
};

fn look_cube() -> Arc<Lut3D> {
    let mut lut = Lut3D::identity(17);
    for (i, e) in lut.data.iter_mut().enumerate() {
        let t = i as f32 / (17.0 * 17.0 * 17.0 - 1.0);
        e[0] = (e[0] * 0.9 + 0.05 * t).clamp(0.0, 1.0);
        e[1] = (e[1] * 1.05).min(1.0);
        e[2] = (e[2] * 0.95 + 0.02).clamp(0.0, 1.0);
    }
    Arc::new(lut)
}

/// The three look states the tail distinguishes: absent, present-but-inert, and
/// engaged (which pins the whole tail to sRGB).
fn look_states() -> Vec<(&'static str, Vec<PostLut>)> {
    let cube = look_cube();
    vec![
        ("none", Vec::new()),
        (
            "zero",
            vec![PostLut {
                lut: cube.clone(),
                weight: 0.0,
            }],
        ),
        (
            "engaged",
            vec![PostLut {
                lut: cube,
                weight: 1.0,
            }],
        ),
    ]
}

fn curve_states() -> Vec<(&'static str, CameraProfileBaseline, ToneCurveSettings)> {
    let mut shaped = ToneCurveSettings::default();
    shaped.parametric.highlights = 30.0;
    shaped.parametric.shadows = -25.0;
    let mut rgb = ToneCurveSettings::default();
    rgb.rgb_curves.red[1].output = 0.62;
    rgb.rgb_curves.blue[1].output = 0.44;
    vec![
        (
            "identity",
            CameraProfileBaseline::Neutral,
            ToneCurveSettings::default(),
        ),
        ("standard", CameraProfileBaseline::Standard, shaped),
        (
            "native",
            CameraProfileBaseline::Standard,
            ToneCurveSettings::default(),
        ),
        ("rgb", CameraProfileBaseline::Neutral, rgb),
        (
            "local",
            CameraProfileBaseline::Neutral,
            ToneCurveSettings::default(),
        ),
    ]
}

/// The host composition the atomic fallback runs: the same operators, in the
/// same order, taken from the same resolver.
fn cpu_tail(
    input: &LinearImage,
    target: DisplayTailTarget,
    requested: OutputProfile,
    tone: &UnifiedToneCurve,
    (baseline, settings): (CameraProfileBaseline, &ToneCurveSettings),
    looks: &[PostLut],
    local: Option<&curve::local::Stack>,
) -> LinearImage {
    let mut image = input.clone();
    cam_odt::process_cam_odt_unified_linear_for_profile(
        &mut image.pixels,
        image.width as usize,
        tone,
        None,
        target.odt,
    );
    curve::apply_display_curves(
        &mut image,
        baseline,
        settings,
        target.odt,
        local,
        &mut Vec::new(),
    );
    for look in looks {
        apply_3d_lut_weighted(&mut image, &look.lut, look.weight);
    }
    if target.domain == DisplayLinearDomain::SrgbCompatibility {
        remap_srgb_to_output(&mut image, requested);
    }
    image
}

/// Every cell (4 profiles x 5 curve stacks x 3 look states) as a resident run.
/// `visit` gets profile, cell label, device output and, on demand, the host
/// composition of the same cell.
fn display_tail_cells(
    mut visit: impl FnMut(OutputProfile, &str, &LinearImage, &dyn Fn() -> LinearImage),
) {
    let ctx = harness::require_gpu();
    let input = cam_odt_structured(96, 64);
    let local_settings = redlnx_common::MaskAdjustments {
        curves: Some(redlnx_common::LocalCurvePayload {
            red: vec!["0, 0".into(), "128, 180".into(), "255, 255".into()],
            ..Default::default()
        }),
        curve_refine_saturation: 50.0,
        ..Default::default()
    };
    let capture = curve::local::Capture::new(
        &[redlnx_common::Mask::Radial(redlnx_common::RadialMask {
            adjustments: local_settings.clone(),
            ..Default::default()
        })],
        input.width,
        input.height,
        None,
    );
    capture.push(
        &local_settings,
        (0..input.pixels.len())
            .map(|i| (i % input.width as usize) as f32 / (input.width - 1) as f32)
            .collect(),
    );
    let local_stack = capture.snapshot().unwrap();
    let tone = UnifiedToneCurve::build(
        &ToneCurveParams {
            exposure_ev: 0.65,
            contrast: 0.4,
            ..ToneCurveParams::NEUTRAL
        },
        true,
    );

    for profile in PROFILES {
        for (curve_name, baseline, settings) in curve_states() {
            for (look_name, looks) in look_states() {
                let target = DisplayTailTarget::resolve(profile, &looks);
                let tables = display_curve_tables(baseline, &settings);
                let local = (curve_name == "local").then_some(&local_stack);
                let run = chain::plan_display_tail(
                    tone_log_gpu::ToneLogParams {
                        highlights: 0.0,
                        shadows: 0.0,
                        whites: 0.0,
                        blacks: 0.0,
                        exposure_ev: 0.65,
                    },
                    &tone,
                    NEUTRAL_CHROMA,
                    &tables,
                    &looks,
                    target.odt,
                    local,
                );
                let mut gpu = input.clone();
                chain::execute_run(ctx, &mut gpu, &run).expect("display tail run");
                if target.domain == DisplayLinearDomain::SrgbCompatibility {
                    remap_srgb_to_output(&mut gpu, profile);
                }
                let label = format!("{}/{curve_name}/look={look_name}", profile.token());
                let cpu = || {
                    cpu_tail(
                        &input,
                        target,
                        profile,
                        &tone,
                        (baseline, &settings),
                        &looks,
                        local,
                    )
                };
                visit(profile, &label, &gpu, &cpu);
            }
        }
    }
}

/// One GPU golden per profile, over its 15 cells.
#[test]
fn display_tail_across_profiles_curves_and_looks_gpu_golden() {
    let mut values: Vec<Vec<f32>> = vec![Vec::new(); PROFILES.len()];
    display_tail_cells(|profile, _, gpu, _| {
        let slot = PROFILES
            .iter()
            .position(|p| *p == profile)
            .expect("listed profile");
        values[slot].extend(harness::image_values(gpu));
    });
    for ((profile, values), golden) in PROFILES.iter().zip(values).zip(DISPLAY_TAIL_GPU_GOLDEN) {
        harness::assert_gpu_golden(profile.token(), values, golden);
    }
}

const DISPLAY_TAIL_GPU_GOLDEN: [[f64; 2]; 4] = [
    [1.0548746621019607, 0.9055334123364434],
    [1.0741733384956509, 0.9041247848020145],
    [1.0663752793875378, 0.8982010745205061],
    [1.0768175602431203, 0.8953183857546726],
];

/// All cells in one gate, so the adapter initialises once.
#[test]
fn display_tail_across_profiles_curves_and_looks_cpu_parity() {
    let mut worst = (0.0_f32, 0.0_f32, String::new());
    let mut cells = 0_usize;
    display_tail_cells(|_, label, gpu, cpu| {
        let (p99, max) = harness::diff_stats(&cpu(), gpu);
        if max > worst.1 {
            worst = (p99, max, label.to_owned());
        }
        cells += 1;
        assert!(
            p99 <= TAIL_TOL_P99 && max <= TAIL_TOL_MAX,
            "[gpu-display-tail] {label}: p99={p99:.3e} (tol {TAIL_TOL_P99:.1e}), \
             max={max:.3e} (tol {TAIL_TOL_MAX:.1e})"
        );
    });
    println!(
        "[gpu-display-tail] {cells} cells: worst p99={:.3e} max={:.3e} ({})",
        worst.0, worst.1, worst.2
    );
}
