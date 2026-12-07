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
// Staged CAM/ODT profiling over the same pixels as the fused product transport.
// The highlight-tail census keeps one pre-shoulder selection across tone/chroma,
// gamut compression, and output termination so lost signal cannot be relabelled.

use std::collections::BTreeMap;
use std::time::Instant;

use serde::Serialize;
use wide::f32x8;

use super::*;
use crate::color::{LIN_REC2020_TO_LIN_SRGB, OutputProfile, inv3, mat3_mul_vec3, srgb_decode};

#[derive(Debug, Clone, Serialize)]
pub struct ProfileSample {
    pub rec2020_to_jmh_us: u64,
    pub tone_chroma_us: u64,
    pub gamut_us: u64,
    pub jmh_to_linear_srgb_us: u64,
    pub terminator_us: u64,
    pub staged_total_us: u64,
    pub fused_product_us: u64,
    pub staged_minus_fused_us: i64,
    pub bit_identical: bool,
    pub mismatch_pixels: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IterationBucket {
    pub iterations: u8,
    pub pixels: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Census {
    pub pixels: u64,
    pub gamut_search_pixels: u64,
    pub cusp_iterations: Vec<IterationBucket>,
    pub hue_interval_iterations: Vec<IterationBucket>,
    pub j_nonpositive: u64,
    pub invalid_chroma_or_overlimit: u64,
    pub neutral_chroma_zero: u64,
    pub gamut_stage_identity: u64,
    pub gamut_stage_identity_percent: f64,
    pub neutral_chroma_zero_percent: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WideDelta {
    pub samples: u64,
    pub mean_abs: f64,
    pub p99_abs: f32,
    pub max_abs: f32,
    /// Encoded u16 samples (product formula: clamp + `srgb_encode` + round) that
    /// differ between the scalar-libm reference transport and the product wide
    /// transport, and the worst step size.
    pub u16_mismatch_samples: u64,
    pub u16_max_step: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct HighlightTailStageStats {
    pub luminance_min: f64,
    pub luminance_max: f64,
    pub luminance_variance: f64,
    pub mean_abs_local_luminance_gradient: f64,
    pub chroma_mean: f64,
    pub chroma_variance: f64,
    pub neutral_pixels: u64,
    pub exact_white_pixels: u64,
    pub near_white_pixels: u64,
    pub luminance_correlation_to_pre_odt: f64,
    pub chroma_correlation_to_pre_odt: f64,
    pub luminance_correlation_to_pre_gamut: f64,
    pub chroma_correlation_to_pre_gamut: f64,
    pub max_abs_hue_delta_from_pre_odt: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HighlightTailStages {
    pub selection_pre_shoulder_min: f32,
    pub selected_pixels: u64,
    pub pre_odt: HighlightTailStageStats,
    pub pre_gamut: HighlightTailStageStats,
    pub post_gamut: HighlightTailStageStats,
    pub post_termination: HighlightTailStageStats,
}

pub struct StagedAnalysis {
    pub output: Vec<[f32; 3]>,
    pub highlight_tail: HighlightTailStages,
}

pub fn profile_once(input: &[[f32; 3]], width: usize, tone: &UnifiedToneCurve) -> ProfileSample {
    let mut fused = input.to_vec();
    let started = Instant::now();
    process_cam_odt_unified_linear(&mut fused, width, tone);
    let fused_product_us = started.elapsed().as_micros() as u64;

    let mut staged = input.to_vec();
    let started = Instant::now();
    rec2020_to_jmh(&mut staged, width);
    let rec2020_to_jmh_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    tone_chroma(&mut staged, width, tone);
    let tone_chroma_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    gamut(&mut staged, width);
    let gamut_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    jmh_to_linear_srgb(&mut staged, width);
    let jmh_to_linear_srgb_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    terminate(&mut staged, width);
    let terminator_us = started.elapsed().as_micros() as u64;

    let staged_total_us = rec2020_to_jmh_us
        .saturating_add(tone_chroma_us)
        .saturating_add(gamut_us)
        .saturating_add(jmh_to_linear_srgb_us)
        .saturating_add(terminator_us);
    let mismatch_pixels = staged
        .iter()
        .zip(&fused)
        .filter(|(left, right)| !pixel_bits_equal(left, right))
        .count() as u64;
    ProfileSample {
        rec2020_to_jmh_us,
        tone_chroma_us,
        gamut_us,
        jmh_to_linear_srgb_us,
        terminator_us,
        staged_total_us,
        fused_product_us,
        staged_minus_fused_us: staged_total_us as i64 - fused_product_us as i64,
        bit_identical: mismatch_pixels == 0,
        mismatch_pixels,
    }
}

pub fn census(input: &[[f32; 3]], width: usize, tone: &UnifiedToneCurve) -> Census {
    let mut pixels = input.to_vec();
    rec2020_to_jmh(&mut pixels, width);
    tone_chroma(&mut pixels, width, tone);
    let mut cusp = BTreeMap::<u8, u64>::new();
    let mut hue = BTreeMap::<u8, u64>::new();
    let mut gamut_search_pixels = 0_u64;
    let mut j_nonpositive = 0_u64;
    let mut invalid_chroma_or_overlimit = 0_u64;
    let mut neutral_chroma_zero = 0_u64;
    let mut gamut_stage_identity = 0_u64;
    for pixel in &pixels {
        let (j, m, h) = (pixel[0], pixel[1], pixel[2]);
        if j <= 0.0 {
            j_nonpositive += 1;
        } else if m < 0.0 || j > LIMIT_J_MAX {
            invalid_chroma_or_overlimit += 1;
        } else {
            gamut_search_pixels += 1;
            *cusp.entry(cusp_iterations(h)).or_default() += 1;
            *hue.entry(hue_interval_iterations(h)).or_default() += 1;
        }
        if m == 0.0 {
            neutral_chroma_zero += 1;
        }
        if pixel_bits_equal(pixel, &gamut_compress_fwd(*pixel, srgb_limit())) {
            gamut_stage_identity += 1;
        }
    }
    let count = pixels.len() as u64;
    Census {
        pixels: count,
        gamut_search_pixels,
        cusp_iterations: buckets(cusp),
        hue_interval_iterations: buckets(hue),
        j_nonpositive,
        invalid_chroma_or_overlimit,
        neutral_chroma_zero,
        gamut_stage_identity,
        gamut_stage_identity_percent: percent(gamut_stage_identity, count),
        neutral_chroma_zero_percent: percent(neutral_chroma_zero, count),
    }
}

pub fn staged_analysis(
    input: &[[f32; 3]],
    width: usize,
    tone: &UnifiedToneCurve,
) -> StagedAnalysis {
    let mut stages = input.to_vec();
    rec2020_to_jmh(&mut stages, width);
    let selected = stages
        .iter()
        .map(|pixel| tone.eval(j_to_y(pixel[0]) / REF_LUMINANCE).0 / REF_LUMINANCE >= SHOULDER_KNEE)
        .collect::<Vec<_>>();
    let pre_odt = jmh_observations(&stages);

    tone_chroma(&mut stages, width, tone);
    let pre_gamut = jmh_observations(&stages);
    gamut(&mut stages, width);
    let post_gamut = jmh_observations(&stages);
    jmh_to_linear_srgb(&mut stages, width);
    terminate(&mut stages, width);
    let post_termination = output_observations(&stages);

    let highlight_tail = HighlightTailStages {
        selection_pre_shoulder_min: SHOULDER_KNEE,
        selected_pixels: selected.iter().filter(|&&value| value).count() as u64,
        pre_odt: tail_stage_stats(&pre_odt, &pre_odt, &pre_gamut, &selected, width),
        pre_gamut: tail_stage_stats(&pre_gamut, &pre_odt, &pre_gamut, &selected, width),
        post_gamut: tail_stage_stats(&post_gamut, &pre_odt, &pre_gamut, &selected, width),
        post_termination: tail_stage_stats(
            &post_termination,
            &pre_odt,
            &pre_gamut,
            &selected,
            width,
        ),
    };
    StagedAnalysis {
        output: stages,
        highlight_tail,
    }
}

#[derive(Clone, Copy)]
struct StageObservation {
    luminance: f64,
    chroma: f64,
    hue: f64,
    exact_white: bool,
    near_white: bool,
}

fn jmh_observations(pixels: &[[f32; 3]]) -> Vec<StageObservation> {
    let near_white = f64::from(srgb_decode(250.0 / 255.0));
    pixels
        .iter()
        .map(|pixel| {
            let luminance = f64::from(j_to_y(pixel[0]) / REF_LUMINANCE);
            let chroma = f64::from(pixel[1].max(0.0));
            let exact_white = luminance >= 1.0 && chroma <= 1e-6;
            StageObservation {
                luminance,
                chroma,
                hue: f64::from(pixel[2]),
                exact_white,
                near_white: !exact_white && luminance >= near_white,
            }
        })
        .collect()
}

fn output_observations(pixels: &[[f32; 3]]) -> Vec<StageObservation> {
    let srgb_to_rec2020 = inv3(&LIN_REC2020_TO_LIN_SRGB).expect("sRGB matrix is invertible");
    let near_white = srgb_decode(250.0 / 255.0);
    pixels
        .iter()
        .map(|&pixel| {
            let rec2020 = mat3_mul_vec3(&srgb_to_rec2020, pixel);
            let jmh = linear_rec2020_to_jmh(rec2020[0], rec2020[1], rec2020[2]);
            let exact_white = pixel.iter().all(|&channel| channel == 1.0);
            StageObservation {
                luminance: f64::from(j_to_y(jmh[0]) / REF_LUMINANCE),
                chroma: f64::from(jmh[1].max(0.0)),
                hue: f64::from(jmh[2]),
                exact_white,
                near_white: !exact_white && pixel.iter().all(|&channel| channel >= near_white),
            }
        })
        .collect()
}

fn tail_stage_stats(
    stage: &[StageObservation],
    pre_odt: &[StageObservation],
    pre_gamut: &[StageObservation],
    selected: &[bool],
    width: usize,
) -> HighlightTailStageStats {
    let indices = selected
        .iter()
        .enumerate()
        .filter_map(|(index, &selected)| selected.then_some(index))
        .collect::<Vec<_>>();
    let luminance = indices
        .iter()
        .map(|&index| stage[index].luminance)
        .collect::<Vec<_>>();
    let chroma = indices
        .iter()
        .map(|&index| stage[index].chroma)
        .collect::<Vec<_>>();
    let pre_luminance = indices
        .iter()
        .map(|&index| pre_gamut[index].luminance)
        .collect::<Vec<_>>();
    let pre_chroma = indices
        .iter()
        .map(|&index| pre_gamut[index].chroma)
        .collect::<Vec<_>>();
    let pre_odt_luminance = indices
        .iter()
        .map(|&index| pre_odt[index].luminance)
        .collect::<Vec<_>>();
    let pre_odt_chroma = indices
        .iter()
        .map(|&index| pre_odt[index].chroma)
        .collect::<Vec<_>>();
    let mean_abs_local_luminance_gradient = local_gradient(stage, selected, width);
    let max_abs_hue_delta_from_pre_odt = indices
        .iter()
        .filter(|&&index| stage[index].chroma > 1e-6 && pre_odt[index].chroma > 1e-6)
        .map(|&index| {
            ((stage[index].hue - pre_odt[index].hue + 180.0).rem_euclid(360.0) - 180.0).abs()
        })
        .fold(0.0, f64::max);
    HighlightTailStageStats {
        luminance_min: luminance.iter().copied().reduce(f64::min).unwrap_or(0.0),
        luminance_max: luminance.iter().copied().reduce(f64::max).unwrap_or(0.0),
        luminance_variance: variance(&luminance),
        mean_abs_local_luminance_gradient,
        chroma_mean: mean(&chroma),
        chroma_variance: variance(&chroma),
        neutral_pixels: indices
            .iter()
            .filter(|&&index| stage[index].chroma <= 1e-6)
            .count() as u64,
        exact_white_pixels: indices
            .iter()
            .filter(|&&index| stage[index].exact_white)
            .count() as u64,
        near_white_pixels: indices
            .iter()
            .filter(|&&index| stage[index].near_white)
            .count() as u64,
        luminance_correlation_to_pre_odt: correlation(&luminance, &pre_odt_luminance),
        chroma_correlation_to_pre_odt: correlation(&chroma, &pre_odt_chroma),
        luminance_correlation_to_pre_gamut: correlation(&luminance, &pre_luminance),
        chroma_correlation_to_pre_gamut: correlation(&chroma, &pre_chroma),
        max_abs_hue_delta_from_pre_odt,
    }
}

fn local_gradient(stage: &[StageObservation], selected: &[bool], width: usize) -> f64 {
    let width = width.max(1);
    let mut sum = 0.0;
    let mut edges = 0_u64;
    for index in 0..stage.len() {
        if !selected[index] {
            continue;
        }
        if index % width != 0 && selected[index - 1] {
            sum += (stage[index].luminance - stage[index - 1].luminance).abs();
            edges += 1;
        }
        if index >= width && selected[index - width] {
            sum += (stage[index].luminance - stage[index - width].luminance).abs();
            edges += 1;
        }
    }
    if edges == 0 { 0.0 } else { sum / edges as f64 }
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

fn variance(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let average = mean(values);
    values
        .iter()
        .map(|value| (value - average).powi(2))
        .sum::<f64>()
        / values.len() as f64
}

fn correlation(left: &[f64], right: &[f64]) -> f64 {
    if left.is_empty() || left.len() != right.len() {
        return 0.0;
    }
    let left_mean = mean(left);
    let right_mean = mean(right);
    let mut covariance = 0.0;
    let mut left_sum_sq = 0.0;
    let mut right_sum_sq = 0.0;
    for (&left, &right) in left.iter().zip(right) {
        let left = left - left_mean;
        let right = right - right_mean;
        covariance += left * right;
        left_sum_sq += left * left;
        right_sum_sq += right * right;
    }
    let denominator = (left_sum_sq * right_sum_sq).sqrt();
    if denominator == 0.0 {
        if left == right { 1.0 } else { 0.0 }
    } else {
        covariance / denominator
    }
}

pub fn wide_delta(input: &[[f32; 3]], width: usize, tone: &UnifiedToneCurve) -> WideDelta {
    let mut reference = input.to_vec();
    rec2020_to_jmh(&mut reference, width);
    let mut candidate = reference.clone();
    tone_chroma_scalar(&mut reference, width, tone);
    tone_chroma(&mut candidate, width, tone);
    gamut_scalar(&mut reference, width);
    gamut(&mut candidate, width);
    jmh_to_linear_srgb(&mut reference, width);
    jmh_to_linear_srgb(&mut candidate, width);

    let quantize = |value: f32| {
        (srgb_encode(value.clamp(0.0, 1.0)) * 65535.0)
            .round()
            .clamp(0.0, 65535.0) as u16
    };
    let mut u16_mismatch_samples = 0_u64;
    let mut u16_max_step = 0_u16;
    for (left, right) in reference.iter().zip(&candidate) {
        for channel in 0..3 {
            let a = quantize(left[channel]);
            let b = quantize(right[channel]);
            if a != b {
                u16_mismatch_samples += 1;
                u16_max_step = u16_max_step.max(a.abs_diff(b));
            }
        }
    }

    let mut deltas = reference
        .iter()
        .zip(&candidate)
        .flat_map(|(left, right)| {
            std::array::from_fn::<_, 3, _>(|channel| (left[channel] - right[channel]).abs())
        })
        .collect::<Vec<_>>();
    deltas.sort_unstable_by(f32::total_cmp);
    let sum = deltas.iter().map(|&delta| f64::from(delta)).sum::<f64>();
    let samples = deltas.len();
    if samples == 0 {
        return WideDelta {
            samples: 0,
            mean_abs: 0.0,
            p99_abs: 0.0,
            max_abs: 0.0,
            u16_mismatch_samples: 0,
            u16_max_step: 0,
        };
    }
    WideDelta {
        samples: samples as u64,
        mean_abs: sum / samples as f64,
        p99_abs: deltas[(samples * 99).div_ceil(100) - 1],
        max_abs: deltas[samples - 1],
        u16_mismatch_samples,
        u16_max_step,
    }
}

fn rec2020_to_jmh(pixels: &mut [[f32; 3]], width: usize) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for chunk in row.chunks_mut(8) {
            let n = chunk.len();
            let (rr, gg, bb) = padded_channels(chunk);
            let (j, m, h) =
                linear_rec2020_to_jmh_x8(f32x8::from(rr), f32x8::from(gg), f32x8::from(bb));
            let (j, m, h) = (j.to_array(), m.to_array(), h.to_array());
            for i in 0..n {
                chunk[i] = [j[i], m[i], h[i]];
            }
        }
    });
}

fn tone_chroma(pixels: &mut [[f32; 3]], width: usize, tone: &UnifiedToneCurve) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for chunk in row.chunks_mut(8) {
            let n = chunk.len();
            let (j, m, h) = padded_channels(chunk);
            let (j, m, h) = tonemap_and_compress_unified_x8(
                f32x8::from(j),
                f32x8::from(m),
                f32x8::from(h),
                TUNING_REDLNX,
                tone,
                srgb_limit(),
            );
            let (j, m, h) = (j.to_array(), m.to_array(), h.to_array());
            for i in 0..n {
                chunk[i] = [j[i], m[i], h[i]];
            }
        }
    });
}

fn tone_chroma_scalar(pixels: &mut [[f32; 3]], width: usize, tone: &UnifiedToneCurve) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for pixel in row {
            *pixel = tonemap_and_compress_unified(*pixel, TUNING_REDLNX, tone, srgb_limit());
        }
    });
}

fn gamut(pixels: &mut [[f32; 3]], width: usize) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for chunk in row.chunks_mut(8) {
            let n = chunk.len();
            let (j, m, h) = padded_channels(chunk);
            let (j, m, h) =
                gamut_compress_fwd_x8(f32x8::from(j), f32x8::from(m), f32x8::from(h), srgb_limit());
            let (j, m, h) = (j.to_array(), m.to_array(), h.to_array());
            for i in 0..n {
                chunk[i] = [j[i], m[i], h[i]];
            }
        }
    });
}

fn gamut_scalar(pixels: &mut [[f32; 3]], width: usize) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for pixel in row {
            *pixel = gamut_compress_fwd(*pixel, srgb_limit());
        }
    });
}

fn jmh_to_linear_srgb(pixels: &mut [[f32; 3]], width: usize) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for chunk in row.chunks_mut(8) {
            let n = chunk.len();
            let (j, m, h) = padded_channels(chunk);
            let (r, g, b) = jmh_to_linear_output_x8(
                f32x8::from(j),
                f32x8::from(m),
                f32x8::from(h),
                srgb_limit(),
            );
            let (r, g, b) = (r.to_array(), g.to_array(), b.to_array());
            for i in 0..n {
                chunk[i] = [r[i], g[i], b[i]];
            }
        }
    });
}

fn terminate(pixels: &mut [[f32; 3]], width: usize) {
    pixels.par_chunks_mut(width.max(1)).for_each(|row| {
        for pixel in row {
            *pixel = [
                pixel[0].clamp(0.0, 1.0),
                pixel[1].clamp(0.0, 1.0),
                pixel[2].clamp(0.0, 1.0),
            ];
        }
    });
}

fn padded_channels(chunk: &[[f32; 3]]) -> ([f32; 8], [f32; 8], [f32; 8]) {
    let mut first = [0.0; 8];
    let mut second = [0.0; 8];
    let mut third = [0.0; 8];
    for i in 0..8 {
        let pixel = chunk[if i < chunk.len() { i } else { 0 }];
        first[i] = pixel[0];
        second[i] = pixel[1];
        third[i] = pixel[2];
    }
    (first, second, third)
}

fn pixel_bits_equal(left: &[f32; 3], right: &[f32; 3]) -> bool {
    left.iter()
        .zip(right)
        .all(|(left, right)| left.to_bits() == right.to_bits())
}

fn buckets(values: BTreeMap<u8, u64>) -> Vec<IterationBucket> {
    values
        .into_iter()
        .map(|(iterations, pixels)| IterationBucket { iterations, pixels })
        .collect()
}

/// The audit walks the shipped display path, which closes on sRGB.
fn srgb_limit() -> &'static OdtLimitProfile {
    OdtLimitProfile::for_output(OutputProfile::Srgb)
}

fn cusp_iterations(h: f32) -> u8 {
    let mut low_i: i32 = 0;
    let mut high_i: i32 = 1 + 360;
    let mut i: i32 = hue_position_in_uniform_table(h, 360) as i32 + 1;
    let mut iterations = 0;
    while low_i + 1 < high_i {
        iterations += 1;
        if h > srgb_limit().cusps[i as usize][2] {
            low_i = i;
        } else {
            high_i = i;
        }
        i = (low_i + high_i) / 2;
    }
    iterations
}

fn hue_interval_iterations(h: f32) -> u8 {
    let i0 = 1 + hue_position_in_uniform_table(h, 362) as i32;
    let range = srgb_limit().hue_linearity_search_range;
    let mut i_lo: i32 = 1.max(i0 + range[0]);
    let mut i_hi: i32 = (1 + 360).min(i0 + range[1]);
    let mut i = i0;
    let mut iterations = 0;
    while i_lo + 1 < i_hi {
        iterations += 1;
        if h > srgb_limit().hues[i as usize] {
            i_lo = i;
        } else {
            i_hi = i;
        }
        i = (i_lo + i_hi) / 2;
    }
    iterations
}

fn percent(value: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        value as f64 * 100.0 / total as f64
    }
}
