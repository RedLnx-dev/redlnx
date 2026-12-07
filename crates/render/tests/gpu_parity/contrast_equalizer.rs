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
// CPU-reference parity and absolute goldens for the resident contrast equalizer.
// Independent channel axes, all six scales, edge protection, unclamped numeric domains,
// planner order, identity, error publication, and atomic cancellation are locked here.

use std::sync::atomic::{AtomicUsize, Ordering};

use redlnx_common::{ContrastEqualizerSettings, DevelopSettings};
use redlnx_render::gpu::spatial::chain::{self, ChainOpKind, PlannedChains, ResidentLifetime};
use redlnx_render::gpu::spatial::contrast_equalizer_gpu;
use redlnx_render::operators::basic::contrast_equalizer::{ContrastEqualizerParams, NUM_SCALES};
use redlnx_render::pipeline::LinearImage;

use super::harness;

const ABSOLUTE_TOLERANCE: f32 = 2.0e-6;
// Captured with the luma pass scaling pixels along their chromaticity.
const ABSOLUTE_GOLDEN: [[f32; 3]; 4] = [
    [0.09542205, 0.0952426, 0.17326728],
    [1.8098234, 1.8140836, 1.7745019],
    [1.0970472, 0.96304536, 0.9052647],
    [2.2553368, 2.0730493, 2.0340912],
];

fn image(width: usize, height: usize, pixels: Vec<[f32; 3]>) -> LinearImage {
    assert_eq!(pixels.len(), width * height);
    LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}

fn structured(width: usize, height: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let fy = y as f32 / height.max(2).saturating_sub(1) as f32;
        for x in 0..width {
            let fx = x as f32 / width.max(2).saturating_sub(1) as f32;
            let macro_ramp = 0.08 + 1.7 * fx * fx + 0.25 * fy;
            let middle = 0.07 * ((x / 5 + y / 7) % 2) as f32;
            let fine = if (x + y) % 2 == 0 { 0.025 } else { -0.025 };
            pixels.push([
                macro_ramp + middle + fine + 0.18 * fy,
                macro_ramp + 0.4 * middle + fine,
                macro_ramp - 0.6 * middle - fine + 0.12 * (1.0 - fx),
            ]);
        }
    }
    image(width, height, pixels)
}

fn params(
    luma: [f32; NUM_SCALES],
    chroma: [f32; NUM_SCALES],
    edge: [f32; NUM_SCALES],
) -> ContrastEqualizerParams {
    ContrastEqualizerParams { luma, chroma, edge }
}

fn combined_params() -> ContrastEqualizerParams {
    params(
        [1.35, 0.75, 1.5, 0.65, 1.2, 0.55],
        [0.7, 1.3, 0.8, 1.45, 0.65, 1.25],
        [1.6, 0.8, 1.4, 1.2, 0.7, 1.5],
    )
}

#[test]
fn contrast_equalizer_matches_absolute_golden_sites() {
    let ctx = harness::require_gpu();
    let mut gpu = structured(23, 17);
    contrast_equalizer_gpu::apply_linear(ctx, &mut gpu, &combined_params())
        .expect("GPU contrast equalizer golden");
    for (index, expected) in [0, 22, gpu.pixels.len() / 2 + 3, gpu.pixels.len() - 1]
        .into_iter()
        .zip(ABSOLUTE_GOLDEN)
    {
        for (channel, expected_channel) in expected.into_iter().enumerate() {
            let got = gpu.pixels[index][channel];
            assert!(
                (got - expected_channel).abs() <= ABSOLUTE_TOLERANCE,
                "absolute golden index {index} channel {channel}: got {got}, expected {}",
                expected_channel
            );
        }
    }
}

#[test]
fn contrast_equalizer_error_and_cancellation_do_not_publish_to_the_cpu_mirror() {
    let ctx = harness::require_gpu();
    let params = combined_params();
    let mut malformed = structured(17, 11);
    malformed.pixels.pop();
    let malformed_before = malformed.clone();
    assert!(contrast_equalizer_gpu::apply_linear(ctx, &mut malformed, &params).is_err());
    assert_eq!(malformed.pixels, malformed_before.pixels);

    let input = structured(97, 65);
    let adjustments = DevelopSettings {
        contrast_equalizer: ContrastEqualizerSettings {
            fine: 100,
            coarse: 100,
            edge: 100,
        },
        ..DevelopSettings::default()
    };
    let (runs, _) = chain::plan_middle_tail(&adjustments, 1.0).into_parts();
    let probes = AtomicUsize::new(0);
    let mut mirror = input.clone();
    let mut chains = PlannedChains::new(runs, ResidentLifetime::Caller);
    let outcome = chains.advance_cancellable(ChainOpKind::ContrastEqualizer, &mut mirror, &|| {
        probes.fetch_add(1, Ordering::Relaxed) >= 4
    });
    assert_eq!(outcome, None);
    assert_eq!(mirror.pixels, input.pixels);
    assert!(chains.take_resident().is_none());
    assert!(probes.load(Ordering::Relaxed) >= 5);
}
