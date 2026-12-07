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
// Moves the skin inside one mask toward the skin of another mask in Rec.2020
// Oklab, each axis by its own share. Both skins' medians are measured on the
// frozen pre-mask frame, so the mask's other edits stay relative to the
// matched skin and the target mask's own edits do not move the target. A
// pixel keeps its offset from those medians: lightness and chroma take a gain,
// hue a turn, so texture and the light's gradient survive. Admission and the
// creative-light refusal are Skin Tone's, for the target as for the skin.

use rayon::prelude::*;
use redlnx_common::SkinMatch;
use redlnx_common::utils::smoothstep;

use super::skin_tone::{
    ABSTAIN_CHROMA, ABSTAIN_DEVIATION_DEG, CHROMA_FLOOR, MASK_MEMBERSHIP_FLOOR, MIN_SKIN_FRACTION,
    MIN_SKIN_SAMPLES, SKIN_ACCEPT_COS, SKIN_AXIS_A, SKIN_AXIS_B, SkinToneVerdict, skin_line_deg,
};
use crate::oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb};
use crate::pipeline::LinearImage;

/// Bound of the lightness and chroma gains: from half to twice the median.
pub(crate) const MAX_GAIN: f32 = 2.0;
/// The medians are read on a regular grid of at most about this many pixels:
/// a median of a million samples moves by far less than a code value, and
/// the device sort stays a few megabytes at any resolution.
const MAX_SAMPLES: u64 = 1 << 20;
/// Hue distance from the skin's median within which a pixel moves fully, and
/// beyond which it stays. Wider than Skin Tone's cloud: the veins, hair and
/// shadows of real skin spread farther, and a pixel left behind while the
/// skin around it moves turns into a blotch.
pub(crate) const MEMBER_FULL_DEG: f32 = 40.0;
pub(crate) const MEMBER_NONE_DEG: f32 = 70.0;
/// Saturation (chroma per lightness) below which a pixel stays and above which
/// it moves fully, as shares of the skin's own (median chroma over median
/// lightness): white and beige cloth beside the skin carries a warm cast, but
/// far less chroma per unit of lightness than skin.
pub(crate) const MEMBER_NONE_SATURATION: f32 = 0.25;
pub(crate) const MEMBER_FULL_SATURATION: f32 = 0.5;
/// Chroma at which a pixel is a full member; membership ramps in from the
/// admission floor, so no hard edge crosses the skin.
pub(crate) const CHROMA_FULL: f32 = 2.0 * CHROMA_FLOOR;
const ON: f32 = 0.5;

/// A target and the shares that engage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinMatchParams {
    /// Target Oklab lightness, chroma and hue in degrees.
    pub target: [f32; 3],
    /// Hue, chroma and lightness shares in `[0, 1]`.
    pub shares: [f32; 3],
}

/// The skin medians of one selection.
#[derive(Debug, Clone, Copy)]
pub struct SkinMatchAnalysis {
    pub verdict: SkinToneVerdict,
    pub skin_fraction: f32,
    pub sample_count: usize,
    /// Median Oklab lightness, chroma and hue in degrees, each on its own.
    pub median: [f32; 3],
}

/// The hue, chroma and lightness shares in `[0, 1]` `skin_match` engages;
/// `None` when none does or it names no target mask.
pub fn resolve(skin_match: Option<&SkinMatch>) -> Option<[f32; 3]> {
    let skin_match = skin_match.filter(|skin_match| !skin_match.target_mask.is_empty())?;
    let share = |value: f32| {
        if value.is_finite() && value > ON {
            value.min(100.0) / 100.0
        } else {
            0.0
        }
    };
    let shares = [
        share(skin_match.hue),
        share(skin_match.chroma),
        share(skin_match.luminance),
    ];
    (shares != [0.0; 3]).then_some(shares)
}

/// The spacing, in pixels on both axes, of the grid the medians read on a
/// `width` x `height` frame.
pub(crate) fn sample_step(width: u32, height: u32) -> u32 {
    let pixels = u64::from(width) * u64::from(height);
    ((pixels as f64 / MAX_SAMPLES as f64).sqrt().ceil() as u32).max(1)
}

/// The selection `weights` less the target's: the good skin is never moved.
pub fn exclude(weights: &[f32], target: &[f32]) -> Vec<f32> {
    weights
        .iter()
        .zip(target)
        .map(|(weight, target)| weight * (1.0 - target))
        .collect()
}

/// The target a measured skin offers: its medians, `None` on a refusal.
pub fn target(analysis: &SkinMatchAnalysis) -> Option<[f32; 3]> {
    (analysis.verdict == SkinToneVerdict::Ready).then_some(analysis.median)
}

/// Measure the skin of `source` under `weights` without modifying it.
pub fn analyze(source: &LinearImage, weights: &[f32]) -> SkinMatchAnalysis {
    if source.pixels.len() != weights.len() {
        return insufficient(0.0, 0);
    }
    let step = sample_step(source.width, source.height) as usize;
    let width = source.width as usize;
    let (selected, samples) = (0..source.height as usize)
        .into_par_iter()
        .step_by(step)
        .flat_map_iter(|y| (0..width).step_by(step).map(move |x| y * width + x))
        .map(|index| (&source.pixels[index], &weights[index]))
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
        return insufficient(skin_fraction, sample_count);
    }
    let median = [0, 1, 2].map(|axis| {
        let mut values: Vec<f32> = samples.iter().map(|sample| sample[axis]).collect();
        plain_median(&mut values)
    });
    let verdict = if median[0] <= 0.0 {
        SkinToneVerdict::InsufficientSkin
    } else if median[1] > ABSTAIN_CHROMA
        || (median[2] - skin_line_deg()).abs() > ABSTAIN_DEVIATION_DEG
    {
        SkinToneVerdict::AbstainedCreativeLight
    } else {
        SkinToneVerdict::Ready
    };
    SkinMatchAnalysis {
        verdict,
        skin_fraction,
        sample_count,
        median,
    }
}

/// The hue turn in radians and the lightness and chroma log-gains a
/// full-weight member of the measured skin takes; `None` on a refusal or with
/// nothing to move.
pub fn planned(analysis: &SkinMatchAnalysis, params: &SkinMatchParams) -> Option<[f32; 3]> {
    if analysis.verdict != SkinToneVerdict::Ready {
        return None;
    }
    let [lightness, chroma, hue] = analysis.median;
    let [target_lightness, target_chroma, target_hue] = params.target;
    let [hue_share, chroma_share, lightness_share] = params.shares;
    let log_gain = |to: f32, from: f32| (to / from).clamp(1.0 / MAX_GAIN, MAX_GAIN).ln();
    let plan = [
        hue_share * (target_hue - hue).to_radians(),
        lightness_share * log_gain(target_lightness, lightness),
        chroma_share * log_gain(target_chroma, chroma),
    ];
    (plan != [0.0; 3]).then_some(plan)
}

/// Move the skin of `image` under `weights` toward the target, from the
/// medians of `source` under the same weights; bit identity on a refusal.
pub fn apply(
    source: &LinearImage,
    image: &mut LinearImage,
    weights: &[f32],
    params: &SkinMatchParams,
) {
    if image.pixels.len() != weights.len() {
        return;
    }
    let analysis = analyze(source, weights);
    let Some([turn, log_lightness, log_chroma]) = planned(&analysis, params) else {
        return;
    };
    let median_hue = analysis.median[2].to_radians();
    let median_axis = [median_hue.cos(), median_hue.sin()];
    let inner_cos = MEMBER_FULL_DEG.to_radians().cos();
    let outer_cos = MEMBER_NONE_DEG.to_radians().cos();
    let saturation = analysis.median[1] / analysis.median[0];
    let saturation_edges = [
        MEMBER_NONE_SATURATION * saturation,
        MEMBER_FULL_SATURATION * saturation,
    ];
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
            if !chroma.is_finite() || chroma <= CHROMA_FLOOR || lab[0] <= 0.0 {
                return;
            }
            let cos_cloud = ((a * median_axis[0] + b * median_axis[1]) / chroma).clamp(-1.0, 1.0);
            let membership = smoothstep(outer_cos, inner_cos, cos_cloud)
                * smoothstep(CHROMA_FLOOR, CHROMA_FULL, chroma)
                * smoothstep(saturation_edges[0], saturation_edges[1], chroma / lab[0]);
            if membership <= 0.0 {
                return;
            }
            let share = membership * weight.clamp(0.0, 1.0);
            let (sin, cos) = (turn * share).sin_cos();
            let gain = (log_chroma * share).exp();
            *pixel = oklab_to_linear_rgb(
                lab[0] * (log_lightness * share).exp(),
                (a * cos - b * sin) * gain,
                (a * sin + b * cos) * gain,
            );
        });
}

/// Skin Tone's admission, keeping the lightness too.
fn admitted_sample(pixel: [f32; 3]) -> Option<[f32; 3]> {
    let lab = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
    if !lab.iter().all(|channel| channel.is_finite()) {
        return None;
    }
    let chroma = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    if !chroma.is_finite() || chroma < CHROMA_FLOOR {
        return None;
    }
    let cos_angle = ((lab[1] * SKIN_AXIS_A + lab[2] * SKIN_AXIS_B) / chroma).clamp(-1.0, 1.0);
    (cos_angle >= SKIN_ACCEPT_COS).then(|| [lab[0], chroma, lab[2].atan2(lab[1]).to_degrees()])
}

fn insufficient(skin_fraction: f32, sample_count: usize) -> SkinMatchAnalysis {
    SkinMatchAnalysis {
        verdict: SkinToneVerdict::InsufficientSkin,
        skin_fraction,
        sample_count,
        median: [0.0; 3],
    }
}

fn plain_median(values: &mut [f32]) -> f32 {
    let middle = values.len() / 2;
    values.select_nth_unstable_by(middle, f32::total_cmp);
    values[middle]
}
