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
// GPU goldens and CPU-to-GPU parity for the post-crop vignette and the
// post-develop look LUTs.
//
// Populations: a structured field with scene-linear extremes, and a danger
// population: vignette values around the smoothstep edges and the highlight
// knee; LUT inputs on the lattice nodes and one ULP either side, plus
// out-of-domain values that must saturate to the cube edge.

use std::sync::Arc;

use redlnx_common::{VignetteSettings, VignetteStyle};
use redlnx_render::PostLut;
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial::{post_lut_gpu, vignette_gpu};
use redlnx_render::operators::effect::vignette as vignette_cpu;
use redlnx_render::operators::lut3d::{Lut3D, LutEncoding, apply_3d_lut_weighted};
use redlnx_render::pipeline::LinearImage;

// Measured on RTX 4070 / Vulkan over every style, weight and population.
//
// Vignette: ULP-class math. Structured worst p99 2.4e-7 / max 4.8e-7; danger
// worst p99 1.2e-6 / max 2.7e-6, larger only because that plane carries
// scene-linear 8.0. Declared apart, at ~2.5-4x the measured worst, so one loose
// bound cannot hide a defect in the structured plane.
//
// Post-LUT: same lerp sequence as the CPU; the residual is the fma the shader
// compiler may fold, worst p99 6.0e-8 / max 1.2e-7. A lattice-index
// disagreement would show as a whole cell step on the on/off-node plane, which
// measures an exact zero at weight 1.0.
const VIGNETTE_STRUCTURED_TOL: (f32, f32) = (1e-6, 2e-6);
const VIGNETTE_DANGER_TOL: (f32, f32) = (3e-6, 8e-6);
const POST_LUT_TOL: (f32, f32) = (3e-7, 6e-7);

const VIGNETTE_GOLDEN: [[f32; 3]; 4] = [
    [0.004215042, 0.002107521, 0.056903068],
    [0.016407859, 0.0021133283, 0.04798368],
    [0.010904093, 0.14088652, 0.20770238],
    [1.6043911, 0.80219555, 0.026446007],
];
const POST_LUT_GOLDEN: [[f32; 3]; 4] = [
    [0.010000001, 0.00984375, 0.21605626],
    [0.05664128, 0.011664314, 0.1824898],
    [0.089726076, 0.4241682, 0.58441347],
    [1.0, 0.8234999, 0.025476564],
];

fn require_gpu() -> &'static GpuContext {
    context::try_init().expect("tail per-pixel parity requires a wgpu adapter")
}

fn image(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    LinearImage {
        width,
        height: pixels.len() as u32 / width,
        pixels,
    }
}

fn structured(width: usize, height: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let fy = y as f32 / (height - 1) as f32;
        for x in 0..width {
            let fx = x as f32 / (width - 1) as f32;
            pixels.push([
                0.02 + 1.8 * fx * fx,
                0.01 + 0.9 * fy,
                0.03 + 1.2 * (1.0 - fx) * (0.2 + 0.8 * fy),
            ]);
        }
    }
    image(pixels, width as u32)
}

/// Scene-linear extremes plus the values that sit on the highlight-protection
/// knee (luma exactly 0 and 1, and just past 1 where the clamp bites).
fn vignette_danger(width: usize, height: usize) -> LinearImage {
    let values = [
        [0.0, 0.0, 0.0],
        [1e-7, 2e-7, 4e-7],
        [0.18, 0.18, 0.18],
        [1.0, 1.0, 1.0],
        [1.000_001, 0.999_999, 1.0],
        [8.0, 0.01, 0.01],
        [0.01, 8.0, 0.01],
        [0.01, 0.01, 8.0],
        [-0.25, 0.5, 1.0],
        [1.0, -0.25, 0.5],
        [0.5, 1.0, -0.25],
        [0.8, 0.12, 0.06],
    ];
    image(
        (0..width * height)
            .map(|index| values[index % values.len()])
            .collect(),
        width as u32,
    )
}

/// Cube nodes are a non-separable, non-monotone function of the lattice
/// coordinate, so neither an interpolation-order mismatch nor an R/B swap can
/// cancel.
fn look_cube(size: usize) -> Arc<Lut3D> {
    let denominator = (size - 1) as f32;
    let mut data = Vec::with_capacity(size * size * size);
    for b in 0..size {
        let bv = b as f32 / denominator;
        for g in 0..size {
            let gv = g as f32 / denominator;
            for r in 0..size {
                let rv = r as f32 / denominator;
                data.push([
                    (rv * 0.85 + gv * 0.20 - bv * 0.05).clamp(0.0, 1.0),
                    (gv * 0.90 + bv * 0.15 * rv).clamp(0.0, 1.0),
                    (bv * 0.80 + 0.18 * (rv - gv) * (rv - gv)).clamp(0.0, 1.0),
                ]);
            }
        }
    }
    Arc::new(Lut3D::from_samples(size, [0.0; 3], [1.0; 3], data).expect("cube"))
}

/// Inputs pinned ON the lattice nodes and one ULP either side (the floor /
/// `size - 2` clamp danger zone), plus out-of-domain values on both ends.
fn lut_danger(size: usize, width: usize, height: usize) -> LinearImage {
    let last = (size - 1) as f32;
    let mut values = vec![
        [-0.5, 1.5, 0.5],
        [2.0, -1.0, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
    ];
    for node in 0..size {
        let exact = node as f32 / last;
        values.push([exact, exact, exact]);
        values.push([
            f32::from_bits(exact.to_bits().saturating_sub(1)),
            exact,
            (1.0 - exact).max(0.0),
        ]);
        values.push([
            f32::from_bits(exact.to_bits() + 1),
            (1.0 - exact).max(0.0),
            exact,
        ]);
    }
    image(
        (0..width * height)
            .map(|index| values[index % values.len()])
            .collect(),
        width as u32,
    )
}

fn diff_stats(left: &LinearImage, right: &LinearImage) -> (f32, f32) {
    let mut values: Vec<f32> = left
        .pixels
        .iter()
        .zip(&right.pixels)
        .flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs()))
        .collect();
    values.sort_by(|a, b| a.total_cmp(b));
    let max = *values.last().unwrap_or(&0.0);
    let p99 = values[((values.len() as f64 * 0.99) as usize).min(values.len() - 1)];
    (p99, max)
}

fn assert_parity(
    label: &str,
    input: &LinearImage,
    cpu: &LinearImage,
    gpu: &LinearImage,
    tolerance: (f32, f32),
) {
    let (_, moved) = diff_stats(input, cpu);
    let (p99, max) = diff_stats(cpu, gpu);
    println!("[gpu-tail] {label}: p99={p99:.6e} max={max:.6e}");
    assert!(moved > 0.0, "{label}: CPU reference did not move pixels");
    assert!(
        p99 <= tolerance.0 && max <= tolerance.1,
        "{label}: p99={p99:.6e} max={max:.6e}"
    );
}

/// A site golden captured from the GPU, judged at `harness::gpu_site_tolerance`.
fn assert_golden(label: &str, actual: &LinearImage, expected: &[[f32; 3]; 4]) {
    let sites = [0, 17, actual.pixels.len() / 2 + 9, actual.pixels.len() - 1];
    let measured = sites.map(|index| actual.pixels[index]);
    println!("[gpu-tail-golden] {label}: {measured:?}");
    for (site, (actual, expected)) in measured.into_iter().zip(expected).enumerate() {
        for channel in 0..3 {
            let delta = (actual[channel] - expected[channel]).abs();
            assert!(
                delta <= crate::harness::gpu_site_tolerance(expected[channel]),
                "{label} site {site} channel {channel}: delta={delta:.6e}"
            );
        }
    }
}

fn vignette(amount: f32, style: VignetteStyle, highlight_contrast: f32) -> VignetteSettings {
    VignetteSettings {
        enabled: true,
        amount,
        midpoint: 35.0,
        roundness: 60.0,
        feather: 45.0,
        style,
        highlight_priority: true,
        highlight_contrast,
    }
}

/// Both signs of the amount on every style, plus the highlight-contrast arm
/// (which only engages on a darkening vignette).
fn vignette_combos() -> [(&'static str, VignetteSettings); 6] {
    [
        (
            "darken/highlight",
            vignette(-90.0, VignetteStyle::HighlightPriority, 0.0),
        ),
        (
            "darken/highlight+hlc100",
            vignette(-90.0, VignetteStyle::HighlightPriority, 100.0),
        ),
        (
            "lighten/highlight",
            vignette(85.0, VignetteStyle::HighlightPriority, 100.0),
        ),
        (
            "darken/color",
            vignette(-100.0, VignetteStyle::ColorPriority, 40.0),
        ),
        (
            "lighten/color",
            vignette(100.0, VignetteStyle::ColorPriority, 0.0),
        ),
        (
            "darken/paint",
            vignette(-100.0, VignetteStyle::PaintOverlay, 0.0),
        ),
    ]
}

fn vignette_populations() -> [(&'static str, LinearImage, (f32, f32)); 2] {
    [
        ("structured", structured(96, 64), VIGNETTE_STRUCTURED_TOL),
        ("danger", vignette_danger(64, 32), VIGNETTE_DANGER_TOL),
    ]
}

#[test]
fn tail_vignette_gpu_golden() {
    let ctx = require_gpu();
    for ((population, input, _), golden) in vignette_populations().iter().zip(VIGNETTE_GPU_GOLDEN) {
        let mut values = Vec::new();
        for (label, settings) in vignette_combos() {
            let mut gpu = input.clone();
            vignette_gpu::apply_linear(ctx, &mut gpu, &settings).expect("gpu vignette");
            assert_ne!(
                gpu.pixels, input.pixels,
                "vignette/{label}/{population} moved nothing"
            );
            if *population == "structured" && label == "darken/highlight+hlc100" {
                assert_golden("vignette", &gpu, &VIGNETTE_GOLDEN);
            }
            values.extend(crate::harness::image_values(&gpu));
        }
        crate::harness::assert_gpu_golden(population, values, golden);
    }
}

const VIGNETTE_GPU_GOLDEN: [[f64; 2]; 2] = [
    [1.0743285986539075, 3.6155478016353504],
    [2.2296797668484754, 46.98105755892387],
];

#[test]
fn tail_vignette_cpu_parity() {
    let ctx = require_gpu();
    for (population, input, tolerance) in vignette_populations() {
        for (label, settings) in vignette_combos() {
            let mut cpu = input.clone();
            vignette_cpu::apply(&mut cpu, &settings);
            let mut gpu = input.clone();
            vignette_gpu::apply_linear(ctx, &mut gpu, &settings).expect("gpu vignette");
            assert_parity(
                &format!("vignette/{label}/{population}"),
                &input,
                &cpu,
                &gpu,
                tolerance,
            );
        }
    }
}

fn post_lut_cases() -> Vec<(String, LinearImage, Arc<Lut3D>, f32)> {
    let mut cases = Vec::new();
    for encoding in [LutEncoding::Linear, LutEncoding::Srgb] {
        let cube = Arc::new(Lut3D {
            encoding,
            ..(*look_cube(33)).clone()
        });
        for (population, input) in [
            ("structured", structured(96, 64)),
            ("danger", lut_danger(33, 64, 32)),
        ] {
            for weight in [1.0_f32, 0.35, 0.999] {
                let label = format!("post_lut/{encoding:?}/w{weight}/{population}");
                cases.push((label, input.clone(), cube.clone(), weight));
            }
        }
    }
    cases
}

fn post_lut_on_gpu(
    ctx: &GpuContext,
    input: &LinearImage,
    cube: &Arc<Lut3D>,
    weight: f32,
) -> LinearImage {
    let stack = [PostLut {
        lut: cube.clone(),
        weight,
    }];
    let mut gpu = input.clone();
    post_lut_gpu::apply_linear(ctx, &mut gpu, &stack).expect("gpu post lut");
    gpu
}

/// Imported grading cubes index sRGB-encoded values: the arm encodes and
/// decodes around the same lookup.
#[test]
fn tail_post_lut_gpu_golden() {
    let ctx = require_gpu();
    let mut values = Vec::new();
    for (label, input, cube, weight) in post_lut_cases() {
        let gpu = post_lut_on_gpu(ctx, &input, &cube, weight);
        if label == "post_lut/Linear/w1/structured" {
            assert_golden("post_lut", &gpu, &POST_LUT_GOLDEN);
        }
        values.extend(crate::harness::image_values(&gpu));
    }
    crate::harness::assert_gpu_golden("post_lut cases", values, POST_LUT_GPU_GOLDEN);
}

const POST_LUT_GPU_GOLDEN: [f64; 2] = [0.652289848718013, 0.413483124086335];

#[test]
fn tail_post_lut_cpu_parity() {
    let ctx = require_gpu();
    for (label, input, cube, weight) in post_lut_cases() {
        let mut cpu = input.clone();
        apply_3d_lut_weighted(&mut cpu, &cube, weight);
        let gpu = post_lut_on_gpu(ctx, &input, &cube, weight);
        assert_parity(&label, &input, &cpu, &gpu, POST_LUT_TOL);
    }
}
