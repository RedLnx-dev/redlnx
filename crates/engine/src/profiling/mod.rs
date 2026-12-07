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

//! Catalog-mined style profiling: reduce a corpus of `DevelopSettings` to the
//! one representative sample a pack ships.
//!
//! Continuous sliders average. Discrete payloads pass the abstention gate
//! ([`dominant`]): what the corpus does not agree on is not baked.
//! `camera_profile`/`film_simulation` are descriptive here: the applied value
//! is the gated plan channel (`adaptive_model::gated_style`).

pub mod analysis;
pub mod catalog_source;
pub mod deep_pass;
mod dominant;
pub mod suggestions;

use redlnx_common::{
    CameraCalibration, CameraProfile, ColorGrading, DevelopSettings, FilmSimulation,
    HSLAdjustments, LensBlurSettings, LensCorrections, PointColorPayload, ToneCurveSettings,
    masking::{Mask, MaskAdjustments},
};
use serde::Serialize;
use std::collections::HashMap;

use dominant::{gated_dominant_by, gated_dominant_by_json, gated_dominant_string};

#[derive(Debug, Clone, Serialize)]
pub enum MaskType {
    Sky,
    Subject,
    Background,
    RadialGradient,
    LinearGradient,
    Range,
}

impl std::fmt::Display for MaskType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MaskType::Sky => write!(f, "Sky"),
            MaskType::Subject => write!(f, "Subject"),
            MaskType::Background => write!(f, "Background"),
            MaskType::RadialGradient => write!(f, "Radial Gradient"),
            MaskType::LinearGradient => write!(f, "Linear Gradient"),
            MaskType::Range => write!(f, "Range"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MaskPattern {
    pub mask_type: MaskType,
    pub usage_pct: f32,
    pub adjustments: MaskAdjustments,
    pub enabled: bool,
}

/// Below this magnitude a field is "not used" by that mask instance
/// (catalog sliders round to ~5 decimals on a ±100 scale).
const MASK_FIELD_EPS: f32 = 1e-3;
/// Among the instances that moved a field, at least this fraction must share
/// the dominant sign; otherwise the uses are contradictory and the field
/// learns 0.
const MASK_FIELD_CONSISTENCY_MIN: f32 = 0.60;

#[derive(Default)]
struct MaskAccumulator {
    count: usize,
    samples: Vec<MaskAdjustments>,
}

impl MaskAccumulator {
    fn add(&mut self, adj: &MaskAdjustments) {
        self.count += 1;
        self.samples.push(adj.clone());
    }

    /// Robust per-field aggregate: the median when the sign is consistent,
    /// else 0. A mean would cancel opposite-intent uses into a near-zero
    /// that looks intentional.
    fn avg(&self) -> MaskAdjustments {
        if self.samples.is_empty() {
            return MaskAdjustments::default();
        }
        let agg = |get: &dyn Fn(&MaskAdjustments) -> f32, round: bool| -> f32 {
            let values: Vec<f32> = self.samples.iter().map(get).collect();
            let pos = values.iter().filter(|v| **v > MASK_FIELD_EPS).count();
            let neg = values.iter().filter(|v| **v < -MASK_FIELD_EPS).count();
            let used = pos + neg;
            if used == 0 {
                return 0.0;
            }
            let dominant = pos.max(neg) as f32 / used as f32;
            if dominant < MASK_FIELD_CONSISTENCY_MIN {
                return 0.0; // contradictory intents — don't assert a delta
            }
            let m = median_f32(&values).unwrap_or(0.0);
            if round { m.round() } else { m }
        };
        let pcs: Vec<PointColorPayload> = self
            .samples
            .iter()
            .filter_map(|s| s.point_colors.clone())
            .collect();
        let curves: Vec<redlnx_common::masking::LocalCurvePayload> = self
            .samples
            .iter()
            .filter_map(|s| s.curves.clone())
            .collect();
        MaskAdjustments {
            selection_refinement: Default::default(),
            exposure: agg(&|a| a.exposure, false),
            contrast: agg(&|a| a.contrast, true),
            highlights: agg(&|a| a.highlights, true),
            shadows: agg(&|a| a.shadows, true),
            whites: agg(&|a| a.whites, true),
            blacks: agg(&|a| a.blacks, true),
            clarity: agg(&|a| a.clarity, true),
            texture: agg(&|a| a.texture, true),
            dehaze: agg(&|a| a.dehaze, true),
            vibrance: agg(&|a| a.vibrance, true),
            saturation: agg(&|a| a.saturation, true),
            temperature: agg(&|a| a.temperature, true),
            tint: agg(&|a| a.tint, true),
            sharpness: agg(&|a| a.sharpness, true),
            noise_reduction: agg(&|a| a.noise_reduction, true),
            moire: agg(&|a| a.moire, true),
            defringe: agg(&|a| a.defringe, true),
            hue_shift: agg(&|a| a.hue_shift, false),
            // Never learned: skin_tone is RedLnx-native; imported samples
            // carry no evidence about it.
            skin_tone: 0.0,
            skin_match: None,
            retouch: false,
            toning_hue: agg(&|a| a.toning_hue, false),
            toning_saturation: agg(&|a| a.toning_saturation, false),
            grain: agg(&|a| a.grain, true),
            curve_refine_saturation: agg(&|a| a.curve_refine_saturation, true),
            // Never learned: native Point Color is RedLnx's own representation.
            native_point_colors: Vec::new(),
            point_colors: gated_dominant_by_json(&pcs, self.count),
            curves: gated_dominant_by_json(&curves, self.count),
        }
    }
}

#[derive(Default)]
pub struct ProfilingAccumulator {
    pub count: usize,
    exposure_sum: f64,
    exposure_values: Vec<f32>,
    contrast_sum: f64,
    highlights_sum: f64,
    shadows_sum: f64,
    whites_sum: f64,
    blacks_sum: f64,
    texture_sum: f64,
    clarity_sum: f64,
    dehaze_sum: f64,
    vibrance_sum: f64,
    saturation_sum: f64,
    temperature_sum: f64,
    temperature_count: usize,
    tint_sum: f64,
    sharpening_amount_sum: f64,
    sharpening_radius_sum: f64,
    sharpening_detail_sum: f64,
    sharpening_masking_sum: f64,
    luminance_nr_sum: f64,
    color_nr_sum: f64,
    camera_profiles: Vec<CameraProfile>,
    film_simulations: Vec<FilmSimulation>,
    grayscale_count: usize,
    camera_makes: Vec<String>,
    camera_models: Vec<String>,
    tone_curves: Vec<Vec<(f32, f32)>>,
    tone_curve_settings: Vec<ToneCurveSettings>,
    hsl_profiles: Vec<HSLAdjustments>,
    point_color_payloads: Vec<PointColorPayload>,
    shadows_tints: Vec<ColorGrading>,
    highlights_tints: Vec<ColorGrading>,
    midtones_tints: Vec<ColorGrading>,
    global_tints: Vec<ColorGrading>,
    color_grading_blending_sum: f64,
    split_toning_balance_sum: f64,
    calibrations: Vec<CameraCalibration>,
    lens_profiles: Vec<LensCorrections>,
    lens_blurs: Vec<LensBlurSettings>,

    // `*_acc.count` counts mask instances (slot + overflow); `*_records`
    // counts records using at least one mask of that type, the basis for
    // usage_pct.
    sky_acc: MaskAccumulator,
    subject_acc: MaskAccumulator,
    background_acc: MaskAccumulator,
    radial_acc: MaskAccumulator,
    linear_acc: MaskAccumulator,
    range_acc: MaskAccumulator,
    sky_records: usize,
    subject_records: usize,
    background_records: usize,
    radial_records: usize,
    linear_records: usize,
    range_records: usize,
}

impl ProfilingAccumulator {
    pub fn add(&mut self, adjustments: &DevelopSettings) {
        self.count += 1;
        self.exposure_sum += adjustments.exposure as f64;
        self.exposure_values.push(adjustments.exposure);
        self.contrast_sum += adjustments.contrast as f64;
        self.highlights_sum += adjustments.highlights as f64;
        self.shadows_sum += adjustments.shadows as f64;
        self.whites_sum += adjustments.whites as f64;
        self.blacks_sum += adjustments.blacks as f64;
        self.texture_sum += adjustments.texture as f64;
        self.clarity_sum += adjustments.clarity as f64;
        self.dehaze_sum += adjustments.dehaze as f64;
        self.vibrance_sum += adjustments.vibrance as f64;
        self.saturation_sum += adjustments.saturation as f64;
        if adjustments.temperature > 0 {
            self.temperature_sum += adjustments.temperature as f64;
            self.temperature_count += 1;
        }
        self.tint_sum += adjustments.tint as f64;
        self.sharpening_amount_sum += adjustments.sharpening.amount as f64;
        self.sharpening_radius_sum += adjustments.sharpening.radius as f64;
        self.sharpening_detail_sum += adjustments.sharpening.detail as f64;
        self.sharpening_masking_sum += adjustments.sharpening.masking as f64;
        self.luminance_nr_sum += adjustments.noise_reduction.luminance as f64;
        self.color_nr_sum += adjustments.color_noise_reduction.amount as f64;
        self.camera_profiles
            .push(adjustments.camera_profile.clone());
        if adjustments.convert_to_grayscale {
            self.grayscale_count += 1;
        }

        if !adjustments.tone_curve.is_empty() {
            self.tone_curves.push(adjustments.tone_curve.clone());
        }
        self.tone_curve_settings
            .push(adjustments.tone_curve_settings.clone());
        self.hsl_profiles.push(adjustments.hsl.clone());
        if let Some(payload) = &adjustments.point_colors {
            self.point_color_payloads.push(payload.clone());
        }
        self.shadows_tints.push(adjustments.shadows_tint.clone());
        self.highlights_tints
            .push(adjustments.highlights_tint.clone());
        self.midtones_tints.push(adjustments.midtones_tint.clone());
        self.global_tints.push(adjustments.global_tint.clone());
        self.color_grading_blending_sum += adjustments.color_grading_blending as f64;
        self.split_toning_balance_sum += adjustments.split_toning_balance as f64;
        self.calibrations.push(adjustments.calibration);
        self.lens_profiles
            .push(adjustments.lens_corrections.clone());
        if let Some(blur) = &adjustments.lens_blur {
            self.lens_blurs.push(blur.clone());
        }

        if let Some(simulation) = adjustments.film_simulation {
            self.film_simulations.push(simulation);
        }
        if let Some(make) = &adjustments.camera_make {
            self.camera_makes.push(make.clone());
        }
        if let Some(model) = &adjustments.camera_model {
            self.camera_models.push(model.clone());
        }

        // Track mask patterns
        if let Some(ref sky) = adjustments.sky_mask {
            self.sky_acc.add(&sky.adjustments);
        }
        for subj in &adjustments.subject_masks {
            self.subject_acc.add(&subj.adjustments);
        }
        if let Some(ref bg) = adjustments.background_mask {
            self.background_acc.add(&bg.adjustments);
        }
        for mask in &adjustments.masks {
            match mask {
                Mask::Sky(s) => self.sky_acc.add(&s.adjustments),
                Mask::Subject(s) => self.subject_acc.add(&s.adjustments),
                Mask::Background(b) => self.background_acc.add(&b.adjustments),
                Mask::Radial(r) => self.radial_acc.add(&r.adjustments),
                Mask::Linear(l) => self.linear_acc.add(&l.adjustments),
                Mask::Range(r) => self.range_acc.add(&r.adjustments),
                Mask::DepthRange(r) => self.range_acc.add(&r.adjustments),
                _ => {}
            }
        }

        // Per-record presence: count this photo once per type it uses,
        // regardless of how many masks of that type it carries.
        let has = |f: &dyn Fn(&Mask) -> bool| adjustments.masks.iter().any(f);
        if adjustments.sky_mask.is_some() || has(&|m| matches!(m, Mask::Sky(_))) {
            self.sky_records += 1;
        }
        if !adjustments.subject_masks.is_empty() || has(&|m| matches!(m, Mask::Subject(_))) {
            self.subject_records += 1;
        }
        if adjustments.background_mask.is_some() || has(&|m| matches!(m, Mask::Background(_))) {
            self.background_records += 1;
        }
        if has(&|m| matches!(m, Mask::Radial(_))) {
            self.radial_records += 1;
        }
        if has(&|m| matches!(m, Mask::Linear(_))) {
            self.linear_records += 1;
        }
        if has(&|m| matches!(m, Mask::Range(_) | Mask::DepthRange(_))) {
            self.range_records += 1;
        }
    }

    pub fn extract_mask_patterns(&self, threshold_pct: f32) -> Vec<MaskPattern> {
        if self.count == 0 {
            return Vec::new();
        }
        let total = self.count as f32;
        let mut patterns = Vec::new();

        let sky_pct = (self.sky_records as f32 / total) * 100.0;
        if sky_pct >= threshold_pct && self.sky_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::Sky,
                usage_pct: sky_pct,
                adjustments: self.sky_acc.avg(),
                enabled: true,
            });
        }

        let subj_pct = (self.subject_records as f32 / total) * 100.0;
        if subj_pct >= threshold_pct && self.subject_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::Subject,
                usage_pct: subj_pct,
                adjustments: self.subject_acc.avg(),
                enabled: true,
            });
        }

        let bg_pct = (self.background_records as f32 / total) * 100.0;
        if bg_pct >= threshold_pct && self.background_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::Background,
                usage_pct: bg_pct,
                adjustments: self.background_acc.avg(),
                enabled: true,
            });
        }

        let radial_pct = (self.radial_records as f32 / total) * 100.0;
        if radial_pct >= threshold_pct && self.radial_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::RadialGradient,
                usage_pct: radial_pct,
                adjustments: self.radial_acc.avg(),
                enabled: true,
            });
        }

        let linear_pct = (self.linear_records as f32 / total) * 100.0;
        if linear_pct >= threshold_pct && self.linear_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::LinearGradient,
                usage_pct: linear_pct,
                adjustments: self.linear_acc.avg(),
                enabled: true,
            });
        }

        let range_pct = (self.range_records as f32 / total) * 100.0;
        if range_pct >= threshold_pct && self.range_acc.count > 0 {
            patterns.push(MaskPattern {
                mask_type: MaskType::Range,
                usage_pct: range_pct,
                adjustments: self.range_acc.avg(),
                enabled: true,
            });
        }

        patterns
    }

    pub fn to_adjustments(&self) -> DevelopSettings {
        if self.count == 0 {
            return DevelopSettings::default();
        }

        let mut adjustments = self.slider_adjustments();

        // `pipeline::merge` copies each non-default style field onto every
        // photo, so each payload passes the gate: no agreement, no payload.
        if let Some(tone_curve) = self.gated_tone_curve() {
            adjustments.tone_curve = tone_curve;
        }
        if let Some(curve_settings) = gated_dominant_by_json(&self.tone_curve_settings, self.count)
        {
            adjustments.tone_curve_settings = curve_settings;
        }
        if let Some(hsl) = gated_dominant_by_json(&self.hsl_profiles, self.count) {
            adjustments.hsl = hsl;
        }
        if let Some(point_colors) = gated_dominant_by_json(&self.point_color_payloads, self.count) {
            adjustments.point_colors = Some(point_colors);
        }
        if let Some(shadows_tint) = gated_dominant_by_json(&self.shadows_tints, self.count) {
            adjustments.shadows_tint = shadows_tint;
        }
        if let Some(highlights_tint) = gated_dominant_by_json(&self.highlights_tints, self.count) {
            adjustments.highlights_tint = highlights_tint;
        }
        if let Some(midtones_tint) = gated_dominant_by_json(&self.midtones_tints, self.count) {
            adjustments.midtones_tint = midtones_tint;
        }
        if let Some(global_tint) = gated_dominant_by_json(&self.global_tints, self.count) {
            adjustments.global_tint = global_tint;
        }
        if let Some(calibration) = gated_dominant_by_json(&self.calibrations, self.count) {
            adjustments.calibration = calibration;
        }
        if let Some(lens) = gated_dominant_by_json(&self.lens_profiles, self.count) {
            adjustments.lens_corrections = lens;
        }
        if let Some(lens_blur) = gated_dominant_by_json(&self.lens_blurs, self.count) {
            adjustments.lens_blur = Some(lens_blur);
        }

        adjustments.convert_to_grayscale = self.grayscale_count * 2 >= self.count;
        // Selects the bridge applied to a target of another make
        // (`pipeline::merge`); without a dominant body nothing is stamped.
        adjustments.camera_make = gated_dominant_string(&self.camera_makes, self.count);
        adjustments.camera_model = gated_dominant_string(&self.camera_models, self.count);

        // Descriptive: `adaptive_model::gated_style::with_gated_style_choices`
        // overwrites both. The Fuji film-sim -> profile promotion happens in
        // `pipeline::merge`, keyed on the target photo's make.
        adjustments.film_simulation = self.dominant_film_simulation();
        if let Some(profile) = self.dominant_camera_profile() {
            adjustments.camera_profile = profile;
        }

        adjustments
    }

    /// The sliders of [`Self::to_adjustments`]: the means of the sums and the
    /// median exposure, no categorical payload. Needs at least one sample.
    fn slider_adjustments(&self) -> DevelopSettings {
        let mut adjustments = DevelopSettings::default();
        let count = self.count as f64;

        adjustments.exposure =
            median_f32(&self.exposure_values).unwrap_or((self.exposure_sum / count) as f32);
        adjustments.contrast = clamp_i32((self.contrast_sum / count).round() as i32, -100, 100);
        adjustments.highlights = clamp_i32((self.highlights_sum / count).round() as i32, -100, 100);
        adjustments.shadows = clamp_i32((self.shadows_sum / count).round() as i32, -100, 100);
        adjustments.whites = clamp_i32((self.whites_sum / count).round() as i32, -100, 100);
        adjustments.blacks = clamp_i32((self.blacks_sum / count).round() as i32, -100, 100);
        adjustments.texture = clamp_i32((self.texture_sum / count).round() as i32, -100, 100);
        adjustments.clarity = clamp_i32((self.clarity_sum / count).round() as i32, -100, 100);
        adjustments.dehaze = clamp_i32((self.dehaze_sum / count).round() as i32, -100, 100);
        adjustments.vibrance = clamp_i32((self.vibrance_sum / count).round() as i32, -100, 100);
        adjustments.saturation = clamp_i32((self.saturation_sum / count).round() as i32, -100, 100);
        adjustments.temperature = if self.temperature_count > 0 {
            let avg = (self.temperature_sum / self.temperature_count as f64).round() as i32;
            clamp_i32(avg, 2000, 50000)
        } else {
            5500
        };
        adjustments.tint = clamp_i32((self.tint_sum / count).round() as i32, -150, 150);
        adjustments.sharpening.amount =
            clamp_i32((self.sharpening_amount_sum / count).round() as i32, 0, 150);
        adjustments.sharpening.radius = (self.sharpening_radius_sum / count) as f32;
        adjustments.sharpening.detail =
            clamp_i32((self.sharpening_detail_sum / count).round() as i32, 0, 100);
        adjustments.sharpening.masking =
            clamp_i32((self.sharpening_masking_sum / count).round() as i32, 0, 100);
        adjustments.noise_reduction.luminance =
            clamp_i32((self.luminance_nr_sum / count).round() as i32, 0, 100);
        adjustments.color_noise_reduction.amount =
            clamp_i32((self.color_nr_sum / count).round() as i32, 0, 100);
        adjustments.split_toning_balance = clamp_i32(
            (self.split_toning_balance_sum / count).round() as i32,
            -100,
            100,
        );
        adjustments.color_grading_blending = clamp_i32(
            (self.color_grading_blending_sum / count).round() as i32,
            0,
            100,
        );
        adjustments
    }

    /// Running tone-fingerprint preview from the samples so far, with the final
    /// mapping (the sliders of `to_adjustments` + `build_adjustment_preview`),
    /// for the live UI. Tallies no categorical payload: a call costs one sort of
    /// the exposures. `None` until the first sample.
    pub fn running_preview(&self) -> Option<redlnx_common::StyleAdjustmentPreview> {
        if self.count == 0 {
            return None;
        }
        Some(suggestions::build_adjustment_preview(
            &self.slider_adjustments(),
        ))
    }

    pub fn dominant_camera_profile(&self) -> Option<CameraProfile> {
        let mut counts: HashMap<String, (usize, CameraProfile)> = HashMap::new();
        for profile in &self.camera_profiles {
            let key = format!("{:?}", profile);
            let entry = counts.entry(key).or_insert((0, profile.clone()));
            entry.0 += 1;
        }

        counts
            .into_values()
            .max_by_key(|(count, _)| *count)
            .map(|(_, profile)| profile)
    }

    pub fn dominant_film_simulation(&self) -> Option<FilmSimulation> {
        let mut counts: HashMap<String, (usize, FilmSimulation)> = HashMap::new();
        for simulation in &self.film_simulations {
            let key = format!("{:?}", simulation);
            let entry = counts.entry(key).or_insert((0, *simulation));
            entry.0 += 1;
        }

        counts
            .into_values()
            .max_by_key(|(count, _)| *count)
            .map(|(_, simulation)| simulation)
    }

    /// Two curves are the same habit when their points match to 3 decimals;
    /// the catalog stores more digits than a hand can place.
    fn gated_tone_curve(&self) -> Option<Vec<(f32, f32)>> {
        gated_dominant_by(&self.tone_curves, self.count, |tone_curve| {
            Some(
                tone_curve
                    .iter()
                    .map(|(x, y)| format!("{:.3}:{:.3}", x, y))
                    .collect::<Vec<_>>()
                    .join("|"),
            )
        })
    }
}

pub fn calculate_profile_confidence(successful: usize, total: usize) -> f32 {
    if total == 0 {
        return 0.0;
    }

    let success_ratio = successful as f32 / total as f32;
    let sample_score = (successful as f32 / 500.0).min(1.0) * 45.0;
    let quality_score = success_ratio * 45.0;
    ((10.0 + sample_score + quality_score) * 10.0).round() / 10.0
}

fn median_f32(values: &[f32]) -> Option<f32> {
    let mut values: Vec<f32> = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    if values.is_empty() {
        return None;
    }

    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    let median = if values.len().is_multiple_of(2) {
        (values[mid - 1] + values[mid]) / 2.0
    } else {
        values[mid]
    };

    Some((median * 100.0).round() / 100.0)
}

pub fn slugify_filename(value: &str) -> String {
    value
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn clamp_i32(value: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, max)
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "mod_tests.rs"]
mod tests;
