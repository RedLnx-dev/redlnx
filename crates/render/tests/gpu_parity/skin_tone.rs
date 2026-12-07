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
// The skin operator on the device against the deadband sweep it specifies;
// `_cpu_parity` holds the CPU to the same sweep and to the device.
// A real hardware adapter is mandatory; CPU fallback cannot satisfy these tests.

use redlnx_common::{Mask, MaskAdjustments, RadialMask};
use redlnx_render::oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb};
use redlnx_render::operators::{colour::skin_tone, detail::DetailScale, masks};
use redlnx_render::pipeline::LinearImage;

const RGB_TOLERANCE: f32 = 2e-5;

fn pixel_at(hue_deg: f32, chroma: f32, lightness: f32) -> [f32; 3] {
    let mut requested = hue_deg;
    let mut pixel = [0.0; 3];
    for _ in 0..3 {
        let (sin, cos) = requested.to_radians().sin_cos();
        pixel = oklab_to_linear_rgb(lightness, chroma * cos, chroma * sin);
        let measured = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
        requested += wrap_degrees(hue_deg - measured[2].atan2(measured[1]).to_degrees());
    }
    pixel
}

fn image(pixels: Vec<[f32; 3]>) -> LinearImage {
    let width = if pixels.len().is_multiple_of(16) {
        16
    } else {
        pixels.len()
    };
    LinearImage {
        width: width as u32,
        height: (pixels.len() / width) as u32,
        pixels,
    }
}

fn full_mask(adjustments: MaskAdjustments) -> Mask {
    Mask::Radial(RadialMask {
        radius: 2.0,
        feather: 0.0,
        adjustments,
        ..Default::default()
    })
}

fn hue_deg(pixel: [f32; 3]) -> f32 {
    let lab = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
    lab[2].atan2(lab[1]).to_degrees()
}

fn wrap_degrees(angle: f32) -> f32 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}

fn max_error(left: &LinearImage, right: &LinearImage) -> f32 {
    left.pixels
        .iter()
        .zip(&right.pixels)
        .flat_map(|(left, right)| (0..3).map(move |channel| (left[channel] - right[channel]).abs()))
        .fold(0.0_f32, f32::max)
}

const DEADBAND_CASES: [(f32, f32); 12] = [
    (0.0, 0.0),
    (3.0, 0.0),
    (5.0, 0.0),
    (5.001, 0.001),
    (8.0, 3.0),
    (12.0, 7.0),
    (15.0, 10.0),
    (20.0, 12.0),
    (24.0, 12.0),
    (25.0 - 0.001, 12.0),
    (25.0 + 0.001, 0.0),
    (26.0, 0.0),
];

fn skin_mask(skin_tone: f32) -> Mask {
    full_mask(MaskAdjustments {
        skin_tone,
        ..Default::default()
    })
}

/// The hue rotation the operator applied, against the deadband sweep, and a
/// no-op where the sweep says zero.
fn assert_sweep(arm: &str, source: &LinearImage, output: &LinearImage, expected: f32) -> f32 {
    let rotation = wrap_degrees(hue_deg(output.pixels[0]) - hue_deg(source.pixels[0])).abs();
    assert!(
        (rotation - expected).abs() < 0.08,
        "{arm}: rotation={rotation} expected={expected}"
    );
    if expected == 0.0 {
        assert!(
            output.pixels == source.pixels,
            "{arm}: no-op error={} source_hue={} hue={}",
            max_error(output, source),
            hue_deg(source.pixels[0]),
            hue_deg(output.pixels[0])
        );
    } else {
        assert_ne!(
            output.pixels, source.pixels,
            "{arm}: the rotation moved nothing"
        );
    }
    (rotation - expected).abs()
}

#[test]
fn skin_tone_gpu_matches_the_deadband_sweep() {
    let line = skin_tone::skin_line_deg();
    let mut worst_rotation = 0.0_f32;
    for sign in [-1.0_f32, 1.0] {
        for (deviation, expected) in DEADBAND_CASES {
            let source = image(vec![pixel_at(line + sign * deviation, 0.08, 0.55); 256]);
            let gpu = super::masks::gpu(&source, vec![skin_mask(100.0)]);
            let arm = format!("GPU d={deviation} sign={sign}");
            worst_rotation = worst_rotation.max(assert_sweep(&arm, &source, &gpu, expected));
        }
    }
    let source = image(vec![pixel_at(line + 20.0, 0.08, 0.55); 256]);
    let gpu = super::masks::gpu(&source, vec![skin_mask(50.0)]);
    worst_rotation = worst_rotation.max(assert_sweep("GPU skin 50", &source, &gpu, 7.5));
    eprintln!("skin GPU sweep max rotation error={worst_rotation:.9}deg");
}

#[test]
fn skin_tone_deadband_sweep_cpu_parity() {
    let line = skin_tone::skin_line_deg();
    let mut worst_rgb = 0.0_f32;
    let mut cases: Vec<(LinearImage, f32, f32)> = Vec::new();
    for sign in [-1.0_f32, 1.0] {
        for (deviation, expected) in DEADBAND_CASES {
            let source = image(vec![pixel_at(line + sign * deviation, 0.08, 0.55); 256]);
            cases.push((source, 100.0, expected));
        }
    }
    cases.push((
        image(vec![pixel_at(line + 20.0, 0.08, 0.55); 256]),
        50.0,
        7.5,
    ));
    for (source, amount, expected) in cases {
        let mut cpu = source.clone();
        masks::apply(&mut cpu, &[skin_mask(amount)], DetailScale::NATIVE);
        let gpu = super::masks::gpu(&source, vec![skin_mask(amount)]);
        let error = max_error(&cpu, &gpu);
        worst_rgb = worst_rgb.max(error);
        assert!(
            error <= RGB_TOLERANCE,
            "skin {amount} expected={expected} error={error}"
        );
        assert_sweep(
            &format!("CPU skin {amount} expected={expected}"),
            &source,
            &cpu,
            expected,
        );
    }
    eprintln!("skin CPU/GPU sweep max RGB={worst_rgb:.9e}");
}
