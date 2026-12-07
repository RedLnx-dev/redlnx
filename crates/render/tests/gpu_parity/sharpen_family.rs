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
// CPU-reference parity and absolute GPU goldens for the two remaining sharpen
// families: iterative Richardson-Lucy capture recovery and destination-tuned
// output USM. Tests use the shipped ten RL iterations, structured/noisy planes,
// and a hard-edge ringing population; planner assertions pin both capture rows.

use redlnx_common::{OutputSharpening, SharpeningAmount, SharpeningTarget};
use redlnx_render::gpu::spatial::{capture_sharpen_gpu, output_sharpen_gpu};
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::detail::capture_sharpen::CaptureSharpenParams;
use redlnx_render::pipeline::LinearImage;

use super::harness;

const RL_ITERATIONS: u32 = 10;
const ABSOLUTE_GOLDEN_TOL: f32 = 2.0e-6;

fn image(width: usize, height: usize, pixel: impl Fn(usize, usize) -> [f32; 3]) -> LinearImage {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            pixels.push(pixel(x, y));
        }
    }
    LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}

fn structured_plane() -> LinearImage {
    image(128, 80, |x, y| {
        let plate = if x < 64 { 0.18 } else { 0.74 };
        let ripple = 0.018 * (x as f32 * 0.41).sin() + 0.012 * (y as f32 * 0.63).cos();
        [plate + ripple, plate * 0.79 + ripple, plate * 0.57 + ripple]
    })
}

fn capture_params() -> CaptureSharpenParams {
    CaptureSharpenParams {
        amount: 0.82,
        sigma: 1.35,
        iterations: RL_ITERATIONS,
    }
}

fn output_params() -> OutputSharpening {
    OutputSharpening {
        enabled: true,
        target: SharpeningTarget::Glossy,
        amount: SharpeningAmount::High,
        output_ppi: 300.0,
        viewing_distance: 12.0,
        detail_boost: 64.0,
        edge_masking: 37.0,
    }
}

#[test]
fn sharpen_family_gpu_absolute_golden() {
    let ctx = harness::require_gpu();
    let input = structured_plane();
    let mut capture = input.clone();
    capture_sharpen_gpu::apply_linear(ctx, &mut capture, &capture_params(), DetailScale::NATIVE)
        .expect("capture sharpen GPU golden");
    let mut output = input;
    output_sharpen_gpu::apply_linear(ctx, &mut output, &output_params(), DetailScale::NATIVE)
        .expect("output sharpen GPU golden");
    let indices = [0, 63, 64, 127, 5_184, 10_239];
    let capture_values: Vec<[f32; 3]> = indices.iter().map(|&i| capture.pixels[i]).collect();
    let output_values: Vec<[f32; 3]> = indices.iter().map(|&i| output.pixels[i]).collect();
    println!("[gpu-sharpen-golden] capture={capture_values:?}");
    println!("[gpu-sharpen-golden] output={output_values:?}");
    // Detail kicks scale pixels along their chromaticity with a decaying
    // undershoot, so blue on the second output row stays positive (no black
    // speck).
    let capture_golden = [
        [0.19068347, 0.15314266, 0.1138142],
        [0.13278739, 0.108129255, 0.08229692],
        [0.72838974, 0.581024, 0.42664072],
        [0.76992637, 0.6144424, 0.45155442],
        [0.7323513, 0.5841788, 0.42895037],
        [0.76985484, 0.61409324, 0.45091432],
    ];
    let output_golden = [
        [0.192, 0.1542, 0.1146],
        [0.08180373, 0.06661308, 0.05069906],
        [0.96594274, 0.77051586, 0.5657829],
        [0.7695106, 0.61411065, 0.4513106],
        [0.96814346, 0.7722644, 0.5670577],
        [0.7680675, 0.6126675, 0.44986746],
    ];
    for (label, actual, expected) in [
        ("capture", &capture_values, &capture_golden),
        ("output", &output_values, &output_golden),
    ] {
        let max = actual
            .iter()
            .zip(expected.iter())
            .flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs()))
            .fold(0.0_f32, f32::max);
        assert!(
            max <= ABSOLUTE_GOLDEN_TOL,
            "{label} absolute golden drifted by {max:.6e}"
        );
    }
}
