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
// CPU-to-GPU parity and absolute goldens for soften, bloom, and halation.
// Structured, numeric-danger, and specular populations exercise both exact
// and box-approximated Gaussian branches plus halation's edge-weighted source.

use redlnx_common::{BloomSettings, DevelopSettings, HalationSettings, SoftenSettings};
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial::chain::{
    self, ChainOpKind, GeometryCtx, PlannedChains, ResidentLifetime,
};
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::effect::soften as soften_cpu;
use redlnx_render::operators::effect::{bloom as bloom_cpu, halation as halation_cpu};
use redlnx_render::pipeline::LinearImage;

const COMPOSED_TOL: (f32, f32) = (2.0e-6, 1.0e-5);
fn require_gpu() -> &'static GpuContext {
    context::try_init().expect("glow parity requires a wgpu adapter")
}

fn image(pixels: Vec<[f32; 3]>, width: usize) -> LinearImage {
    LinearImage {
        width: width as u32,
        height: (pixels.len() / width) as u32,
        pixels,
    }
}

fn specular(width: usize, height: usize) -> LinearImage {
    let spots = [
        (width / 4, height / 3, 9.0_f32, 5usize),
        (width * 3 / 5, height / 2, 4.5_f32, 11usize),
        (width * 4 / 5, height * 3 / 4, 14.0_f32, 2usize),
    ];
    image(
        (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                let base = 0.025 + 0.18 * x as f32 / (width - 1) as f32;
                let mut px = [base * 1.15, base, base * 0.72];
                for &(sx, sy, peak, radius) in &spots {
                    let dx = x.abs_diff(sx);
                    let dy = y.abs_diff(sy);
                    if dx * dx + dy * dy <= radius * radius {
                        px = [peak, peak * 0.92, peak * 0.78];
                    }
                }
                px
            })
            .collect(),
        width,
    )
}

fn soften_settings() -> SoftenSettings {
    SoftenSettings {
        enabled: true,
        size: 100.0,
        saturation: 37.0,
        brightness: 1.2,
        mix: 73.0,
    }
}

fn bloom_settings() -> BloomSettings {
    BloomSettings {
        enabled: true,
        size: 82.0,
        threshold: 55.0,
        strength: 87.0,
    }
}

fn halation_settings() -> HalationSettings {
    HalationSettings {
        enabled: true,
        size: 82.0,
        threshold: 55.0,
        strength: 87.0,
        warmth: 76.0,
    }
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

fn assert_parity(label: &str, cpu: &LinearImage, gpu: &LinearImage, tolerance: (f32, f32)) {
    let (p99, max) = diff_stats(cpu, gpu);
    println!("[gpu-glow] {label}: p99={p99:.6e} max={max:.6e}");
    assert!(
        p99 <= tolerance.0 && max <= tolerance.1,
        "{label}: p99={p99:.6e} max={max:.6e}"
    );
}

fn glow_adjustments() -> DevelopSettings {
    let mut adjustments = DevelopSettings::default();
    adjustments.sharpening.amount = 0;
    adjustments.soften = soften_settings();
    adjustments.bloom = bloom_settings();
    adjustments.halation = halation_settings();
    adjustments
}

/// The planner puts soften, bloom and halation in one run, in pipeline order,
/// and the resident run executes them on the device.
fn composed_glow_gpu(adjustments: &DevelopSettings) -> LinearImage {
    require_gpu();
    let (runs, breaks) = chain::plan_middle_tail_with_geometry(
        adjustments,
        1.0,
        GeometryCtx {
            exif_orientation: None,
            width: 64,
            height: 48,
            native: None,
        },
    )
    .into_parts();
    assert!(breaks.is_empty());
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].kinds(),
        vec![
            ChainOpKind::Soften,
            ChainOpKind::Bloom,
            ChainOpKind::Halation
        ]
    );

    let mut gpu = specular(257, 193);
    let mut chains = PlannedChains::new(runs, ResidentLifetime::Run);
    assert!(chains.advance(ChainOpKind::Soften, &mut gpu));
    assert!(chains.done(ChainOpKind::Bloom));
    assert!(chains.done(ChainOpKind::Halation));
    gpu
}

#[test]
fn glow_planner_and_resident_composition_preserve_pipeline_order() {
    let gpu = composed_glow_gpu(&glow_adjustments());
    super::harness::assert_gpu_golden(
        "composed",
        super::harness::image_values(&gpu),
        COMPOSED_GPU_GOLDEN,
    );
}

const COMPOSED_GPU_GOLDEN: [f64; 2] = [0.4502727447381698, 0.701113447837536];

#[test]
fn glow_composition_cpu_parity() {
    let adjustments = glow_adjustments();
    let mut cpu = specular(257, 193);
    soften_cpu::apply(&mut cpu, &adjustments.soften);
    bloom_cpu::apply(&mut cpu, &adjustments.bloom);
    halation_cpu::apply(&mut cpu, &adjustments.halation, DetailScale::NATIVE);
    let gpu = composed_glow_gpu(&adjustments);
    assert_parity("composed", &cpu, &gpu, COMPOSED_TOL);
}
