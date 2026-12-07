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
//! Contrast & texture — port of darktable `src/iop/contrastntexture.c` at
//! 1adea46d (multiscale since 23d5544). Algorithm credit: WileCoyote, Christian
//! Bouhon and Jandren (darktable developers, GPL-3.0; AGPL-3.0 here).
//!
//! Local contrast measured in EV, not in luminance: each level of an
//! exposure-independent guided-filter pyramid (EIGF, [`eigf_filter_self`])
//! removes a finer band from the norm-2 luminance, the band's detail is the log2
//! ratio of the level to the next, attenuated near the noise floor by a Wiener
//! gain on a per-level noise bias, and the gained details are summed and applied
//! as one multiplier on RGB — hue and saturation are untouched. Coarse, medium
//! and fine gains are crossfaded over the levels with squared sine/cosine
//! weights. Level radii are fractions of the frame, so preview and export see
//! the same bands; a smaller render simply has fewer fine levels.
//!
//! The upstream shadows/highlights low-pass lever is deliberately not ported:
//! RedLnx owns those through its four tonal levers.

use rayon::prelude::*;

pub(crate) use crate::filters::eigf_downscale as eigf_scale;
use crate::filters::eigf_filter_self_parts_cancellable;
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

/// darktable `detail_level` default: level 0 spans 2^-5 of the frame.
const DETAIL_LEVEL: f32 = 5.0;
/// darktable `feathering` at the default halo control (0.2 · 2^0).
pub(crate) const FEATHERING: f32 = 0.2;
/// darktable `noise_bias` default, in linear luminance.
const NOISE_BIAS: f32 = 0.001;
/// darktable `MAX_ITERATIONS`.
const MAX_LEVELS: usize = 20;
/// Detail clamp in EV (darktable `extract_details`).
const MAX_DETAIL_EV: f32 = 5.0;
/// darktable `NORM_MIN`, the log2 floor.
const NORM_MIN: f32 = 1.525_878_9e-5;
/// Smallest radius a level is built at (darktable stops below 2 px).
const MIN_RADIUS_PX: f32 = 2.0;

/// The three band gains (darktable `gain_coarse/medium/fine`; 0 = identity).
/// `texture_medium` and `texture_fine` are the parts of `medium` and `fine`
/// a texture lever drives, for the gate a [`Variant`] may hold for them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ContrastTextureParams {
    pub coarse: f32,
    pub medium: f32,
    pub fine: f32,
    pub texture_medium: f32,
    pub texture_fine: f32,
}

impl ContrastTextureParams {
    pub fn is_identity(&self) -> bool {
        self.coarse.abs() <= 1.0e-4 && self.medium.abs() <= 1.0e-4 && self.fine.abs() <= 1.0e-4
    }
}

/// The level plan of one render: radius (px of the current buffer), gain and
/// noise bias per level, finest level last. Shared by the CPU and GPU arms so
/// the two cannot pick different bands.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelPlan {
    pub radius: Vec<f32>,
    pub gain: Vec<f32>,
    pub noise_bias: Vec<f32>,
    /// The part of `gain` the texture bands drive.
    pub texture_gain: Vec<f32>,
}

impl LevelPlan {
    /// `long_side` is the current buffer's long side; `scale` its ratio to the
    /// native frame, so the band split is the same at every render size.
    pub fn new(params: &ContrastTextureParams, long_side: usize, scale: DetailScale) -> Self {
        let long = long_side as f32;
        let native = long / scale.factor();
        let max_detail_level = native.log2() - DETAIL_LEVEL - 1.0;
        let radius_at =
            |level: usize| 0.5 * 2f32.powf(-DETAIL_LEVEL - level as f32).min(0.5) * long;
        // The first level under 2 px is the last one built (darktable
        // `modify_roi_in`).
        let used = (0..MAX_LEVELS)
            .find(|&level| radius_at(level) < MIN_RADIUS_PX)
            .unwrap_or(MAX_LEVELS - 1);
        let gains = [params.coarse, params.medium, params.fine];
        let texture = [0.0, params.texture_medium, params.texture_fine];
        let mut plan = Self {
            radius: Vec::with_capacity(used + 1),
            gain: Vec::with_capacity(used + 1),
            noise_bias: Vec::with_capacity(used + 1),
            texture_gain: Vec::with_capacity(used + 1),
        };
        for level in 0..=used {
            plan.radius.push(radius_at(level));
            plan.gain.push(
                (0..3)
                    .map(|band| gains[band] * band_weight(band, level, max_detail_level))
                    .sum(),
            );
            plan.texture_gain.push(
                (1..3)
                    .map(|band| texture[band] * band_weight(band, level, max_detail_level))
                    .sum(),
            );
            plan.noise_bias
                .push(NOISE_BIAS * 2f32.powf((level as f32 - max_detail_level).min(0.0)));
        }
        plan
    }

    pub fn levels(&self) -> usize {
        self.radius.len()
    }

    /// The `nu` of `level`'s edge gate: the variant's `edge_gate`, moved
    /// geometrically toward its `texture_gate` by the share of the level's
    /// gain the texture bands drive. A level without texture keeps `edge_gate`.
    pub(crate) fn gate_nu(&self, level: usize, variant: Variant) -> Option<f32> {
        let nu = variant.edge_gate?;
        let texture = self.texture_gain[level].abs();
        let Some(texture_nu) = variant.texture_gate.filter(|_| texture > 0.0) else {
            return Some(nu);
        };
        let share = texture / (texture + (self.gain[level] - self.texture_gain[level]).abs());
        Some(nu.powf(1.0 - share) * texture_nu.powf(share))
    }
}

/// Squared sine/cosine crossfade of band `band` (0 coarse, 1 medium, 2 fine)
/// at `level` (darktable `band_weight`).
fn band_weight(band: usize, level: usize, max_level: f32) -> f32 {
    let t = (level as f32 / max_level - 0.5).clamp(-0.5, 0.5);
    let pi = std::f32::consts::PI;
    let weight = match band {
        0 if t < 0.0 => (pi * t).sin(),
        1 => (pi * t).cos(),
        2 if t >= 0.0 => (pi * t).sin(),
        _ => 0.0,
    };
    weight * weight
}

/// Detail of `pixel` over its smoothed neighbourhood, in EV, Wiener-attenuated
/// where the neighbourhood sits near the noise bias (darktable `extract_details`).
#[inline]
pub(crate) fn extract_details(pixel: f32, smoothed: f32, noise_bias: f32) -> f32 {
    let log_pixel = pixel.max(NORM_MIN).log2();
    let log_smoothed = smoothed.max(NORM_MIN).log2();
    let power = smoothed * smoothed;
    let wiener = (power - noise_bias * noise_bias).max(0.0) / power.max(NORM_MIN);
    wiener * (log_pixel - log_smoothed).clamp(-MAX_DETAIL_EV, MAX_DETAIL_EV)
}

pub fn apply(image: &mut LinearImage, params: &ContrastTextureParams, scale: DetailScale) {
    let _ = apply_cancellable(image, params, scale, &|| false);
}

/// Departures from the darktable process used by the clarity hybrid
/// (`clarity_hybrid`). [`Variant::DARKTABLE`] is the port itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Variant {
    /// EIGF feathering: darktable's `0.2 · 2^-halo_control`.
    pub feathering: f32,
    /// Relative variance (`var / mean²`) of a level's window at which that
    /// level's boost is halved, `gate = 1 / (1 + (rv / nu)²)`: a window that
    /// spans a strong edge is where the level writes its halo.
    pub edge_gate: Option<f32>,
    /// The `nu` of the gate for the gain the texture bands drive
    /// ([`LevelPlan::gate_nu`]); `None` gates them as the rest.
    pub texture_gate: Option<f32>,
}

impl Variant {
    pub(crate) const DARKTABLE: Self = Self {
        feathering: FEATHERING,
        edge_gate: None,
        texture_gate: None,
    };
}

/// `false` when `should_abort` fired; the image is then left untouched.
pub fn apply_cancellable(
    image: &mut LinearImage,
    params: &ContrastTextureParams,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    apply_variant_cancellable(image, params, scale, Variant::DARKTABLE, should_abort)
}

pub(crate) fn apply_variant_cancellable(
    image: &mut LinearImage,
    params: &ContrastTextureParams,
    scale: DetailScale,
    variant: Variant,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let width = image.width as usize;
    let height = image.height as usize;
    if params.is_identity() || width < 2 || height < 2 {
        return true;
    }
    let plan = LevelPlan::new(params, width.max(height), scale);
    let finest = plan.levels() - 1;
    let norm = 1.0 / 3f32.sqrt();
    let mut lowpass: Vec<f32> = image
        .pixels
        .par_iter()
        .map(|[r, g, b]| (r * r + g * g + b * b).sqrt() * norm + plan.noise_bias[finest])
        .collect();
    let mut corrections = vec![0.0f32; lowpass.len()];
    for level in (0..=finest).rev() {
        let Some(parts) = eigf_filter_self_parts_cancellable(
            &lowpass,
            width,
            height,
            plan.radius[level],
            variant.feathering,
            should_abort,
        ) else {
            return false;
        };
        let gain = plan.gain[level];
        let bias = plan.noise_bias[level];
        let step = if level > 0 {
            bias - plan.noise_bias[level - 1]
        } else {
            0.0
        };
        let smoothed = parts.smoothed.par_iter();
        if let Some(nu) = plan.gate_nu(level, variant) {
            corrections
                .par_iter_mut()
                .zip(lowpass.par_iter_mut())
                .zip(smoothed.zip(parts.average.par_iter().zip(parts.variance.par_iter())))
                .for_each(|((correction, low), (&smooth, (&average, &variance)))| {
                    let gate = edge_gate(average, variance, nu);
                    *correction += gain * gate * extract_details(*low, smooth, bias);
                    *low = smooth - step;
                });
        } else {
            corrections
                .par_iter_mut()
                .zip(lowpass.par_iter_mut())
                .zip(smoothed)
                .for_each(|((correction, low), &smooth)| {
                    *correction += gain * extract_details(*low, smooth, bias);
                    *low = smooth - step;
                });
        }
        if should_abort() {
            return false;
        }
    }
    image
        .pixels
        .par_iter_mut()
        .zip(corrections.par_iter())
        .for_each(|(px, &correction)| {
            let multiplier = correction.exp2();
            for channel in px.iter_mut() {
                *channel *= multiplier;
            }
        });
    true
}

/// Per-pixel weight of one level: ~1 where the level's window holds texture,
/// falling to 0 where it spans an edge whose relative variance is well above
/// `nu`. Read from the local mean and variance the level's EIGF fit uses, so
/// the gate costs no filtering of its own.
#[inline]
fn edge_gate(average: f32, variance: f32, nu: f32) -> f32 {
    let x = variance / (average * average).max(NORM_MIN) / nu;
    1.0 / (1.0 + x * x)
}
