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
// Measures and rotates hue inside one user-selected mask in Rec.2020 Oklab.
// Fixed admission and abstention policies keep the correction conservative.
// The operator does not detect skin, infer an illuminant, or change Oklab L/C.

use rayon::prelude::*;
use redlnx_common::utils::smoothstep;

use crate::oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb};
use crate::pipeline::LinearImage;

pub(crate) const SKIN_AXIS_A: f32 = 0.675_6;
pub(crate) const SKIN_AXIS_B: f32 = 0.737_3;
pub(crate) const SKIN_ACCEPT_COS: f32 = 0.857;
pub(crate) const DEADBAND_DEG: f32 = 5.0;
pub(crate) const CLOUD_INNER_DEG: f32 = 12.0;
pub(crate) const CLOUD_OUTER_DEG: f32 = 25.0;
pub const MASK_MEMBERSHIP_FLOOR: f32 = 0.5;
pub(crate) const CHROMA_FLOOR: f32 = 0.012;
pub(crate) const MIN_SKIN_FRACTION: f32 = 0.02;
pub const MIN_SKIN_SAMPLES: usize = 256;
pub(crate) const ABSTAIN_CHROMA: f32 = 0.16;
pub(crate) const ABSTAIN_DEVIATION_DEG: f32 = 25.0;
pub const MAX_ROTATION_DEG: f32 = 12.0;
const ON: f32 = 0.5;

/// Whether the selected colour cloud may be corrected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinToneVerdict {
    Ready,
    AbstainedCreativeLight,
    InsufficientSkin,
}

/// Robust statistics for the admitted pixels in one selection.
#[derive(Debug, Clone, Copy)]
pub struct SkinToneAnalysis {
    pub verdict: SkinToneVerdict,
    pub skin_fraction: f32,
    pub sample_count: usize,
    pub median_hue_deg: f32,
    pub median_chroma: f32,
    pub deviation_deg: f32,
}

/// Fixed centre of the admitted skin-hue wedge in Oklab degrees.
pub fn skin_line_deg() -> f32 {
    SKIN_AXIS_B.atan2(SKIN_AXIS_A).to_degrees()
}

/// Measure the selected colour cloud without modifying the image.
pub fn analyze(image: &LinearImage, weights: &[f32]) -> SkinToneAnalysis {
    let line = skin_line_deg();
    if image.pixels.len() != weights.len() {
        return insufficient_analysis(line);
    }

    let (selected, samples) = image
        .pixels
        .par_iter()
        .zip(weights.par_iter())
        .fold(
            || (0_usize, Vec::new()),
            |(mut selected, mut samples), (pixel, &weight)| {
                if weight.is_finite()
                    && weight >= MASK_MEMBERSHIP_FLOOR
                    && pixel.iter().all(|channel| channel.is_finite())
                {
                    selected += 1;
                    if let Some(sample) = admitted_sample(*pixel) {
                        samples.push(sample);
                    }
                }
                (selected, samples)
            },
        )
        .reduce(
            || (0_usize, Vec::new()),
            |(left_count, mut left), (right_count, mut right)| {
                left.append(&mut right);
                (left_count + right_count, left)
            },
        );

    let sample_count = samples.len();
    let skin_fraction = if selected == 0 {
        0.0
    } else {
        sample_count as f32 / selected as f32
    };
    if sample_count < MIN_SKIN_SAMPLES || skin_fraction < MIN_SKIN_FRACTION {
        return SkinToneAnalysis {
            skin_fraction,
            sample_count,
            ..insufficient_analysis(line)
        };
    }

    let (mut hues, mut chromas): (Vec<_>, Vec<_>) = samples.into_iter().unzip();
    let median_hue_deg = plain_median(&mut hues);
    let median_chroma = plain_median(&mut chromas);
    let deviation_deg = median_hue_deg - line;
    let verdict = if median_chroma > ABSTAIN_CHROMA || deviation_deg.abs() > ABSTAIN_DEVIATION_DEG {
        SkinToneVerdict::AbstainedCreativeLight
    } else {
        SkinToneVerdict::Ready
    };
    SkinToneAnalysis {
        verdict,
        skin_fraction,
        sample_count,
        median_hue_deg,
        median_chroma,
        deviation_deg,
    }
}

/// The hue rotation `apply` would give the cloud `analysis` measured at
/// `amount`; zero on a refusal and inside the deadband.
pub fn planned_rotation_deg(analysis: &SkinToneAnalysis, amount: f32) -> f32 {
    if analysis.verdict != SkinToneVerdict::Ready || !amount.is_finite() || amount <= ON {
        return 0.0;
    }
    correction_rotation_deg(analysis.deviation_deg, amount)
}

/// Apply a mask-weighted hue correction, preserving bit identity on refusal.
pub fn apply(image: &mut LinearImage, weights: &[f32], amount: f32) {
    if !amount.is_finite() || amount <= ON || image.pixels.len() != weights.len() {
        return;
    }
    let analysis = analyze(image, weights);
    if analysis.verdict != SkinToneVerdict::Ready {
        return;
    }
    let rotation_deg = correction_rotation_deg(analysis.deviation_deg, amount);
    if rotation_deg == 0.0 {
        return;
    }

    let rotation = rotation_deg.to_radians();
    let median_hue = analysis.median_hue_deg.to_radians();
    let median_axis = [median_hue.cos(), median_hue.sin()];
    let inner_cos = CLOUD_INNER_DEG.to_radians().cos();
    let outer_cos = CLOUD_OUTER_DEG.to_radians().cos();
    image
        .pixels
        .par_iter_mut()
        .zip(weights.par_iter())
        .for_each(|(pixel, &weight)| {
            if !weight.is_finite()
                || weight <= 1e-4
                || !pixel.iter().all(|channel| channel.is_finite())
            {
                return;
            }
            let lab = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
            if !lab.iter().all(|channel| channel.is_finite()) {
                return;
            }
            let (a, b) = (lab[1], lab[2]);
            let chroma = (a * a + b * b).sqrt();
            if !chroma.is_finite() || chroma < CHROMA_FLOOR {
                return;
            }
            let cos_axis = ((a * SKIN_AXIS_A + b * SKIN_AXIS_B) / chroma).clamp(-1.0, 1.0);
            if cos_axis < SKIN_ACCEPT_COS {
                return;
            }
            let cos_cloud = ((a * median_axis[0] + b * median_axis[1]) / chroma).clamp(-1.0, 1.0);
            let membership = smoothstep(outer_cos, inner_cos, cos_cloud);
            if membership <= 0.0 {
                return;
            }
            let angle = rotation * membership * weight.clamp(0.0, 1.0);
            let (sin, cos) = angle.sin_cos();
            let rgb = oklab_to_linear_rgb(lab[0], a * cos - b * sin, a * sin + b * cos);
            *pixel = rgb;
        });
}

fn admitted_sample(pixel: [f32; 3]) -> Option<(f32, f32)> {
    let lab = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
    if !lab.iter().all(|channel| channel.is_finite()) {
        return None;
    }
    let chroma = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    if !chroma.is_finite() || chroma < CHROMA_FLOOR {
        return None;
    }
    let cos_angle = ((lab[1] * SKIN_AXIS_A + lab[2] * SKIN_AXIS_B) / chroma).clamp(-1.0, 1.0);
    (cos_angle >= SKIN_ACCEPT_COS).then(|| (lab[2].atan2(lab[1]).to_degrees(), chroma))
}

fn correction_rotation_deg(deviation_deg: f32, amount: f32) -> f32 {
    let excess = deviation_deg.signum() * (deviation_deg.abs() - DEADBAND_DEG).max(0.0);
    (-excess * amount.clamp(0.0, 100.0) / 100.0).clamp(-MAX_ROTATION_DEG, MAX_ROTATION_DEG)
}

fn insufficient_analysis(line: f32) -> SkinToneAnalysis {
    SkinToneAnalysis {
        verdict: SkinToneVerdict::InsufficientSkin,
        skin_fraction: 0.0,
        sample_count: 0,
        median_hue_deg: line,
        median_chroma: 0.0,
        deviation_deg: 0.0,
    }
}

fn plain_median(values: &mut [f32]) -> f32 {
    let middle = values.len() / 2;
    values.select_nth_unstable_by(middle, f32::total_cmp);
    values[middle]
}

#[cfg(test)]
#[path = "skin_tone_tests.rs"]
mod tests;
