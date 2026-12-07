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
// Gates for the chroma-contrast axis, the chroma composer control driven by the
// pixel's own M instead of the EV plane. Pinned only here: both arms derive M
// from the same resident RGB and agree on the plane; the factor matches an f64
// evaluation of the specification; the axis composes multiplicatively with the
// zone terms without reading them, measured below the shared clamp.

use redlnx_render::gpu::spatial::chroma_scale_gpu;
use redlnx_render::operators::colour::chroma_lever::{self, ChromaScaleParams};
use redlnx_render::pipeline::LinearImage;

use super::harness;

/// Relative tolerance. The composer's absolute 5e-7 still holds on the zone rows
/// (1.18e-7 in the same run), but this axis puts two `pow` (CAM forward), a
/// `log2`, a `tanh` and an `exp2` before the plane, and CPU `powf` and WGSL
/// `pow` differ in the last bit. Measured on RTX 4070 / Vulkan over the four
/// throws: p99 1.4e-6 to 5.0e-6, max 3.3e-6 to 1.15e-5, at the near-neutral
/// site where `log2(M / pivot)` amplifies M. 3e-5 is ~2.6x the worst, below one
/// 16-bit output code (1.5e-5 relative).
const PARITY_TOL: f32 = 3e-5;

fn params(chroma_contrast: f32) -> ChromaScaleParams {
    ChromaScaleParams {
        chroma_contrast,
        exposure_ev: 0.0,
        zones: chroma_lever::TonalZoneTable::EMPTY,
    }
}

/// Four pixels whose reference chroma, from `cam_jmh`, spans the pivot.
fn axis_pixels() -> Vec<[f32; 4]> {
    vec![
        [0.0, 0.0, 0.0, 1.0],
        [0.2, 0.19, 0.18, 1.0],
        [0.35, 0.12, 0.10, 1.0],
        [0.6, 0.02, 0.03, 1.0],
    ]
}

fn gpu_axis_plane(pixels: &[[f32; 4]]) -> Vec<f32> {
    chroma_scale_gpu::apply_planes(harness::require_gpu(), &[], pixels, 4, 1, params(1.0))
        .expect("GPU chroma scale")
        .expect("active parameters produce a plane")
}

/// Absolute values from an f64 evaluation of the specification (anchor 3,
/// slope 2^(0.35c), budget 4 stops), not from the Rust curve. Fed as RGB, so a
/// wrong CAM forward moves them too.
#[test]
fn absolute_golden_of_the_axis_plane() {
    let gpu = gpu_axis_plane(&axis_pixels());
    println!("[gpu-chroma-contrast] golden gpu={gpu:?}");
    for (site, (want, got)) in AXIS_GOLDEN.into_iter().zip(&gpu).enumerate() {
        assert!(
            (got - want).abs() <= 2e-6 * want.max(1.0),
            "site {site}: got {got}, want {want}"
        );
    }
}

#[test]
fn axis_plane_cpu_parity() {
    let pixels = axis_pixels();
    let image = LinearImage {
        width: 4,
        height: 1,
        pixels: pixels.iter().map(|p| [p[0], p[1], p[2]]).collect(),
    };
    let gpu = gpu_axis_plane(&pixels);
    let cpu = chroma_lever::scale_map(&image, &params(1.0)).expect("the axis engages");
    println!("[gpu-chroma-contrast] gpu={gpu:?} cpu={cpu:?}");
    for (site, (reference, arm)) in cpu.iter().zip(&gpu).enumerate() {
        assert!(
            (reference - arm).abs() <= PARITY_TOL,
            "site {site}: CPU {reference} vs GPU {arm}"
        );
    }
}

/// Reference chroma of the four pixels is M = 0 / 1.7255 / 33.3479 / 85.8601:
/// a grey that must not move, and three colours two orders of magnitude apart.
const AXIS_GOLDEN: [f32; 4] = [1.0, 1.131_616, 1.724_901, 1.895_832];
