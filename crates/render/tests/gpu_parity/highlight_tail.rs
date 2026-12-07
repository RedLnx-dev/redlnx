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
// GPU golden and CPU/SIMD/GPU parity for the CAM/ODT highlight tail.
// The populations cover structured, degenerate, and partial-vector inputs.

use redlnx_render::color::OutputProfile;
use redlnx_render::gpu::spatial::cam_odt_gpu;
use redlnx_render::operators::colour::cam_odt;
use redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve;
use redlnx_render::operators::colour::tone_curve_unified::ToneCurveParams;
use redlnx_render::pipeline::LinearImage;

use super::harness;

const PARITY_TOLERANCE: f32 = 1e-5;

fn tail() -> LinearImage {
    let values = [
        [1.5_f32, 1.5, 1.5],
        [2.0, 1.0, 0.5],
        [4.0, 0.5, 0.5],
        [0.5, 4.0, 0.5],
        [0.5, 0.5, 4.0],
        [8.0, 2.0, 0.25],
        [16.0, 16.0, 16.0],
    ];
    LinearImage {
        width: 13,
        height: 3,
        pixels: (0..39).map(|index| values[index % values.len()]).collect(),
    }
}

fn gpu_tail(input: &LinearImage, params: ToneCurveParams) -> LinearImage {
    let curve = UnifiedToneCurve::build(&params, true);
    let mut gpu = input.clone();
    cam_odt_gpu::apply_linear(
        harness::require_gpu(),
        &mut gpu,
        &curve,
        None,
        OutputProfile::Srgb,
    )
    .expect("GPU CAM ODT");
    gpu
}

/// Captured from the GPU arm, judged at `harness::gpu_site_tolerance`.
#[test]
fn highlight_tail_gpu_absolute_golden() {
    const EXPECTED: [[f32; 3]; 4] = [
        [0.67640376, 0.6764038, 0.67640376],
        [1.0, 0.37642592, 0.39562145],
        [0.37093967, 0.44513142, 1.0],
        [0.26736233, 1.0, 0.4098918],
    ];
    let gpu = gpu_tail(&tail(), ToneCurveParams::NEUTRAL);
    let sites = [0, 2, 4, gpu.pixels.len() - 1];
    let actual = sites.map(|index| gpu.pixels[index]);
    println!("[gpu-highlight-tail] golden={actual:?}");
    for (site, (actual, expected)) in actual.into_iter().zip(EXPECTED).enumerate() {
        for channel in 0..3 {
            assert!(
                (actual[channel] - expected[channel]).abs()
                    <= harness::gpu_site_tolerance(expected[channel]),
                "site {site} channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
fn highlight_tail_cpu_parity() {
    let input = tail();
    let params = ToneCurveParams::NEUTRAL;
    let curve = UnifiedToneCurve::build(&params, true);
    let mut cpu = input.clone();
    cam_odt::process_cam_odt_unified_linear(&mut cpu.pixels, cpu.width as usize, &curve);
    let gpu = gpu_tail(&input, params);
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!("[gpu-highlight-tail] parity: p99={p99:.6e} max={max:.6e}");
    assert!(
        p99 <= PARITY_TOLERANCE && max <= PARITY_TOLERANCE,
        "p99={p99:.6e} max={max:.6e}"
    );
}
