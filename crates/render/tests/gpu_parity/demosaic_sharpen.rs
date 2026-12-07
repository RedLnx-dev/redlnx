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
// AA100: real GPU, native/preview radii, channel isolation, HDR and cancellation.
use super::harness;
use redlnx_render::gpu::spatial::{GpuImage, ops::demosaic_sharpen as gpu};
use redlnx_render::operators::detail::{DetailScale, demosaic_sharpen as cpu};
use redlnx_render::pipeline::LinearImage;

fn signal(w: u32, h: u32) -> LinearImage {
    LinearImage {
        width: w,
        height: h,
        pixels: (0..w * h)
            .map(|i| {
                let x = i % w;
                let y = i / w;
                let edge = if x < w / 2 { 0.015 } else { 2.4 };
                let ripple = 0.01 * (x as f32 * 0.47 + y as f32 * 0.21).sin();
                [edge + ripple, 0.375, 0.1 + 0.02 * (y as f32 * 0.8).cos()]
            })
            .collect(),
    }
}

/// Independent archived diffuse port, AA radius 8 / strength 100. These
/// constants protect against the CPU and WGSL drifting together.
const AA100_GOLDEN: [[f32; 3]; 6] = [
    [0.01292732, 0.375, 0.124574274],
    [-0.027480189, 0.375, 0.124574274],
    [2.436173, 0.375, 0.124574274],
    [2.41088, 0.375, 0.124574274],
    [2.4359367, 0.375, 0.11129851],
    [2.4121964, 0.375, 0.086139955],
];
const AA100_SITES: [usize; 6] = [0, 47, 48, 96, 30 * 97 + 48, 97 * 61 - 1];

fn assert_aa100_oracle(image: &LinearImage) {
    for (i, expected) in AA100_SITES.into_iter().zip(AA100_GOLDEN) {
        for (a, b) in image.pixels[i].iter().zip(expected) {
            assert!(
                (a - b).abs() <= 2.0e-6,
                "AA100 absolute oracle at pixel {i}: {a} != {b}"
            );
        }
    }
}

#[test]
fn demosaic_sharpen_matches_archived_aa100_absolute_oracle() {
    let ctx = harness::require_gpu();
    let mut actual = signal(97, 61);
    let frame = GpuImage::upload(ctx, &actual).unwrap();
    assert!(gpu::apply_resident_cancellable(ctx, &frame, DetailScale::NATIVE, &|| false).unwrap());
    frame.download_into(ctx, &mut actual).unwrap();
    assert_aa100_oracle(&actual);
}

/// The CPU port held to the oracle the device arm answers to.
#[test]
fn demosaic_sharpen_archived_aa100_cpu_parity() {
    let mut reference = signal(97, 61);
    assert!(cpu::apply_cancellable(
        &mut reference,
        DetailScale::NATIVE,
        &|| false
    ));
    assert_aa100_oracle(&reference);
}
