#![allow(unused_imports)]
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

//! Split from raw_processor.rs for maintainability (behaviour/API-neutral).

use super::*;
use image::{GrayImage, Luma};
use palette::{FromColor, Lab, Lch, Srgb, Xyz, convert::FromColorUnclamped};
use redlnx_common::{
    ColorDistribution, ExifMetadata, ExposureMetrics, FocusMetrics, HistogramData, ImageDimensions,
    ImageFeatures, SceneType,
};
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub(crate) fn is_neutral_patch_candidate(
    r: f32,
    g: f32,
    b: f32,
    luminance: f32,
    saturation: f32,
    bright_floor: f32,
    lab_l: f32,
    lab_a: f32,
    lab_b: f32,
    hue: f32,
    idx: usize,
    width: usize,
    height: usize,
    pixels: &[u8],
    luminance_map: &[f32],
) -> bool {
    let max_c = r.max(g.max(b));
    let min_c = r.min(g.min(b));
    if luminance < bright_floor || !(0.35..=0.98).contains(&max_c) || min_c < 0.18 {
        return false;
    }
    if saturation > 0.32 {
        return false;
    }

    let log_rg = ((r + 1e-4) / (g + 1e-4)).ln().abs();
    let log_bg = ((b + 1e-4) / (g + 1e-4)).ln().abs();
    if log_rg > 0.55 || log_bg > 0.55 {
        return false;
    }

    if is_skin_like_lab(lab_l, lab_a, lab_b)
        || is_foliage_like(hue, saturation, r, g, b)
        || is_blue_sky_like(hue, saturation, r, g, b)
    {
        return false;
    }

    is_local_patch_stable(idx, width, height, pixels, luminance_map)
}

pub(crate) fn is_skin_like_lab(l: f32, a: f32, b: f32) -> bool {
    (45.0..=85.0).contains(&l) && (4.0..=28.0).contains(&a) && (8.0..=44.0).contains(&b)
}

pub(crate) fn is_foliage_like(hue: f32, saturation: f32, r: f32, g: f32, b: f32) -> bool {
    (80.0..=155.0).contains(&hue) && saturation > 0.12 && g > r * 1.04 && g > b * 1.04
}

pub(crate) fn is_blue_sky_like(hue: f32, saturation: f32, r: f32, g: f32, b: f32) -> bool {
    (185.0..=255.0).contains(&hue) && saturation > 0.10 && b > r * 1.06 && b > g * 1.02
}

pub(crate) fn is_local_patch_stable(
    idx: usize,
    width: usize,
    height: usize,
    pixels: &[u8],
    luminance: &[f32],
) -> bool {
    if width < 3 || height < 3 || idx >= luminance.len() {
        return true;
    }

    let x = idx % width;
    let y = idx / width;
    if x == 0 || y == 0 || x + 1 >= width || y + 1 >= height {
        return false;
    }

    let center_l = luminance[idx];
    let center_rgb = pixel_rgb01(pixels, idx);
    let neighbors = [idx - 1, idx + 1, idx - width, idx + width];
    let mut lum_delta = 0.0f32;
    let mut rgb_delta = 0.0f32;

    for neighbor in neighbors {
        lum_delta += (luminance.get(neighbor).copied().unwrap_or(center_l) - center_l).abs();
        let neighbor_rgb = pixel_rgb01(pixels, neighbor);
        rgb_delta += ((neighbor_rgb.0 - center_rgb.0).abs()
            + (neighbor_rgb.1 - center_rgb.1).abs()
            + (neighbor_rgb.2 - center_rgb.2).abs())
            / 3.0;
    }

    lum_delta / 4.0 <= 0.12 && rgb_delta / 4.0 <= 0.16
}

pub(crate) fn pixel_rgb01(pixels: &[u8], idx: usize) -> (f32, f32, f32) {
    let base = idx.saturating_mul(3);
    if base + 2 >= pixels.len() {
        return (0.0, 0.0, 0.0);
    }
    (
        pixels[base] as f32 / 255.0,
        pixels[base + 1] as f32 / 255.0,
        pixels[base + 2] as f32 / 255.0,
    )
}

/// Estimate the correlated color temperature (CCT) from an encoded sRGB colour
/// using McCamy's chromaticity approximation.
///
/// Steps:
/// 1. Convert sRGB → CIE XYZ via palette.
/// 2. Compute chromaticity coordinates x, y.
/// 3. Apply McCamy's formula: n = (x − 0.3320) / (0.1858 − y),
///    CCT = 449·n³ + 3525·n² + 6823.3·n + 5520.33.
/// 4. Clamp result to [2000, 15000] K; return 0 for degenerate inputs.
pub(crate) fn estimate_cct_from_avg_rgb(r: f32, g: f32, b: f32) -> u32 {
    let srgb = Srgb::new(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let xyz: Xyz = Xyz::from_color(srgb);
    estimate_cct_from_xyz(xyz)
}

pub(crate) fn estimate_cct_from_linear_rgb(r: f32, g: f32, b: f32) -> u32 {
    if [r, g, b].iter().any(|v| !v.is_finite() || *v < 0.0) {
        return 0;
    }
    // Preserve chromaticity above unit exposure; bounded conversion clips XYZ.
    estimate_cct_from_xyz(Xyz::from_color_unclamped(palette::LinSrgb::new(r, g, b)))
}

fn estimate_cct_from_xyz(xyz: Xyz) -> u32 {
    let sum = xyz.x + xyz.y + xyz.z;
    if sum < 1e-6 {
        return 0;
    }

    let cx = xyz.x / sum;
    let cy = xyz.y / sum;

    let Some(cct) = wb_math::mccamy_cct(cx, cy) else {
        return 0;
    };

    cct.clamp(2000.0, 15000.0).round() as u32
}

pub(crate) fn compute_exposure_metrics(
    histogram: &[u32],
    total_pixels: u32,
    avg_lum: f32,
) -> ExposureMetrics {
    if total_pixels == 0 || histogram.is_empty() {
        return ExposureMetrics::default();
    }

    let shadow_clip_count: u32 = histogram.iter().take(5).sum();
    let highlight_clip_count: u32 = histogram.iter().skip(251).sum();

    let shadow_clipping =
        (shadow_clip_count as f32 / total_pixels as f32 * 100.0).clamp(0.0, 100.0);
    let highlight_clipping =
        (highlight_clip_count as f32 / total_pixels as f32 * 100.0).clamp(0.0, 100.0);

    ExposureMetrics {
        exposure_value: ((avg_lum - 0.5) * 4.0).clamp(-2.5, 2.5),
        shadow_clipping,
        highlight_clipping,
        shadow_detail: (100.0 - shadow_clipping * 1.4).clamp(0.0, 100.0),
        highlight_detail: (100.0 - highlight_clipping * 1.4).clamp(0.0, 100.0),
        midtone_balance: ((avg_lum - 0.5) * 2.0).clamp(-1.0, 1.0),
    }
}

pub(crate) fn compute_sharpness(luminance: &[f32], width: usize, height: usize) -> f32 {
    if width < 2 || height < 2 || luminance.len() < width.saturating_mul(height) {
        return 50.0;
    }

    let mut gradient_sum = 0.0f32;
    let mut samples = 0u64;

    for y in 0..(height - 1) {
        for x in 0..(width - 1) {
            let idx = y * width + x;
            let center = luminance[idx];
            let gx = (luminance[idx + 1] - center).abs();
            let gy = (luminance[idx + width] - center).abs();
            gradient_sum += gx + gy;
            samples += 2;
        }
    }

    if samples == 0 {
        return 50.0;
    }

    ((gradient_sum / samples as f32) * 220.0).clamp(0.0, 100.0)
}

pub(crate) fn estimate_noise_level(luminance: &[f32], width: usize, height: usize) -> f32 {
    if width < 3 || height < 3 || luminance.len() < width.saturating_mul(height) {
        return 0.0;
    }

    let mut residual_sum = 0.0f32;
    let mut samples = 0u64;

    for y in 1..(height - 1) {
        for x in 1..(width - 1) {
            let idx = y * width + x;
            let center = luminance[idx];
            let neighborhood = (luminance[idx - 1]
                + luminance[idx + 1]
                + luminance[idx - width]
                + luminance[idx + width])
                * 0.25;
            let residual = (center - neighborhood).abs();
            let weight = if center < 0.35 { 1.35 } else { 1.0 };
            residual_sum += residual * weight;
            samples += 1;
        }
    }

    if samples == 0 {
        return 0.0;
    }

    ((residual_sum / samples as f32) * 280.0).clamp(0.0, 100.0)
}
