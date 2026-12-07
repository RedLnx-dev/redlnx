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
use palette::{FromColor, Lab, Lch, Srgb, Xyz};
use redlnx_common::{
    ColorDistribution, ExifMetadata, ExposureMetrics, FocusMetrics, HistogramData, ImageDimensions,
    ImageFeatures, SceneType,
};
use std::path::Path;

pub(crate) fn build_luminance_map(pixels: &[u8]) -> Vec<f32> {
    pixels
        .as_chunks::<3>()
        .0
        .iter()
        .map(|chunk| {
            let r = chunk[0] as f32 / 255.0;
            let g = chunk[1] as f32 / 255.0;
            let b = chunk[2] as f32 / 255.0;
            (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0)
        })
        .collect()
}

pub(crate) fn compute_histograms(
    pixels: &[u8],
    luminance: &[f32],
) -> (Vec<u32>, Vec<u32>, Vec<u32>, Vec<u32>) {
    let mut red = vec![0u32; 256];
    let mut green = vec![0u32; 256];
    let mut blue = vec![0u32; 256];
    let mut lum = vec![0u32; 256];

    for (idx, chunk) in pixels.as_chunks::<3>().0.iter().enumerate() {
        let r = chunk[0] as usize;
        let g = chunk[1] as usize;
        let b = chunk[2] as usize;

        red[r] += 1;
        green[g] += 1;
        blue[b] += 1;

        let l = (luminance.get(idx).copied().unwrap_or(0.5) * 255.0).round() as usize;
        lum[l.clamp(0, 255)] += 1;
    }

    (red, green, blue, lum)
}

pub(crate) fn compute_avg_luminosity(luminance: &[f32]) -> f32 {
    if luminance.is_empty() {
        0.5
    } else {
        (luminance.iter().sum::<f32>() / luminance.len() as f32).clamp(0.0, 1.0)
    }
}

pub(crate) fn compute_dynamic_range_from_histogram(hist: &[u32], total: u32) -> f32 {
    if total == 0 || hist.is_empty() {
        return 0.0;
    }

    let low_bin = percentile_bin(hist, total, 0.01);
    let high_bin = percentile_bin(hist, total, 0.99);
    let spread = high_bin.saturating_sub(low_bin) as f32 / 255.0;
    (spread * 12.0).clamp(0.0, 12.0)
}

pub(crate) fn percentile_bin(hist: &[u32], total: u32, percentile: f32) -> usize {
    let threshold = ((total as f32) * percentile).max(1.0) as u32;
    let mut cumulative = 0u32;

    for (idx, value) in hist.iter().enumerate() {
        cumulative = cumulative.saturating_add(*value);
        if cumulative >= threshold {
            return idx;
        }
    }

    hist.len().saturating_sub(1)
}

/// Compute crop bounds that preserve the original aspect ratio after a rotation.
/// Returns normalized (left, top, right, bottom).
pub fn compute_inscribed_crop_bounds(
    width: u32,
    height: u32,
    angle_deg: f32,
) -> (f32, f32, f32, f32) {
    let rad = angle_deg.to_radians().abs();
    let sin_a = rad.sin();
    let cos_a = rad.cos();
    let w = width as f32;
    let h = height as f32;
    let a = w / h;
    let scale = (1.0 / (cos_a + sin_a / a)).min(1.0 / (cos_a + a * sin_a));
    let crop_w = w * scale;
    let crop_h = h * scale;
    let left = (w - crop_w) / (2.0 * w);
    let top = (h - crop_h) / (2.0 * h);
    let right = 1.0 - left;
    let bottom = 1.0 - top;
    (
        left.clamp(0.0, 1.0),
        top.clamp(0.0, 1.0),
        right.clamp(0.0, 1.0),
        bottom.clamp(0.0, 1.0),
    )
}

pub(crate) fn compute_color_distribution(
    pixels: &[u8],
    luminance: &[f32],
    avg_lum: f32,
    width: usize,
    height: usize,
) -> ColorDistribution {
    if pixels.is_empty() {
        return ColorDistribution::default();
    }

    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut sat_sum = 0.0f32;

    let mut lum_mean = 0.0f32;
    let mut lum_m2 = 0.0f32;
    let mut count = 0.0f32;

    // Lab/LCH accumulators
    let mut sum_lab_l = 0.0f32;
    let mut sum_lab_a = 0.0f32;
    let mut sum_lab_b_ch = 0.0f32;
    let mut sum_chroma = 0.0f32;
    let mut sum_hue_sin = 0.0f32;
    let mut sum_hue_cos = 0.0f32;
    let mut skin_lab_count = 0u32;
    let total_pixels = pixels.len() / 3;
    let bright_floor = luminance_percentile(luminance, 0.85).clamp(0.55, 0.90);

    let mut shades_sum_r = 0.0f32;
    let mut shades_sum_g = 0.0f32;
    let mut shades_sum_b = 0.0f32;
    let mut shades_count = 0.0f32;

    let mut neutral_sum_r = 0.0f32;
    let mut neutral_sum_g = 0.0f32;
    let mut neutral_sum_b = 0.0f32;
    let mut neutral_sat_sum = 0.0f32;
    let mut neutral_count = 0u32;

    // Sample ~5000 pixels evenly from the full pixel buffer
    let sample_stride = ((total_pixels as f32) / 5000.0).max(1.0) as usize;

    for (idx, chunk) in pixels.as_chunks::<3>().0.iter().enumerate() {
        let r_u8 = chunk[0];
        let g_u8 = chunk[1];
        let b_u8 = chunk[2];

        let r = r_u8 as f32 / 255.0;
        let g = g_u8 as f32 / 255.0;
        let b = b_u8 as f32 / 255.0;

        sum_r += r_u8 as f32;
        sum_g += g_u8 as f32;
        sum_b += b_u8 as f32;

        let max_c = r.max(g.max(b));
        let min_c = r.min(g.min(b));
        let delta = max_c - min_c;
        let sat = if max_c > 0.0 { delta / max_c } else { 0.0 };
        sat_sum += sat;

        if max_c > 0.04 && max_c < 0.985 {
            shades_sum_r += r.powi(6);
            shades_sum_g += g.powi(6);
            shades_sum_b += b.powi(6);
            shades_count += 1.0;
        }

        let l = luminance.get(idx).copied().unwrap_or(avg_lum);
        count += 1.0;

        let lum_delta = l - lum_mean;
        lum_mean += lum_delta / count;
        lum_m2 += lum_delta * (l - lum_mean);

        // Lab/LCH computation on sampled pixels
        if idx % sample_stride == 0 {
            let srgb = Srgb::new(r, g, b);
            let lab: Lab = Lab::from_color(srgb);
            let lch: Lch = Lch::from_color(lab);

            sum_lab_l += lab.l;
            sum_lab_a += lab.a;
            sum_lab_b_ch += lab.b;
            sum_chroma += lch.chroma;

            // Circular mean of hue angle
            let hue_rad = lch.hue.into_raw_degrees().to_radians();
            sum_hue_sin += hue_rad.sin();
            sum_hue_cos += hue_rad.cos();

            if lab.l >= 55.0
                && lab.l <= 80.0
                && lab.a >= 5.0
                && lab.a <= 25.0
                && lab.b >= 10.0
                && lab.b <= 40.0
            {
                skin_lab_count += 1;
            }

            let hue = lch.hue.into_raw_degrees();
            if is_neutral_patch_candidate(
                r,
                g,
                b,
                l,
                sat,
                bright_floor,
                lab.l,
                lab.a,
                lab.b,
                hue,
                idx,
                width,
                height,
                pixels,
                luminance,
            ) {
                neutral_sum_r += r;
                neutral_sum_g += g;
                neutral_sum_b += b;
                neutral_sat_sum += sat;
                neutral_count += 1;
            }
        }
    }

    let sample_count = count.max(1.0);
    let avg_rgb = [
        sum_r / sample_count,
        sum_g / sample_count,
        sum_b / sample_count,
    ];
    let avg_saturation = (sat_sum / sample_count * 100.0).clamp(0.0, 100.0);

    let lum_variance = if sample_count > 1.0 {
        lum_m2 / (sample_count - 1.0)
    } else {
        0.0
    };
    let contrast = (lum_variance.sqrt() * 200.0).clamp(0.0, 100.0);

    let warmth = (((avg_rgb[0] - avg_rgb[2]) / 255.0) * 100.0).clamp(-100.0, 100.0);
    let tint =
        (((avg_rgb[1] - ((avg_rgb[0] + avg_rgb[2]) * 0.5)) / 255.0) * 100.0).clamp(-100.0, 100.0);

    let lab_samples = ((total_pixels as f32 / sample_stride as f32).ceil()).max(1.0);
    let perceptual_lightness = (sum_lab_l / lab_samples).clamp(0.0, 100.0);
    let avg_chroma = (sum_chroma / lab_samples).clamp(0.0, 100.0);

    // Circular mean for dominant hue
    let mean_sin = sum_hue_sin / lab_samples;
    let mean_cos = sum_hue_cos / lab_samples;
    let dominant_hue = (mean_sin.atan2(mean_cos).to_degrees() + 360.0) % 360.0;

    let skin_tone_score = (skin_lab_count as f32 / lab_samples).clamp(0.0, 1.0);

    // Color cast magnitude: distance of mean Lab a*,b* from neutral gray
    let mean_a = sum_lab_a / lab_samples;
    let mean_b_ch = sum_lab_b_ch / lab_samples;
    let color_cast_magnitude = (mean_a * mean_a + mean_b_ch * mean_b_ch)
        .sqrt()
        .clamp(0.0, 100.0);

    let estimated_cct =
        estimate_cct_from_avg_rgb(avg_rgb[0] / 255.0, avg_rgb[1] / 255.0, avg_rgb[2] / 255.0);

    let (shades_of_gray_cct, shades_of_gray_tint, shades_of_gray_confidence) =
        compute_shades_of_gray_estimate(
            shades_sum_r,
            shades_sum_g,
            shades_sum_b,
            shades_count,
            total_pixels,
            false,
        );

    let (neutral_patch_cct, neutral_patch_tint, neutral_patch_confidence) =
        compute_neutral_patch_estimate(
            neutral_sum_r,
            neutral_sum_g,
            neutral_sum_b,
            neutral_sat_sum,
            neutral_count,
        );
    let (gray_edge_cct, gray_edge_tint, gray_edge_confidence) =
        compute_gray_edge_estimate(&rgb_grid_from_u8_pixels(pixels, width, height, 384), false);

    ColorDistribution {
        avg_rgb,
        avg_saturation,
        avg_brightness: (avg_lum * 100.0).clamp(0.0, 100.0),
        contrast,
        warmth,
        tint,
        perceptual_lightness,
        avg_chroma,
        dominant_hue,
        skin_tone_score,
        color_cast_magnitude,
        estimated_cct,
        raw_linear_cct: 0,
        wb_estimator_version: 1,
        shades_of_gray_cct,
        shades_of_gray_tint,
        shades_of_gray_confidence,
        gray_edge_cct,
        gray_edge_tint,
        gray_edge_confidence,
        neutral_patch_cct,
        neutral_patch_tint,
        neutral_patch_confidence,
        neutral_patch_count: neutral_count,
        // No camera matrix on the 8-bit sRGB path; the raw-linear merge fills
        // it when available.
        camera_neutral_cct: 0,
        camera_neutral_tint: 0.0,
        camera_neutral_confidence: 0.0,
        develop_auto_cct: 0,
        develop_auto_tint: 0.0,
    }
}

pub(crate) fn luminance_percentile(luminance: &[f32], percentile: f32) -> f32 {
    if luminance.is_empty() {
        return 0.0;
    }

    let mut hist = [0u32; 256];
    for value in luminance {
        let idx = (value.clamp(0.0, 1.0) * 255.0).round() as usize;
        hist[idx.min(255)] += 1;
    }

    let target = ((luminance.len() as f32 - 1.0) * percentile.clamp(0.0, 1.0)).round() as u32;
    let mut seen = 0u32;
    for (idx, count) in hist.iter().enumerate() {
        seen += count;
        if seen > target {
            return idx as f32 / 255.0;
        }
    }
    1.0
}

pub(crate) fn compute_shades_of_gray_estimate(
    sum_r: f32,
    sum_g: f32,
    sum_b: f32,
    count: f32,
    total_pixels: usize,
    linear: bool,
) -> (u32, f32, f32) {
    if count < 16.0 || total_pixels == 0 {
        return (0, 0.0, 0.0);
    }

    let inv_p = 1.0 / 6.0;
    let r = (sum_r / count).powf(inv_p).clamp(0.0, 1.0);
    let g = (sum_g / count).powf(inv_p).clamp(0.0, 1.0);
    let b = (sum_b / count).powf(inv_p).clamp(0.0, 1.0);
    let cct = if linear {
        estimate_cct_from_linear_rgb(r, g, b)
    } else {
        estimate_cct_from_avg_rgb(r, g, b)
    };
    if cct == 0 {
        return (0, 0.0, 0.0);
    }

    let tint = wb_math::rgb_tint_estimate(r, g, b);
    let coverage = (count / total_pixels as f32).clamp(0.0, 1.0);
    let confidence = (0.35 + coverage * 0.30).clamp(0.0, 0.65);
    (cct, tint, confidence)
}

pub(crate) fn compute_neutral_patch_estimate(
    sum_r: f32,
    sum_g: f32,
    sum_b: f32,
    sat_sum: f32,
    count: u32,
) -> (u32, f32, f32) {
    if count < 8 {
        return (0, 0.0, 0.0);
    }

    let count_f = count as f32;
    let r = (sum_r / count_f).clamp(0.0, 1.0);
    let g = (sum_g / count_f).clamp(0.0, 1.0);
    let b = (sum_b / count_f).clamp(0.0, 1.0);
    let cct = estimate_cct_from_avg_rgb(r, g, b);
    if cct == 0 {
        return (0, 0.0, 0.0);
    }

    let tint = wb_math::rgb_tint_estimate(r, g, b);
    let avg_sat = sat_sum / count_f;
    let count_confidence = (count_f / 96.0).clamp(0.0, 1.0);
    let chroma_confidence = (1.0 - (avg_sat / 0.32)).clamp(0.15, 1.0);
    let confidence = (count_confidence * chroma_confidence).clamp(0.0, 1.0);
    (cct, tint, confidence)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_weighted_neutral_patch_estimate(
    weighted_sum_r: f32,
    weighted_sum_g: f32,
    weighted_sum_b: f32,
    weight_sum: f32,
    weighted_delta_sum: f32,
    sat_sum: f32,
    count: u32,
    total_samples: usize,
) -> (u32, f32, f32) {
    if count < raw_linear_min_neutral_samples(total_samples) || weight_sum <= 1e-6 {
        return (0, 0.0, 0.0);
    }

    let r = (weighted_sum_r / weight_sum).clamp(0.0, 1.0);
    let g = (weighted_sum_g / weight_sum).clamp(0.0, 1.0);
    let b = (weighted_sum_b / weight_sum).clamp(0.0, 1.0);
    let cct = estimate_cct_from_linear_rgb(r, g, b);
    if cct == 0 {
        return (0, 0.0, 0.0);
    }

    let tint = wb_math::rgb_tint_estimate(r, g, b);
    let count_f = count as f32;
    let avg_sat = sat_sum / count_f;
    let avg_delta = weighted_delta_sum / weight_sum;
    let min_samples = raw_linear_min_neutral_samples(total_samples) as f32;
    let count_confidence = (count_f / (min_samples * 4.0)).clamp(0.0, 1.0);
    let chroma_confidence =
        (1.0 - (avg_delta / RAW_LINEAR_NEUTRAL_DELTA_THRESHOLD)).clamp(0.0, 1.0);
    let saturation_confidence = (1.0 - (avg_sat / RAW_LINEAR_SATURATION_THRESHOLD)).clamp(0.0, 1.0);
    let confidence = (0.25 + count_confidence * 0.35 + chroma_confidence * 0.30)
        * saturation_confidence.max(0.35);

    (cct, tint, confidence.clamp(0.0, 1.0))
}

pub(crate) fn raw_linear_min_neutral_samples(total_samples: usize) -> u32 {
    ((total_samples / 500).clamp(24, 500)) as u32
}

pub(crate) fn compute_raw_linear_wb_estimate(
    frame: &RawLinearFrame,
) -> Option<RawLinearWbEstimate> {
    let samples = frame.collect_rgb_samples(250_000);
    if samples.len() < 16 {
        return None;
    }
    let sample_grid = frame.collect_rgb_sample_grid(384);

    let bright_floor = rgb_sample_luminance_percentile(&samples, 0.85).clamp(0.45, 0.90);
    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut shades_sum_r = 0.0f32;
    let mut shades_sum_g = 0.0f32;
    let mut shades_sum_b = 0.0f32;
    let mut shades_count = 0.0f32;
    let mut neutral_weighted_sum_r = 0.0f32;
    let mut neutral_weighted_sum_g = 0.0f32;
    let mut neutral_weighted_sum_b = 0.0f32;
    let mut neutral_weight_sum = 0.0f32;
    let mut neutral_weighted_delta_sum = 0.0f32;
    let mut neutral_sat_sum = 0.0f32;
    let mut neutral_count = 0u32;

    for [r, g, b] in samples.iter().copied() {
        let r = clean_linear_channel(r);
        let g = clean_linear_channel(g);
        let b = clean_linear_channel(b);
        let max_c = r.max(g.max(b));
        let min_c = r.min(g.min(b));
        let sat = if max_c > 0.0 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);

        sum_r += r;
        sum_g += g;
        sum_b += b;

        if max_c > 0.01 && max_c < 0.985 {
            shades_sum_r += r.powi(6);
            shades_sum_g += g.powi(6);
            shades_sum_b += b.powi(6);
            shades_count += 1.0;
        }

        if let Some((delta, weight)) = raw_linear_neutral_score(r, g, b, lum, sat, bright_floor) {
            neutral_weighted_sum_r += r * weight;
            neutral_weighted_sum_g += g * weight;
            neutral_weighted_sum_b += b * weight;
            neutral_weight_sum += weight;
            neutral_weighted_delta_sum += delta * weight;
            neutral_sat_sum += sat;
            neutral_count += 1;
        }
    }

    let sample_count = samples.len() as f32;
    let estimated_cct = estimate_cct_from_linear_rgb(
        sum_r / sample_count,
        sum_g / sample_count,
        sum_b / sample_count,
    );
    // Frozen projection used by already-trained models, never by the RAW WB estimator.
    let legacy_model_cct = estimate_cct_from_avg_rgb(
        sum_r / sample_count,
        sum_g / sample_count,
        sum_b / sample_count,
    );
    let (shades_of_gray_cct, shades_of_gray_tint, shades_of_gray_confidence) =
        compute_shades_of_gray_estimate(
            shades_sum_r,
            shades_sum_g,
            shades_sum_b,
            shades_count,
            samples.len(),
            true,
        );
    let (neutral_patch_cct, neutral_patch_tint, neutral_patch_confidence) =
        compute_weighted_neutral_patch_estimate(
            neutral_weighted_sum_r,
            neutral_weighted_sum_g,
            neutral_weighted_sum_b,
            neutral_weight_sum,
            neutral_weighted_delta_sum,
            neutral_sat_sum,
            neutral_count,
            samples.len(),
        );
    let (gray_edge_cct, gray_edge_tint, gray_edge_confidence) =
        compute_gray_edge_estimate(&sample_grid, true);

    let (camera_neutral_cct, camera_neutral_tint, camera_neutral_confidence) =
        compute_camera_neutral_estimate(&frame.wb_coeffs, &frame.cam_to_xyz);

    Some(RawLinearWbEstimate {
        estimated_cct,
        legacy_model_cct,
        shades_of_gray_cct,
        shades_of_gray_tint,
        shades_of_gray_confidence: (shades_of_gray_confidence * 1.1).clamp(0.0, 0.75),
        gray_edge_cct,
        gray_edge_tint,
        gray_edge_confidence,
        neutral_patch_cct,
        neutral_patch_tint,
        neutral_patch_confidence,
        neutral_patch_count: neutral_count,
        camera_neutral_cct,
        camera_neutral_tint,
        camera_neutral_confidence,
    })
}
