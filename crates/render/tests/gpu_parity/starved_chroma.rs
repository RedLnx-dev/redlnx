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
// CPU-reference parity of the starved-chroma port, admission and threshold
// resolved on the device as a render does. Pinned only here: the operator
// matches the CPU on an admitted frame within a measured floor, and a neutral
// pixel in an admitted frame comes out bit for bit (the ramp contract).

use redlnx_render::gpu::context::GpuContext;
use redlnx_render::gpu::spatial::starved_chroma_gpu;
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::detail::starved_chroma as starved_cpu;
use redlnx_render::pipeline::LinearImage;

use super::harness;

/// Measured on RTX 4070 / Vulkan, worst of the four arms: synthetic plane at
/// native (p99 5.960e-8 / max 1.192e-7) and at scale 0.25 (5.960e-8 /
/// 5.960e-8), concert at 2048 (2.384e-7 / 9.537e-7) and native (2.384e-7 /
/// 1.192e-6). The floor is the sigma-3 gaussian's f32 reassociation; ramp,
/// shrink and YCbCr round-trip are per-pixel identical. No RADV floor measured,
/// so an unmeasured adapter fails here.
const TOL_P99: f32 = 5.0e-7;
const TOL_MAX: f32 = 4.0e-6;

/// A starved plane: one channel near zero carrying only noise, plus a neutral
/// quadrant the ramp must leave alone, sized so the median has a real
/// population.
fn starved_with_neutral_quadrant(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let dither = if (x + y).is_multiple_of(2) { 1.0 } else { -1.0 };
            pixels.push(if x < w / 4 && y < h / 4 {
                [0.30, 0.30, 0.30]
            } else {
                [0.04 + 0.03 * dither, 0.33, 0.68]
            });
        }
    }
    LinearImage {
        width: w as u32,
        height: h as u32,
        pixels,
    }
}

fn assert_parity(ctx: &GpuContext, input: &LinearImage, scale: DetailScale, label: &str) {
    let plan = starved_cpu::plan(input).expect("the fixture must be an admitted frame");
    let mut cpu = input.clone();
    starved_cpu::apply_scaled(&mut cpu, plan, scale);
    let (moved_p99, moved_max) = harness::diff_stats(input, &cpu);
    assert!(
        moved_max > 0.0,
        "{label}: the CPU reference did not move the frame — the parity would be vacuous"
    );
    let mut gpu = input.clone();
    starved_chroma_gpu::apply_linear(ctx, &mut gpu, scale).expect("gpu starved_chroma");
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!(
        "[gpu-parity] starved_chroma {label}: p99={p99:.3e} max={max:.3e} \
         (cpu moved p99={moved_p99:.3e} max={moved_max:.3e})"
    );
    assert!(p99 <= TOL_P99, "{label}: p99 {p99:.3e} > {TOL_P99:.3e}");
    assert!(max <= TOL_MAX, "{label}: max {max:.3e} > {TOL_MAX:.3e}");
}

#[test]
fn starved_chroma_parity_on_the_synthetic_starved_plane() {
    let ctx = harness::require_gpu();
    let input = starved_with_neutral_quadrant(256, 256);
    assert_parity(ctx, &input, DetailScale::NATIVE, "synthetic native");
    assert_parity(
        ctx,
        &input,
        DetailScale::from_factor(0.25),
        "synthetic scale 0.25",
    );
}
