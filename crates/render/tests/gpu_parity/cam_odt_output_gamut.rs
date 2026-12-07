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
// GPU goldens and CPU<->GPU parity for the target-aware CAM Output Transform.
//
// The GPU arm gets the limit profile's tables and matrices as data, so a
// packing or alignment mistake shows as colour, not a crash. The matrix is the
// full cross product: every profile and input class, chroma plane on/off,
// neutral/active UnifiedToneCurve, at a size that is a multiple of neither the
// 8-lane CPU chunk nor the 16x16 workgroup.

use redlnx_render::color::OutputProfile;
use redlnx_render::gpu::spatial::cam_odt_gpu;
use redlnx_render::operators::colour::cam_odt;
use redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve;
use redlnx_render::operators::colour::tone_curve_unified::ToneCurveParams;
use redlnx_render::pipeline::LinearImage;

use super::{cam_odt_danger, cam_odt_structured, harness, img};

const PROFILES: [OutputProfile; 4] = [
    OutputProfile::Srgb,
    OutputProfile::AdobeRgb,
    OutputProfile::DisplayP3,
    OutputProfile::Rec2020,
];

/// Neither a multiple of 8 (the CPU lane chunk) nor of 16 (the workgroup), so
/// both tails are exercised on every cell.
const ODD_W: usize = 37;
const ODD_H: usize = 23;

/// Measured on RTX 4070 / Vulkan over all 96 cells: worst p99 3.28e-6, max
/// 7.69e-6, on the sRGB tail plane with the chroma plane bound (tone LUT
/// interpolation differs between arms, amplified by the shoulder). Bounds
/// ~2.5x that; an unmeasured driver fails by design.
const PARITY_TOL_P99: f32 = 8e-6;
const PARITY_TOL_MAX: f32 = 2e-5;

fn neutral_ramp(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let t = (y * w + x) as f32 / (w * h - 1) as f32;
            let v = 0.002 + 24.0 * t * t;
            pixels.push([v, v, v]);
        }
    }
    img(pixels, w as u32)
}

/// Colours sitting on and just outside the display cusp of each hue: the band
/// where the per-profile hull decides how much colourfulness survives.
fn cusp_plane(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let reach = 0.7 + 0.9 * y as f32 / (h - 1).max(1) as f32;
        for x in 0..w {
            let hue = x as f32 / w as f32;
            let (r, g, b) = match (hue * 6.0) as u32 {
                0 => (1.0, hue * 6.0, 0.0),
                1 => (2.0 - hue * 6.0, 1.0, 0.0),
                2 => (0.0, 1.0, hue * 6.0 - 2.0),
                3 => (0.0, 4.0 - hue * 6.0, 1.0),
                4 => (hue * 6.0 - 4.0, 0.0, 1.0),
                _ => (1.0, 0.0, 6.0 - hue * 6.0),
            };
            pixels.push([r * reach, g * reach, b * reach]);
        }
    }
    img(pixels, w as u32)
}

/// The highlight tail: values that land on and above the shoulder knee, where
/// the path-to-white acts.
fn tail_plane(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let lift = 2.0 + 30.0 * y as f32 / (h - 1).max(1) as f32;
        for x in 0..w {
            let tint = x as f32 / (w - 1).max(1) as f32;
            pixels.push([lift, lift * (0.15 + 0.85 * tint), lift * (1.0 - 0.9 * tint)]);
        }
    }
    img(pixels, w as u32)
}

/// Saturated primaries and neighbours: single-axis colours the channel key must
/// catch while the J-derived luminance stays below the knee.
fn saturated_primaries(w: usize, h: usize) -> LinearImage {
    const VALUES: [[f32; 3]; 9] = [
        [4.0, 0.0, 0.0],
        [0.0, 4.0, 0.0],
        [0.0, 0.0, 4.0],
        [1.0, 0.05, 0.02],
        [0.02, 1.0, 0.05],
        [0.02, 0.05, 1.0],
        [8.0, 0.5, 0.5],
        [0.5, 8.0, 0.5],
        [0.5, 0.5, 8.0],
    ];
    let pixels: Vec<_> = (0..w * h).map(|i| VALUES[i % VALUES.len()]).collect();
    img(pixels, w as u32)
}

fn classes() -> Vec<(&'static str, LinearImage)> {
    vec![
        ("neutral", neutral_ramp(ODD_W, ODD_H)),
        ("structured", cam_odt_structured(ODD_W, ODD_H)),
        ("danger", cam_odt_danger(ODD_W, ODD_H)),
        ("cusp", cusp_plane(ODD_W, ODD_H)),
        ("tail", tail_plane(ODD_W, ODD_H)),
        ("primaries", saturated_primaries(ODD_W, ODD_H)),
    ]
}

fn curve_states() -> [(&'static str, ToneCurveParams); 2] {
    [
        ("neutral-curve", ToneCurveParams::NEUTRAL),
        (
            "active-curve",
            ToneCurveParams {
                exposure_ev: 0.7,
                contrast: 0.35,
                ..ToneCurveParams::NEUTRAL
            },
        ),
    ]
}

/// The device arm over the whole matrix, one GPU golden per profile: each
/// covers 6 classes x chroma on/off x neutral/active curve x scene/rendered.
#[test]
fn cam_odt_output_gamut_across_profiles_planes_and_curves_gpu_golden() {
    let ctx = harness::require_gpu();
    for (profile, golden) in PROFILES.into_iter().zip(OUTPUT_GAMUT_GPU_GOLDEN) {
        let mut values = Vec::new();
        for (_, params) in curve_states() {
            for rendered in [false, true] {
                let curve = UnifiedToneCurve::build(&params, true).with_rendered_source(rendered);
                for (_, input) in classes() {
                    let chroma: Vec<f32> = (0..input.pixels.len())
                        .map(|i| 0.4 + 1.2 * (i % ODD_W) as f32 / (ODD_W - 1) as f32)
                        .collect();
                    for chroma_plane in [None, Some(chroma.as_slice())] {
                        let mut gpu = input.clone();
                        cam_odt_gpu::apply_linear(ctx, &mut gpu, &curve, chroma_plane, profile)
                            .expect("gpu CAM ODT");
                        values.extend(harness::image_values(&gpu));
                    }
                }
            }
        }
        harness::assert_gpu_golden(profile.token(), values, golden);
    }
}

const OUTPUT_GAMUT_GPU_GOLDEN: [[f64; 2]; 4] = [
    [1.0031122371164085, 0.9183809892620245],
    [1.0116867319538172, 0.9245319202580912],
    [1.0167674347458064, 0.9285989988921366],
    [1.038810468046776, 0.9460961790214935],
];

/// The whole contract in one test (4 profiles x 6 classes x chroma on/off x
/// neutral/active curve x scene/rendered input), so the adapter initialises
/// once.
#[test]
fn cam_odt_output_gamut_across_profiles_planes_and_curves_cpu_parity() {
    let ctx = harness::require_gpu();

    let mut worst_p99 = 0.0_f32;
    let mut worst_max = 0.0_f32;
    let mut worst_cell = String::new();
    let mut cells = 0_usize;

    for (curve_name, params) in curve_states() {
        for rendered in [false, true] {
            let curve = UnifiedToneCurve::build(&params, true).with_rendered_source(rendered);
            for profile in PROFILES {
                for (class, input) in classes() {
                    let chroma: Vec<f32> = (0..input.pixels.len())
                        .map(|i| 0.4 + 1.2 * (i % ODD_W) as f32 / (ODD_W - 1) as f32)
                        .collect();
                    for chroma_plane in [None, Some(chroma.as_slice())] {
                        let mut cpu = input.clone();
                        cam_odt::process_cam_odt_unified_linear_for_profile(
                            &mut cpu.pixels,
                            cpu.width as usize,
                            &curve,
                            chroma_plane,
                            profile,
                        );
                        let mut gpu = input.clone();
                        cam_odt_gpu::apply_linear(ctx, &mut gpu, &curve, chroma_plane, profile)
                            .expect("gpu CAM ODT");

                        let (p99, max) = harness::diff_stats(&cpu, &gpu);
                        let label = format!(
                            "{profile}/{curve_name}/{class}/rendered={rendered}/chroma={}",
                            chroma_plane.is_some(),
                            profile = profile.token()
                        );
                        if max > worst_max {
                            worst_max = max;
                            worst_cell = label.clone();
                        }
                        worst_p99 = worst_p99.max(p99);
                        cells += 1;
                        assert!(
                            p99 <= PARITY_TOL_P99 && max <= PARITY_TOL_MAX,
                            "[gpu-cam-odt-gamut] {label}: p99={p99:.3e} (tol {PARITY_TOL_P99:.1e}), \
                         max={max:.3e} (tol {PARITY_TOL_MAX:.1e})"
                        );
                    }
                }
            }
        }
    }
    println!(
        "[gpu-cam-odt-gamut] {cells} cells: worst p99={worst_p99:.3e} max={worst_max:.3e} ({worst_cell})"
    );
}
