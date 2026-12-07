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
// CPU/GPU parity and absolute goldens for the Highlights-minus recovery arm.
// The populations cover extreme working-space headroom above the band window,
// Rec.2020 primaries and out-of-sRGB colour, degenerate pixels, and a width
// that is not a multiple of the workgroup.

use redlnx_render::gpu::spatial::tone_log_gpu;
use redlnx_render::operators::colour::tone_log as tone_log_cpu;
use redlnx_render::pipeline::LinearImage;

use super::{harness, img};

/// RTX 4070 / Vulkan measured p99 4.530e-6, max 2.754e-5 on the structured
/// plane, at most 1.073e-6 on every other population.
const PARITY_TOL_P99: f32 = 2e-5;
const PARITY_TOL_MAX: f32 = 2e-4;

fn minus_hundred() -> tone_log_gpu::ToneLogParams {
    tone_log_gpu::ToneLogParams {
        highlights: -1.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        exposure_ev: 0.0,
    }
}

/// Headroom well past the +2.5 EV band window, up to and beyond the +3.5623 EV
/// maximum measured on the `Alteluci` corpus, plus degenerate pixels.
fn extreme_headroom() -> LinearImage {
    const VALUES: [[f32; 3]; 13] = [
        [1.0, 1.0, 1.0],
        [5.657, 5.657, 5.657],
        [8.0, 8.0, 8.0],
        [11.816, 11.816, 11.816],
        [11.816, 0.02, 0.01],
        [0.01, 11.816, 0.02],
        [0.02, 0.01, 11.816],
        [64.0, 8.0, 1.0],
        [256.0, 256.0, 256.0],
        [0.0, 0.0, 0.0],
        [-0.5, -0.25, -0.125],
        [0.05, 0.9, 0.35],
        [0.9, 0.05, 0.35],
    ];
    img(
        (0..13 * 5)
            .map(|index| VALUES[index % VALUES.len()])
            .collect(),
        13,
    )
}

fn gpu_minus(input: &LinearImage, params: tone_log_gpu::ToneLogParams) -> LinearImage {
    let mut gpu = input.clone();
    let debug =
        tone_log_gpu::apply_linear(harness::require_gpu(), &mut gpu, params).expect("gpu tone-log");
    println!("[gpu-highlights-minus] anchor={:.6e}", debug.anchor);
    gpu
}

/// Absolute GPU golden on the extreme-headroom population: the +3.5623 EV corpus
/// maximum, the same magnitude on a single channel, and two in-Rec.2020 /
/// out-of-sRGB colours. Judged at `harness::gpu_site_tolerance`.
#[test]
fn highlights_minus_gpu_absolute_golden() {
    const SITES: [usize; 5] = [3, 4, 6, 11, 12];
    const EXPECTED: [[f32; 3]; 5] = [
        [3.0614674, 3.0614674, 3.0614674],
        [3.1038682, 0.0052536703, 0.0026268351],
        [0.0056641935, 0.0028320968, 3.3464055],
        [0.028214667, 0.507864, 0.19750266],
        [0.50786406, 0.028214669, 0.19750269],
    ];
    let input = extreme_headroom();
    let gpu = gpu_minus(&input, minus_hundred());
    assert_ne!(gpu.pixels, input.pixels, "Highlights -100 moved nothing");
    let actual = SITES.map(|index| gpu.pixels[index]);
    println!("[gpu-highlights-minus] golden={actual:?}");
    for (site, (actual, expected)) in actual.into_iter().zip(EXPECTED).enumerate() {
        for channel in 0..3 {
            let delta = (actual[channel] - expected[channel]).abs();
            assert!(
                delta <= harness::gpu_site_tolerance(expected[channel]),
                "site {site} channel {channel}: {} != {} (delta={delta:.6e})",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
fn highlights_minus_cpu_parity() {
    let input = extreme_headroom();
    let params = minus_hundred();
    let mut cpu = input.clone();
    tone_log_cpu::apply(
        &mut cpu,
        params.highlights,
        params.shadows,
        params.whites,
        params.blacks,
        params.exposure_ev,
    );
    let gpu = gpu_minus(&input, params);
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!("[gpu-highlights-minus] parity: p99={p99:.6e} max={max:.6e}");
    let (_, moved_max) = harness::diff_stats(&input, &cpu);
    assert!(
        moved_max > 0.0,
        "the CPU reference was a no-op, the parity would be vacuous"
    );
    assert!(
        p99 <= PARITY_TOL_P99 && max <= PARITY_TOL_MAX,
        "parity out of tolerance: p99={p99:.6e} max={max:.6e}"
    );
}
