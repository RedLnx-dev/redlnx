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
// CPU-to-GPU parity and absolute golden for deterministic film grain. The two
// heterogeneous populations cover scene-linear colour extremes and coordinate
// boundaries; the strong uniform plane exposes spatial pattern or seed drift.

use redlnx_common::{FilmGrainType, GrainSettings};
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial::grain_gpu;
use redlnx_render::operators::effect::grain as grain_cpu;
use redlnx_render::pipeline::LinearImage;

const UNIFORM_TOL: (f32, f32) = (1e-3, 3e-3);
const GRAIN_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.018149052, 0.018152911, 0.018164238],
    [0.10483306, 0.104834445, 0.10483877],
    [0.08127049, 0.0812734, 0.08128203],
    [0.07734461, 0.07734774, 0.07735696],
];
/// Metal in IEEE math: within 4e-8 of the CPU arm's golden at site 0, where the
/// shared golden, captured on an RTX 4070, sits 4e-5 from it.
const GRAIN_METAL_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.018189564, 0.018193439, 0.018204782],
    [0.10483876, 0.1048402, 0.10484455],
    [0.081269115, 0.08127207, 0.08128071],
    [0.07735308, 0.07735623, 0.07736548],
];
/// The CPU arm's golden.
const GRAIN_GOLDEN: [[f32; 3]; 4] = [
    [0.018189598, 0.018193455, 0.01820479],
    [0.104838885, 0.10484028, 0.10484459],
    [0.08126922, 0.08127211, 0.08128075],
    [0.077353165, 0.07735625, 0.0773655],
];

fn require_gpu() -> &'static GpuContext {
    context::try_init().expect("grain parity requires a wgpu adapter")
}

fn image(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    LinearImage {
        width,
        height: pixels.len() as u32 / width,
        pixels,
    }
}

fn settings(amount: f32, size: f32, roughness: f32, film_type: FilmGrainType) -> GrainSettings {
    GrainSettings {
        enabled: true,
        amount,
        size,
        roughness,
        color_grain: false,
        film_type,
    }
}

fn uniform(width: usize, height: usize) -> LinearImage {
    image(vec![[0.125, 0.125, 0.125]; width * height], width as u32)
}

fn golden_settings() -> GrainSettings {
    settings(100.0, 80.0, 100.0, FilmGrainType::KodakTriX)
}

fn golden_sites(image: &LinearImage) -> [[f32; 3]; 4] {
    [0, 173, image.pixels.len() / 2 + 19, image.pixels.len() - 1].map(|index| image.pixels[index])
}

/// Captured from the GPU arm and judged at `harness::gpu_site_tolerance`.
#[test]
fn grain_gpu_absolute_golden() {
    let mut gpu = uniform(256, 192);
    grain_gpu::apply_linear(require_gpu(), &mut gpu, &golden_settings()).expect("gpu grain golden");
    let measured = golden_sites(&gpu);
    println!("[gpu-grain-golden] gpu={measured:?}");
    let golden = super::harness::golden_for(
        GRAIN_GPU_GOLDEN,
        &[(wgpu::Backend::Metal, GRAIN_METAL_GPU_GOLDEN)],
    );
    for (site, (actual, expected)) in measured.into_iter().zip(golden).enumerate() {
        for channel in 0..3 {
            let delta = (actual[channel] - expected[channel]).abs();
            assert!(
                delta <= super::harness::gpu_site_tolerance(expected[channel]),
                "grain GPU golden site {site} channel {channel}: delta={delta:.6e}"
            );
        }
    }
}

/// The CPU arm against its own golden, and the GPU within the uniform-plane
/// parity bound of it.
#[test]
fn grain_golden_cpu_parity() {
    let mut cpu = uniform(256, 192);
    grain_cpu::apply(&mut cpu, &golden_settings());
    let mut gpu = uniform(256, 192);
    grain_gpu::apply_linear(require_gpu(), &mut gpu, &golden_settings()).expect("gpu grain golden");
    let cpu_measured = golden_sites(&cpu);
    let measured = golden_sites(&gpu);
    println!("[gpu-grain-golden] cpu={cpu_measured:?}");
    for (site, ((cpu_actual, gpu_actual), expected)) in cpu_measured
        .into_iter()
        .zip(measured)
        .zip(GRAIN_GOLDEN)
        .enumerate()
    {
        for channel in 0..3 {
            let cpu_delta = (cpu_actual[channel] - expected[channel]).abs();
            let gpu_delta = (gpu_actual[channel] - expected[channel]).abs();
            assert!(
                cpu_delta <= 1e-7,
                "grain CPU golden site {site} channel {channel}: delta={cpu_delta:.6e}"
            );
            assert!(
                gpu_delta <= UNIFORM_TOL.1,
                "grain GPU site {site} channel {channel} off the CPU golden: delta={gpu_delta:.6e}"
            );
        }
    }
}
