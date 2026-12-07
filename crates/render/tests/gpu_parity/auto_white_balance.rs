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
use crate::harness;
use redlnx_render::gpu::spatial::ops::auto_white_balance as gpu;
use redlnx_render::operators::basic::auto_white_balance::TileStatistics;
use redlnx_render::{LinearImage, operators::basic::auto_white_balance as cpu};

/// The device statistics of `image` and the routed analysis built on them.
/// Reading the statistics must leave the resident source untouched, the
/// analysis must run on the device, and Pro's fallback is Auto's patch step on
/// the same tile readback.
fn device_statistics(image: &LinearImage) -> Vec<TileStatistics> {
    let ctx = harness::require_gpu();
    let frame = redlnx_render::gpu::spatial::GpuImage::upload(ctx, image).unwrap();
    let actual = gpu::statistics_resident(ctx, &frame).unwrap();
    let mut unchanged = image.clone();
    frame.download_into(ctx, &mut unchanged).unwrap();
    for (a, b) in image
        .pixels
        .iter()
        .flatten()
        .zip(unchanged.pixels.iter().flatten())
    {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "analysis modified the resident source"
        );
    }
    assert!(actual.iter().flatten().flatten().all(|v| v.is_finite()));
    for method in [cpu::Method::Auto, cpu::Method::Pro] {
        let routed = cpu::analyze(image, 4, method).unwrap();
        assert_eq!(routed.backend, "gpu");
        assert_eq!(
            routed.estimate.is_some(),
            method.estimate(&actual).is_some()
        );
        if matches!(method, cpu::Method::Pro) {
            if let Some(basic) = cpu::Method::Auto.estimate(&actual) {
                let fallback = routed.fallback.expect("Pro retains Auto's patch step");
                assert_eq!(fallback.supporting_tiles, basic.supporting_tiles);
                for (a, b) in fallback.sample_rgb.into_iter().zip(basic.sample_rgb) {
                    assert!((a - b).abs() < 1e-5);
                }
            }
        } else {
            assert!(routed.fallback.is_none());
        }
    }
    actual
}

/// The frames both suites read: two sizes, clean and with every degenerate
/// value class, then mixed illuminants, a frame where no neutral survives, and
/// one where exactly eight textured low-chroma tiles do.
fn frames() -> Vec<(&'static str, LinearImage)> {
    let mut frames = Vec::new();
    for (clean, degenerate, width, height) in [
        ("256x256", "256x256 degenerate", 256, 256),
        ("319x193", "319x193 degenerate", 319, 193),
    ] {
        let mut image = LinearImage {
            width,
            height,
            pixels: (0..width * height)
                .map(|i| {
                    let lum = 0.05 + ((i * 37 + i / width * 17) % 101) as f32 / 400.0;
                    [1.15 * lum, lum, 0.88 * lum]
                })
                .collect(),
        };
        frames.push((clean, image.clone()));
        for (i, p) in image.pixels.iter_mut().enumerate() {
            match i % 7 {
                0 => *p = [f32::NAN, 0.2, 0.2],
                1 => *p = [f32::INFINITY; 3],
                2 => *p = [-0.1, 0.2, 0.2],
                3 => *p = [1.3; 3],
                4 => *p = [0.0; 3],
                _ => (),
            }
        }
        frames.push((degenerate, image));
    }
    // Mixed illuminants reject Pro consensus while retaining the bounded
    // Auto patch step; this exercises the fallback rather than only
    // well-supported strong estimates.
    let mut mixed = LinearImage {
        width: 256,
        height: 256,
        pixels: (0..256 * 256)
            .map(|i| {
                let lum = 0.05 + ((i * 37 + i / 256 * 17) % 101) as f32 / 400.0;
                if i % 256 < 128 {
                    [0.8 * lum, lum, 1.2 * lum]
                } else {
                    [1.2 * lum, lum, 0.8 * lum]
                }
            })
            .collect(),
    };
    frames.push(("mixed", mixed.clone()));
    // No neutral survives: Pro must not turn a saturated subject into white.
    mixed.pixels.fill([0.1, 0.6, 0.1]);
    frames.push(("saturated", mixed.clone()));
    // Exactly eight textured, low-chroma tiles survive. Auto's minimum
    // coverage rejects them, but Pro's sparse step can still use the hint.
    for y in 0..16 {
        for x in 0..128 {
            let lum = 0.15 + ((x * 37 + y * 17) % 29) as f32 / 200.0;
            mixed.pixels[y * 256 + x] = [1.1 * lum, lum, 0.9 * lum];
        }
    }
    frames.push(("sparse", mixed));
    frames
}

/// What the estimators must conclude on the special frames, on whichever
/// statistics they are handed.
fn assert_estimator_contract(label: &str, image: &LinearImage, stats: &[TileStatistics]) {
    match label {
        "mixed" => {
            assert!(cpu::Method::Pro.estimate(stats).is_none());
            assert!(cpu::Method::Auto.estimate(stats).is_some());
        }
        "sparse" => {
            assert!(cpu::Method::Auto.estimate(stats).is_none());
            let routed = cpu::analyze(image, 4, cpu::Method::Pro).unwrap();
            assert_eq!(routed.backend, "gpu");
            assert!(routed.estimate.is_none());
            assert!(
                routed.fallback.is_some(),
                "sparse fallback must survive GPU routing"
            );
        }
        _ => {}
    }
}

#[test]
fn auto_white_balance_statistics_and_active_routing() {
    for ((label, image), golden) in frames().iter().zip(STATISTICS_GPU_GOLDEN) {
        let actual = device_statistics(image);
        assert_estimator_contract(label, image, &actual);
        harness::assert_gpu_golden(label, actual.iter().flatten().flatten().copied(), golden);
    }
}

const STATISTICS_GPU_GOLDEN: [[f64; 2]; 7] = [
    [94.48102736226978, 13944.542681527992],
    [24.05902723322387, 1073.8010560926327],
    [94.4580757551796, 14032.13146330796],
    [23.47759674990974, 1020.8084073202546],
    [64.27701102519696, 5849.573333224839],
    [8.323770903026913, 510.03134424838754],
    [12.864510742598119, 1843.057811294658],
];

#[test]
fn auto_white_balance_statistics_cpu_parity() {
    for (label, image) in &frames() {
        let reference = cpu::statistics_cpu(image, 4).unwrap();
        assert_estimator_contract(label, image, &reference);
        let actual = device_statistics(image);
        let mut max_relative = 0.0_f32;
        for (a, b) in reference
            .iter()
            .flatten()
            .flatten()
            .zip(actual.iter().flatten().flatten())
        {
            max_relative = max_relative.max((a - b).abs() / a.abs().max(1e-8));
        }
        println!(
            "auto-white-balance {label} {}x{} max relative statistics error={max_relative:e}",
            image.width, image.height
        );
        assert!(max_relative < 1e-5);
        for method in [cpu::Method::Auto, cpu::Method::Pro] {
            let a = method.estimate(&reference);
            let b = method.estimate(&actual);
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                assert_eq!(a.supporting_tiles, b.supporting_tiles);
                for (x, y) in a.sample_rgb.into_iter().zip(b.sample_rgb) {
                    assert!((x - y).abs() < 1e-5);
                }
            }
        }
        // Auto's patch step on the CPU statistics is an independent oracle of
        // the fallback Pro keeps from the device readback.
        if let Some(basic) = cpu::Method::Auto.estimate(&reference) {
            let routed = cpu::analyze(image, 4, cpu::Method::Pro).unwrap();
            let fallback = routed.fallback.expect("Pro retains Auto's patch step");
            assert_eq!(fallback.supporting_tiles, basic.supporting_tiles);
            for (a, b) in fallback.sample_rgb.into_iter().zip(basic.sample_rgb) {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }
}
