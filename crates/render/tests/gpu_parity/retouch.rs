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

use std::time::Instant;

use redlnx_common::{
    BrushPoint, RetouchMode, RetouchPoint, RetouchSourceMode, RetouchSpot, RetouchStroke,
    TransformSettings,
};
use redlnx_render::{
    LinearImage,
    gpu::{context, spatial::retouch_gpu},
    operators::retouch as retouch_cpu,
};

fn fixture(width: u32, height: u32) -> LinearImage {
    LinearImage {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| {
                let x = (i % width) as f32;
                let y = (i / width) as f32;
                let checker = ((i % width / 5 + i / width / 7) % 2) as f32;
                [
                    0.03 + x / width as f32 * 0.8,
                    0.05 + y / height as f32 * 0.7,
                    0.1 + checker * 0.65,
                ]
            })
            .collect(),
    }
}

fn compare(cpu: &LinearImage, gpu: &LinearImage, label: &str, tolerance: f32) {
    let mut maximum = 0.0_f32;
    let mut changed = 0;
    for (a, b) in cpu.pixels.iter().zip(&gpu.pixels) {
        for channel in 0..3 {
            let error = (a[channel] - b[channel]).abs();
            maximum = maximum.max(error);
            changed += usize::from(error > tolerance);
        }
    }
    eprintln!("retouch parity {label}: max={maximum:.8} outliers={changed}");
    assert_eq!(changed, 0, "{label} max error {maximum}");
}

fn require_real_gpu() -> &'static context::GpuContext {
    let ctx = context::try_init().expect("retouch requires a real GPU");
    assert_ne!(ctx.adapter_info.device_type, wgpu::DeviceType::Cpu);
    eprintln!(
        "retouch adapter={} backend={}",
        ctx.adapter_name, ctx.backend
    );
    ctx
}

fn retouch_cases() -> Vec<(&'static str, Vec<RetouchSpot>)> {
    vec![
        (
            "clone-overlap-two-spots",
            vec![
                RetouchSpot {
                    id: "clone-a".into(),
                    center: RetouchPoint { x: 0.42, y: 0.45 },
                    source_point: RetouchPoint { x: 0.55, y: 0.48 },
                    radius: 0.16,
                    feather: 0.45,
                    opacity: 0.73,
                    mode: RetouchMode::Clone,
                    ..Default::default()
                },
                RetouchSpot {
                    id: "clone-b".into(),
                    center: RetouchPoint { x: 0.5, y: 0.5 },
                    source_point: RetouchPoint { x: 0.38, y: 0.44 },
                    radius: 0.11,
                    feather: 1.0,
                    mode: RetouchMode::Clone,
                    source_mode: RetouchSourceMode::Aligned,
                    ..Default::default()
                },
            ],
        ),
        (
            "heal-full-feather",
            vec![RetouchSpot {
                id: "heal".into(),
                center: RetouchPoint { x: 0.27, y: 0.53 },
                source_point: RetouchPoint { x: 0.73, y: 0.46 },
                radius: 0.18,
                feather: 1.0,
                opacity: 0.82,
                mode: RetouchMode::Heal,
                ..Default::default()
            }],
        ),
        (
            "perspective-skew",
            vec![RetouchSpot {
                id: "perspective".into(),
                center: RetouchPoint { x: 0.33, y: 0.52 },
                source_point: RetouchPoint { x: 0.7, y: 0.46 },
                radius: 0.2,
                feather: 0.35,
                mode: RetouchMode::Clone,
                source_mode: RetouchSourceMode::Perspective,
                source_quad: Some([
                    RetouchPoint { x: 0.55, y: 0.2 },
                    RetouchPoint { x: 0.9, y: 0.3 },
                    RetouchPoint { x: 0.82, y: 0.72 },
                    RetouchPoint { x: 0.5, y: 0.65 },
                ]),
                ..Default::default()
            }],
        ),
        (
            "clone-radius-half",
            vec![RetouchSpot {
                id: "max-radius".into(),
                center: RetouchPoint { x: 0.5, y: 0.5 },
                source_point: RetouchPoint { x: 0.25, y: 0.25 },
                radius: 0.5,
                feather: 0.5,
                opacity: 0.6,
                mode: RetouchMode::Clone,
                ..Default::default()
            }],
        ),
        (
            "heal-pressure-stroke",
            vec![RetouchSpot {
                id: "brush-heal".into(),
                center: RetouchPoint { x: 0.2, y: 0.3 },
                source_point: RetouchPoint { x: 0.68, y: 0.38 },
                radius: 0.09,
                feather: 0.72,
                opacity: 0.66,
                mode: RetouchMode::Heal,
                stroke: Some(RetouchStroke {
                    points: vec![
                        BrushPoint {
                            x: 0.2,
                            y: 0.3,
                            pressure: 0.2,
                            timestamp: 0,
                        },
                        BrushPoint {
                            x: 0.42,
                            y: 0.55,
                            pressure: 0.65,
                            timestamp: 18,
                        },
                        BrushPoint {
                            x: 0.7,
                            y: 0.64,
                            pressure: 1.0,
                            timestamp: 35,
                        },
                    ],
                    flow: 58.0,
                }),
                ..Default::default()
            }],
        ),
        (
            "heal-radius-half",
            vec![RetouchSpot {
                id: "max-radius-heal".into(),
                center: RetouchPoint { x: 0.48, y: 0.5 },
                source_point: RetouchPoint { x: 0.22, y: 0.46 },
                radius: 0.5,
                feather: 1.0,
                mode: RetouchMode::Heal,
                ..Default::default()
            }],
        ),
        (
            "red-eye-in-place",
            vec![RetouchSpot {
                id: "red-eye".into(),
                center: RetouchPoint { x: 0.85, y: 0.15 },
                // Stale source data must not move the in-place correction.
                source_point: RetouchPoint { x: 0.2, y: 0.8 },
                radius: 0.2,
                feather: 0.25,
                opacity: 0.9,
                mode: RetouchMode::RedEye,
                source_mode: RetouchSourceMode::Perspective,
                ..Default::default()
            }],
        ),
        (
            "stroke-zero-density",
            vec![RetouchSpot {
                center: RetouchPoint { x: 0.3, y: 0.4 },
                source_point: RetouchPoint { x: 0.7, y: 0.4 },
                radius: 0.12,
                opacity: 0.0,
                mode: RetouchMode::Clone,
                stroke: Some(RetouchStroke {
                    points: vec![BrushPoint {
                        x: 0.3,
                        y: 0.4,
                        pressure: 1.0,
                        timestamp: 0,
                    }],
                    flow: 100.0,
                }),
                ..Default::default()
            }],
        ),
        (
            "stroke-zero-flow",
            vec![RetouchSpot {
                center: RetouchPoint { x: 0.3, y: 0.4 },
                source_point: RetouchPoint { x: 0.7, y: 0.4 },
                radius: 0.12,
                mode: RetouchMode::Clone,
                stroke: Some(RetouchStroke {
                    points: vec![BrushPoint {
                        x: 0.3,
                        y: 0.4,
                        pressure: 1.0,
                        timestamp: 0,
                    }],
                    flow: 0.0,
                }),
                ..Default::default()
            }],
        ),
    ]
}

/// The identities and corrections every case must show, checked on the arm
/// that produced the frame.
fn assert_case_contract(label: &str, input: &LinearImage, output: &LinearImage) {
    if label.starts_with("red-eye") {
        assert_ne!(
            output.pixels, input.pixels,
            "{label} must correct red pixels"
        );
    }
    if label.contains("zero-") {
        assert_eq!(
            output.pixels, input.pixels,
            "{label} must be an exact identity"
        );
    }
}

#[test]
fn clone_heal_perspective_overlap_and_max_radius_gpu_golden() {
    let ctx = require_real_gpu();
    let input = fixture(128, 96);
    let mut values = Vec::new();
    for (label, spots) in retouch_cases() {
        let mut gpu = input.clone();
        retouch_gpu::apply_linear(ctx, &mut gpu, &spots, &TransformSettings::default()).unwrap();
        assert_case_contract(label, &input, &gpu);
        values.extend(super::harness::image_values(&gpu));
    }
    super::harness::assert_gpu_golden("retouch cases", values, RETOUCH_GPU_GOLDEN);
}

const RETOUCH_GPU_GOLDEN: [f64; 2] = [0.6161873776013818, 0.3512047003904134];

#[test]
fn clone_heal_perspective_overlap_and_max_radius_cpu_parity() {
    let ctx = require_real_gpu();
    for (label, spots) in retouch_cases() {
        let input = fixture(128, 96);
        let mut cpu = input.clone();
        let mut gpu = cpu.clone();
        let cpu_started = Instant::now();
        retouch_cpu::apply(&mut cpu, &spots, &TransformSettings::default());
        let cpu_elapsed = cpu_started.elapsed();
        let gpu_started = Instant::now();
        retouch_gpu::apply_linear(ctx, &mut gpu, &spots, &TransformSettings::default()).unwrap();
        let gpu_elapsed = gpu_started.elapsed();
        eprintln!("retouch timing {label}: cpu={cpu_elapsed:?} gpu={gpu_elapsed:?}");
        compare(&cpu, &gpu, label, 3.0e-5);
        assert_case_contract(label, &input, &cpu);
    }
}
