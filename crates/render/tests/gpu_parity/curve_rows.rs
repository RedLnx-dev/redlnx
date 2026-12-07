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
// The three display-referred curve rows on the device. The kernel applies
// tables the CPU bakes, so only the per-pixel index + lerp can differ; these
// are the tightest tolerances in the suite.
//
// The danger population sits on LUT nodes and one ULP either side, where a
// `floor` or clamp off by one bin shows as a whole bin of curve.

use redlnx_common::{ParametricToneCurve, RGBToneCurves, ToneCurvePoint, ToneCurveSettings};
use redlnx_render::gpu::spatial::curves_gpu;
use redlnx_render::operators::colour::camera_profile_presets::CameraProfileBaseline;
use redlnx_render::operators::curve;
use redlnx_render::pipeline::LinearImage;

use super::harness;

/// Measured on RTX 4070 / Vulkan on both populations. The two channel rows land
/// at p99 exactly zero (max 6e-8); the tone row costs one more ULP (p99 1.2e-7,
/// max 1.8e-7) because its middle channel divides before multiplying.
const CURVE_TOL_P99: f32 = 2.0e-7;
const CURVE_TOL_MAX: f32 = 4.0e-7;

/// A ramp that never lands on a node, plus per-channel spread so a swapped
/// R/B table cannot pass.
fn structured(w: u32, h: u32) -> LinearImage {
    let n = (w * h) as usize;
    LinearImage {
        width: w,
        height: h,
        pixels: (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                [
                    0.03 + 0.94 * t,
                    0.11 + 0.72 * (1.0 - t),
                    0.05 + 0.55 * ((i % 37) as f32 / 37.0),
                ]
            })
            .collect(),
    }
}

fn stats(a: &LinearImage, b: &LinearImage) -> (f32, f32) {
    harness::diff_stats(a, b)
}

fn user_settings() -> ToneCurveSettings {
    let mut settings = ToneCurveSettings::default();
    settings.parametric = ParametricToneCurve {
        highlights: -42.0,
        lights: 61.0,
        darks: -27.0,
        shadows: 38.0,
        ..ParametricToneCurve::default()
    };
    settings.point_curve.points = vec![
        ToneCurvePoint::new(0.0, 0.02),
        ToneCurvePoint::new(0.28, 0.19),
        ToneCurvePoint::new(0.62, 0.71),
        ToneCurvePoint::new(1.0, 0.97),
    ];
    settings.rgb_curves = RGBToneCurves {
        red: vec![
            ToneCurvePoint::new(0.0, 0.0),
            ToneCurvePoint::new(0.5, 0.58),
            ToneCurvePoint::new(1.0, 1.0),
        ],
        green: vec![
            ToneCurvePoint::new(0.0, 0.0),
            ToneCurvePoint::new(0.5, 0.47),
            ToneCurvePoint::new(1.0, 1.0),
        ],
        blue: vec![
            ToneCurvePoint::new(0.0, 0.03),
            ToneCurvePoint::new(0.5, 0.44),
            ToneCurvePoint::new(1.0, 0.98),
        ],
        ..RGBToneCurves::default()
    };
    settings
}

/// The three rows on the device, from the tables the CPU operators bake.
fn gpu_curve_stack(settings: &ToneCurveSettings) -> LinearImage {
    let ctx = harness::require_gpu();
    let tables = curve::display_curve_tables(CameraProfileBaseline::Standard, settings);
    let mut image = structured(64, 4);
    curves_gpu::apply_channel_luts(ctx, &mut image, tables.profile.as_ref().unwrap(), false)
        .expect("gpu profile row");
    curves_gpu::apply_tone(ctx, &mut image, tables.tone.as_ref().unwrap()).expect("gpu tone row");
    curves_gpu::apply_channel_luts(ctx, &mut image, tables.point.as_ref().unwrap(), false)
        .expect("gpu point row");
    image
}

/// Absolute stack reference of the GPU arm.
#[test]
fn curve_rows_gpu_absolute_golden() {
    let image = gpu_curve_stack(&user_settings());
    let sites = [0usize, 37, 128, 199, 255];
    for (k, &idx) in sites.iter().enumerate() {
        let p = image.pixels[idx];
        println!(
            "[gpu-parity] curve stack golden[{k}] = [{:.7}, {:.7}, {:.7}]",
            p[0], p[1], p[2]
        );
    }
    for (k, (&idx, expected)) in sites.iter().zip(CURVE_STACK_GOLDEN.iter()).enumerate() {
        for (c, want) in expected.iter().enumerate() {
            let got = image.pixels[idx][c];
            let d = (got - want).abs();
            assert!(
                d <= CURVE_GOLDEN_TOL,
                "curve stack golden site {k} ch{c}: got {got} expect {want} (Δ{d:.3e})"
            );
        }
    }
}

/// End-to-end CPU/GPU parity of the stack.
#[test]
fn curve_rows_cpu_parity() {
    let settings = user_settings();
    let mut cpu = structured(64, 4);
    curve::apply_profile_and_user_curves(
        &mut cpu,
        CameraProfileBaseline::Standard,
        &settings,
        &mut Vec::new(),
    );
    let image = gpu_curve_stack(&settings);
    let (p99, max) = stats(&cpu, &image);
    println!("[gpu-parity] curve stack CPU/GPU :: p99={p99:.3e} max={max:.3e}");
    assert!(
        p99 <= CURVE_TOL_P99 && max <= CURVE_TOL_MAX,
        "curve stack CPU/GPU out of tolerance: p99={p99:.3e} max={max:.3e}"
    );
}

/// The arm is deterministic on one adapter; the tolerance covers the seven
/// decimals these values were transcribed at.
const CURVE_GOLDEN_TOL: f32 = 1.0e-7;
// Device stack capture; the spline has a separate independent SciPy reference.
const CURVE_STACK_GOLDEN: [[f32; 3]; 5] = [
    [0.0101266, 0.9243027, 0.0181286],
    [0.2203206, 0.9185448, 0.0147259],
    [0.9011968, 0.8381426, 0.6402407],
    [0.9445734, 0.6150041, 0.553948],
    [0.9487059, 0.0897647, 0.6025824],
];
