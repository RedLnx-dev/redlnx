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
// Geometry is the first GPU stage that changes the frame's shape, so these
// canaries pin pixels and dimensions: parity alone would pass a crop or
// orientation both arms get wrong. The device arm is judged on absolute pixels
// and GPU goldens; `_cpu_parity` tests hold it to the CPU math.

use redlnx_common::{DevelopSettings, TransformSettings};
use redlnx_render::gpu::spatial::chain::{
    self, ChainOpKind, GeometryCtx, PlannedChains, ResidentLifetime,
};
use redlnx_render::gpu::spatial::{orientation_gpu, transform_gpu};
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::geometry::transform as transform_cpu;
use redlnx_render::operators::orientation as orientation_cpu;
use redlnx_render::pipeline::LinearImage;

use super::harness;

const TRANSFORM_TOL_P99: f32 = 8.0e-6;
const TRANSFORM_TOL_MAX: f32 = 3.0e-5;
const TRANSFORM_DANGER_TOL_P99: f32 = 1.0e-4;
const TRANSFORM_DANGER_TOL_MAX: f32 = 2.0e-4;
// A crop samples integer coordinates, so the 4070 matches the CPU bit for bit
// (bound 0). RADV lands one ulp short of the integer and mixes in a sliver of
// the neighbour: 2.980232e-7 here, 2.5 ulp at the population's peak of 2. The
// bound is that plus half an ulp; an off-by-one origin or swapped edge moves
// pixels by the local gradient, four orders of magnitude more.
const NARROW_CROP_TOL_RADV: f32 = 3.5 * f32::EPSILON;

fn structured(width: u32, height: u32) -> LinearImage {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let xf = x as f32 / width.saturating_sub(1).max(1) as f32;
            let yf = y as f32 / height.saturating_sub(1).max(1) as f32;
            let edge = if x >= width / 2 { 1.25 } else { -0.125 };
            pixels.push([
                edge + xf * 0.75,
                yf * 1.6 + (x as f32 * 0.37).sin() * 0.08,
                (xf * 11.0).sin() * (yf * 7.0).cos() + 0.5,
            ]);
        }
    }
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn danger(width: u32, height: u32) -> LinearImage {
    const VALUES: [f32; 10] = [
        -8.0,
        -1.0e-7,
        0.0,
        f32::from_bits(1),
        0.499_999_97,
        0.5,
        1.0,
        1.000_001,
        8.0,
        -0.25,
    ];
    let pixels = (0..width * height)
        .map(|i| {
            [
                VALUES[i as usize % VALUES.len()],
                VALUES[(i as usize * 3 + 1) % VALUES.len()],
                VALUES[(i as usize * 7 + 2) % VALUES.len()],
            ]
        })
        .collect();
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn preview_geometry(exif_orientation: Option<u16>, width: u32, height: u32) -> GeometryCtx {
    GeometryCtx {
        exif_orientation,
        width,
        height,
        native: None,
    }
}

fn assert_pixels(label: &str, cpu: &LinearImage, gpu: &LinearImage, p99_tol: f32, max_tol: f32) {
    let (p99, max) = harness::diff_stats(cpu, gpu);
    println!(
        "[gpu-geometry] {label}: {}x{} p99={p99:.3e} max={max:.3e} (tol {p99_tol:.1e}/{max_tol:.1e})",
        gpu.width, gpu.height
    );
    assert!(
        p99 <= p99_tol && max <= max_tol,
        "{label}: geometry parity out of tolerance: p99={p99:.3e}, max={max:.3e}"
    );
}

fn orientation_source() -> (LinearImage, Vec<[f32; 3]>) {
    let source = LinearImage {
        width: 3,
        height: 2,
        pixels: (0..6)
            .map(|v| [v as f32, v as f32 + 10.0, v as f32 + 20.0])
            .collect(),
    };
    let expected = vec![
        [3.0, 13.0, 23.0],
        [0.0, 10.0, 20.0],
        [4.0, 14.0, 24.0],
        [1.0, 11.0, 21.0],
        [5.0, 15.0, 25.0],
        [2.0, 12.0, 22.0],
    ];
    (source, expected)
}

#[test]
fn orientation_90_swaps_dimensions_and_matches_absolute_golden() {
    let ctx = harness::require_gpu();
    let (mut gpu, expected) = orientation_source();
    orientation_gpu::apply_linear(ctx, &mut gpu, 6).expect("orientation GPU");
    assert_eq!((gpu.width, gpu.height), (2, 3));
    assert_eq!(gpu.pixels, expected);

    // Every EXIF tag on a structured plane: the digest weighs each sample by
    // its position, so a wrong flip or transpose moves it.
    let mut values = Vec::new();
    for tag in 2..=8 {
        let mut gpu = structured(17, 11);
        orientation_gpu::apply_linear(ctx, &mut gpu, tag).expect("orientation GPU matrix");
        let expected_dimensions = if matches!(tag, 5..=8) {
            (11, 17)
        } else {
            (17, 11)
        };
        assert_eq!((gpu.width, gpu.height), expected_dimensions, "EXIF {tag}");
        values.extend(harness::image_values(&gpu));
    }
    harness::assert_gpu_golden("orientation 2..=8", values, ORIENTATION_GPU_GOLDEN);
}

const ORIENTATION_GPU_GOLDEN: [f64; 2] = [1.13805654819087, 1.5817538604448964];

#[test]
fn orientation_cpu_parity() {
    let ctx = harness::require_gpu();
    let (mut cpu, expected) = orientation_source();
    orientation_cpu::apply(&mut cpu, 6);
    assert_eq!((cpu.width, cpu.height), (2, 3));
    assert_eq!(cpu.pixels, expected);

    for tag in 2..=8 {
        let input = structured(17, 11);
        let mut cpu = input.clone();
        orientation_cpu::apply(&mut cpu, tag);
        let mut gpu = input;
        orientation_gpu::apply_linear(ctx, &mut gpu, tag).expect("orientation GPU matrix");
        assert_pixels(&format!("orientation-{tag}"), &cpu, &gpu, 0.0, 0.0);
    }
}

fn warp_settings() -> TransformSettings {
    let mut warp = TransformSettings {
        rotation: 9.25,
        flip_horizontal: true,
        ..TransformSettings::default()
    };
    warp.perspective.vertical = 17.0;
    warp.perspective.horizontal = -11.0;
    warp.perspective.aspect = 6.0;
    warp
}

fn narrow_crop_settings() -> TransformSettings {
    let mut narrow = TransformSettings::default();
    narrow.crop.enabled = true;
    narrow.crop.left = 0.492;
    narrow.crop.right = 0.523;
    narrow.crop.top = 0.143;
    narrow.crop.bottom = 0.857;
    narrow
}

fn transform_on_gpu(input: &LinearImage, settings: &TransformSettings) -> LinearImage {
    let mut gpu = input.clone();
    transform_gpu::apply_linear(
        harness::require_gpu(),
        &mut gpu,
        settings,
        DetailScale::NATIVE,
        None,
    )
    .expect("transform GPU");
    gpu
}

#[test]
fn transform_warp_and_narrow_crop_gpu_golden() {
    let warp = warp_settings();
    for ((label, input), golden) in [
        ("warp-structured", structured(113, 79)),
        ("warp-danger", danger(97, 71)),
    ]
    .iter()
    .zip(WARP_GPU_GOLDEN)
    {
        let gpu = transform_on_gpu(input, &warp);
        harness::assert_gpu_golden(label, harness::image_values(&gpu), golden);
    }
    let gpu = transform_on_gpu(&structured(127, 71), &narrow_crop_settings());
    assert!(gpu.width <= 4, "crop is no longer narrow: {} px", gpu.width);
    harness::assert_gpu_golden(
        "narrow-crop",
        harness::image_values(&gpu),
        NARROW_CROP_GPU_GOLDEN,
    );
}

const WARP_GPU_GOLDEN: [[f64; 2]; 2] = [
    [1.0455705445310075, 1.3119563845666682],
    [0.4004062619659664, 16.5621072437402],
];
const NARROW_CROP_GPU_GOLDEN: [f64; 2] = [1.3064134041452748, 1.5921906309916587];

#[test]
fn transform_warp_and_narrow_crop_cpu_parity() {
    let ctx = harness::require_gpu();
    let warp = warp_settings();
    for (label, input, p99_tol, max_tol) in [
        (
            "warp-structured",
            structured(113, 79),
            TRANSFORM_TOL_P99,
            TRANSFORM_TOL_MAX,
        ),
        (
            "warp-danger",
            danger(97, 71),
            TRANSFORM_DANGER_TOL_P99,
            TRANSFORM_DANGER_TOL_MAX,
        ),
    ] {
        let mut cpu = input.clone();
        transform_cpu::apply_scaled(&mut cpu, &warp, DetailScale::NATIVE);
        let gpu = transform_on_gpu(&input, &warp);
        assert_pixels(label, &cpu, &gpu, p99_tol, max_tol);
    }

    let narrow = narrow_crop_settings();
    let input = structured(127, 71);
    let mut cpu = input.clone();
    transform_cpu::apply_scaled(&mut cpu, &narrow, DetailScale::NATIVE);
    assert!(cpu.width <= 4, "crop is no longer narrow: {} px", cpu.width);
    let gpu = transform_on_gpu(&input, &narrow);
    let tol = harness::adapter_floor(ctx, 0.0, NARROW_CROP_TOL_RADV);
    assert_pixels("narrow-crop", &cpu, &gpu, tol, tol);
}

#[test]
fn geometry_transition_cancel_and_failure_keep_the_input_frame_atomic() {
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    adj.transform.crop.enabled = true;
    adj.transform.crop.left = 0.2;
    adj.transform.crop.right = 0.8;
    adj.transform.crop.top = 0.1;
    adj.transform.crop.bottom = 0.9;
    let (runs, breaks) =
        chain::plan_middle_tail_with_geometry(&adj, 1.0, preview_geometry(None, 127, 71))
            .into_parts();
    assert!(breaks.is_empty());
    let run = runs.into_iter().next().expect("transform run");

    let original = structured(127, 71);
    let mut cancelled = original.clone();
    let mut chains = PlannedChains::new(vec![run.clone()], ResidentLifetime::Caller);
    assert_eq!(
        chains.advance_cancellable(ChainOpKind::Transform, &mut cancelled, &|| true),
        None
    );
    assert_eq!((cancelled.width, cancelled.height), (127, 71));
    assert_eq!(cancelled.pixels, original.pixels);

    let ctx = harness::require_gpu();
    let mismatched = structured(129, 73);
    let mut failed = mismatched.clone();
    let error = chain::execute_run(ctx, &mut failed, &run).expect_err("dimension mismatch");
    assert!(error.contains("source geometry changed after planning"));
    assert_eq!((failed.width, failed.height), (129, 73));
    assert_eq!(failed.pixels, mismatched.pixels);
}
