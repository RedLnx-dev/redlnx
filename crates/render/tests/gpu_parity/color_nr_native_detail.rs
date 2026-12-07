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
// Color-NR detail contracts on a flat-noise/chroma-edge fixture: Detail keeps
// coherent colour structure rather than sensor speckle, both arms consume the
// same decision, and a scaled preview matches native followed by resize.

use redlnx_render::gpu::spatial::nr_gpu;
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::detail::noise_reduction::{self as nr_cpu, SensorNoise};
use redlnx_render::pipeline::LinearImage;

use super::{NR_SYNTH_TOL_MAX, NR_SYNTH_TOL_P99, cnr, harness, nr};

fn color_nr_scene(width: usize, height: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let base = if x < width / 2 {
                [0.62, 0.33, 0.24]
            } else {
                [0.22, 0.39, 0.68]
            };
            let sign = if (x + 3 * y) % 5 < 2 { 1.0 } else { -1.0 };
            let speckle = 0.045 * sign;
            pixels.push([base[0] + speckle, base[1], base[2] - speckle]);
        }
    }
    LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}

fn cbcr(pixel: [f32; 3]) -> (f32, f32) {
    let y = 0.2627 * pixel[0] + 0.6780 * pixel[1] + 0.0593 * pixel[2];
    ((pixel[2] - y) / 1.8814, (pixel[0] - y) / 1.4746)
}

fn flat_residual(image: &LinearImage) -> f32 {
    let w = image.width as usize;
    let mut sum = 0.0;
    let mut samples = 0usize;
    for y in 8..image.height as usize - 8 {
        for x in 8..w / 2 - 16 {
            let center = cbcr(image.pixels[y * w + x]);
            let right = cbcr(image.pixels[y * w + x + 1]);
            sum += (right.0 - center.0).powi(2) + (right.1 - center.1).powi(2);
            samples += 1;
        }
    }
    (sum / samples as f32).sqrt()
}

fn edge_contrast(image: &LinearImage) -> f32 {
    let w = image.width as usize;
    let x = w / 2;
    let mut sum = 0.0;
    let mut samples = 0usize;
    for y in 8..image.height as usize - 8 {
        let left = cbcr(image.pixels[y * w + x - 1]);
        let right = cbcr(image.pixels[y * w + x]);
        sum += ((right.0 - left.0).powi(2) + (right.1 - left.1).powi(2)).sqrt();
        samples += 1;
    }
    sum / samples as f32
}

/// Both arms: Color NR 100 removes the flat chroma speckle even at Detail 52
/// and keeps the coherent chroma edge at every Detail.
fn assert_detail_contract(
    arm: &str,
    input: &LinearImage,
    detail_zero: &LinearImage,
    detail_52: &LinearImage,
) {
    let input_residual = flat_residual(input);
    let output_residual = flat_residual(detail_52);
    let no_detail_edge = edge_contrast(detail_zero);
    let detail_edge = edge_contrast(detail_52);
    println!(
        "[color-nr-golden] {arm}: flat residual {input_residual:.6e}->{output_residual:.6e};          edge detail0={no_detail_edge:.6e} detail52={detail_edge:.6e}"
    );
    assert!(
        output_residual < input_residual * 0.2,
        "{arm}: Color NR 100 must remove flat chroma speckle even at Detail 52"
    );
    // The edge-avoiding stage keeps the edge at every Detail: at least 1.2x the
    // 4.307838e-2 the fine stage alone keeps at Detail 52.
    assert!(
        detail_edge > 4.307838e-2 * 1.2 && no_detail_edge > 4.307838e-2 * 1.2,
        "{arm}: Color NR must keep the coherent chroma edge: detail0={no_detail_edge} detail52={detail_edge}"
    );
}

/// ISO at whose fallback sensor noise the fixture's speckle is many sigmas,
/// i.e. colour texture to keep, since the operator reads detail against it.
const SPECKLE_ISO: u32 = 6400;

fn speckle_noise() -> SensorNoise {
    SensorNoise::for_frame(None, None, Some(SPECKLE_ISO), None)
}

fn gpu_color_nr(input: &LinearImage, detail: i32) -> LinearImage {
    let mut gpu = input.clone();
    nr_gpu::apply_linear(
        harness::require_gpu(),
        &mut gpu,
        &nr(0, 0, 0),
        &cnr(100, detail, 51),
        DetailScale::NATIVE,
        speckle_noise(),
    )
    .expect("GPU Color NR");
    gpu
}

#[test]
fn color_nr_detail_protects_structure_not_flat_speckle_gpu_golden() {
    let input = color_nr_scene(256, 160);
    let detail_zero = gpu_color_nr(&input, 0);
    let detail_52 = gpu_color_nr(&input, 52);
    assert_detail_contract("GPU", &input, &detail_zero, &detail_52);
    harness::assert_gpu_golden(
        "color NR detail 52",
        harness::image_values(&detail_52),
        COLOR_NR_GPU_GOLDEN,
    );
}

const COLOR_NR_GPU_GOLDEN: [f64; 2] = [0.6187183699512363, 0.3034185621633307];

#[test]
fn color_nr_detail_protects_structure_not_flat_speckle_cpu_parity() {
    let input = color_nr_scene(256, 160);
    let luma = nr(0, 0, 0);
    let cpu_color_nr = |detail: i32| {
        let mut cpu = input.clone();
        nr_cpu::apply_scaled_iso(
            &mut cpu,
            &luma,
            &cnr(100, detail, 51),
            DetailScale::NATIVE,
            None,
            None,
            Some(SPECKLE_ISO),
            None,
        );
        cpu
    };
    let detail_zero = cpu_color_nr(0);
    let cpu = cpu_color_nr(52);
    assert_detail_contract("CPU", &input, &detail_zero, &cpu);

    let gpu = gpu_color_nr(&input, 52);
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!("[color-nr-golden] CPU/GPU p99={p99:.6e} max={max:.6e}");
    assert!(
        p99 <= NR_SYNTH_TOL_P99 && max <= NR_SYNTH_TOL_MAX,
        "Color NR local-detail parity exceeded tolerance: p99={p99:.6e} max={max:.6e}"
    );
}
