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

use redlnx_common::{
    DevelopSettings, MaskEditingBehavior,
    masking::{Mask, MaskAdjustments},
};
use redlnx_render::operators::basic::film_negative::is_identity;

/// Whether `adjustments` teaches a training nothing: no develop, or the one of
/// a film negative's positive, whose white and exposure answer another light
/// than the features, read on the negative.
pub fn is_training_neutral_adjustments(adjustments: &DevelopSettings) -> bool {
    if !is_identity(&adjustments.film_negative) {
        return true;
    }
    let mut normalized = adjustments.clone();
    normalized.film_negative = redlnx_common::FilmNegativeSettings::default();
    normalized.camera_make = None;
    normalized.camera_model = None;
    normalized.iso = None;
    normalized.focal_length = None;
    normalized.aperture = None;
    normalized.exposure_time = None;
    normalized.flash_used = None;
    normalized.rating = None;
    normalized.label = None;
    normalized.output_sharpening = redlnx_common::OutputSharpening::default();

    normalized == DevelopSettings::default()
}

pub fn has_training_style_edits_excluding_white_balance(adjustments: &DevelopSettings) -> bool {
    let mut normalized = adjustments.clone();
    normalized.temperature = 0;
    normalized.tint = 0;

    !is_training_neutral_adjustments(&normalized)
}

pub fn has_non_empty_text(value: Option<&str>) -> bool {
    value.map(|v| !v.trim().is_empty()).unwrap_or(false)
}

pub fn ratio(count: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        count as f32 / total as f32
    }
}

#[allow(clippy::too_many_arguments)] // cohesive params; struct-ifying is a separate refactor
pub fn calculate_training_health_score(
    parsed_fast: usize,
    total_fast: usize,
    records_with_raw_path: usize,
    records_with_camera_make: usize,
    records_with_camera_model: usize,
    records_with_non_default_camera_profile: usize,
    records_with_film_simulation: usize,
    deep_attempted: usize,
    deep_successful: usize,
    run_deep_pass: bool,
) -> f32 {
    let parse_ratio = ratio(parsed_fast, total_fast);
    let volume_score = (parsed_fast as f32 / 600.0).min(1.0);
    let raw_ratio = ratio(records_with_raw_path, parsed_fast);
    let camera_metadata_ratio = (ratio(records_with_camera_make, parsed_fast)
        + ratio(records_with_camera_model, parsed_fast))
        / 2.0;
    let style_signal_ratio = (ratio(records_with_non_default_camera_profile, parsed_fast) * 0.7)
        + (ratio(records_with_film_simulation, parsed_fast) * 0.3);
    let deep_ratio = if run_deep_pass {
        ratio(deep_successful, deep_attempted)
    } else {
        1.0
    };

    let score = 15.0
        + (parse_ratio * 30.0)
        + (volume_score * 20.0)
        + (raw_ratio * 15.0)
        + (camera_metadata_ratio * 10.0)
        + (style_signal_ratio * 5.0)
        + (deep_ratio * 5.0);

    (score.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

#[derive(Debug, Clone, Copy)]
pub struct AdjustmentMaskMetrics {
    pub has_any_masks: bool,
    pub has_semantic_masks: bool,
    pub mask_reliance_score: f32,
    pub behavior: MaskEditingBehavior,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DatasetMaskMetrics {
    pub records_with_any_masks: usize,
    pub records_with_semantic_masks: usize,
    pub mask_usage_rate: f32,
    pub semantic_mask_usage_rate: f32,
    pub mask_reliance_score: f32,
    pub behavior: MaskEditingBehavior,
}

/// Mask-usage rate below which a corpus with weak masks reads as global-first.
pub const MASK_USAGE_GLOBAL_FIRST_MAX: f32 = 12.0;
/// Reliance below which sparse mask usage still reads as global-first.
pub const MASK_RELIANCE_GLOBAL_FIRST_MAX: f32 = 28.0;
/// Semantic-mask usage rate required for a mask-first verdict.
pub const SEMANTIC_USAGE_MASK_FIRST_MIN: f32 = 28.0;
/// Reliance required for a mask-first verdict.
pub const MASK_RELIANCE_MASK_FIRST_MIN: f32 = 52.0;

/// The single [`MaskEditingBehavior`] decision: one threshold set, defined
/// over all three signals, applied by the per-image, dataset and
/// suggestion-group callers.
/// All inputs are percentages 0-100; a per-image caller degenerates its
/// usage/semantic booleans to 0 or 100.
pub fn classify_mask_behavior(
    mask_usage_rate: f32,
    semantic_mask_usage_rate: f32,
    mask_reliance_score: f32,
) -> MaskEditingBehavior {
    if mask_usage_rate <= 0.0
        || (mask_usage_rate < MASK_USAGE_GLOBAL_FIRST_MAX
            && mask_reliance_score < MASK_RELIANCE_GLOBAL_FIRST_MAX)
    {
        MaskEditingBehavior::GlobalFirst
    } else if semantic_mask_usage_rate >= SEMANTIC_USAGE_MASK_FIRST_MIN
        && mask_reliance_score >= MASK_RELIANCE_MASK_FIRST_MIN
    {
        MaskEditingBehavior::MaskFirst
    } else {
        MaskEditingBehavior::Balanced
    }
}

pub fn analyze_adjustment_masks(adjustments: &DevelopSettings) -> AdjustmentMaskMetrics {
    let global_energy = global_adjustment_energy(adjustments);
    let (has_any_masks, has_semantic_masks, local_energy) = local_mask_energy(adjustments);
    let total_energy = (global_energy + local_energy).max(0.0001);
    let mask_reliance_score = if has_any_masks {
        ((local_energy / total_energy) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let behavior = classify_mask_behavior(
        if has_any_masks { 100.0 } else { 0.0 },
        if has_semantic_masks { 100.0 } else { 0.0 },
        mask_reliance_score,
    );

    AdjustmentMaskMetrics {
        has_any_masks,
        has_semantic_masks,
        mask_reliance_score: (mask_reliance_score * 10.0).round() / 10.0,
        behavior,
    }
}

pub fn summarize_mask_metrics<'a, I>(rows: I) -> DatasetMaskMetrics
where
    I: IntoIterator<Item = &'a DevelopSettings>,
{
    let mut total = 0usize;
    let mut records_with_any_masks = 0usize;
    let mut records_with_semantic_masks = 0usize;
    let mut mask_reliance_sum = 0.0f32;

    for adjustments in rows {
        total += 1;
        let metrics = analyze_adjustment_masks(adjustments);
        if metrics.has_any_masks {
            records_with_any_masks += 1;
            mask_reliance_sum += metrics.mask_reliance_score;
        }
        if metrics.has_semantic_masks {
            records_with_semantic_masks += 1;
        }
    }

    let mask_usage_rate = ratio(records_with_any_masks, total) * 100.0;
    let semantic_mask_usage_rate = ratio(records_with_semantic_masks, total) * 100.0;
    let mask_reliance_score = if records_with_any_masks == 0 {
        0.0
    } else {
        mask_reliance_sum / records_with_any_masks as f32
    };

    let behavior = classify_mask_behavior(
        mask_usage_rate,
        semantic_mask_usage_rate,
        mask_reliance_score,
    );

    DatasetMaskMetrics {
        records_with_any_masks,
        records_with_semantic_masks,
        mask_usage_rate: (mask_usage_rate * 10.0).round() / 10.0,
        semantic_mask_usage_rate: (semantic_mask_usage_rate * 10.0).round() / 10.0,
        mask_reliance_score: (mask_reliance_score * 10.0).round() / 10.0,
        behavior,
    }
}

pub fn local_mask_energy(adjustments: &DevelopSettings) -> (bool, bool, f32) {
    let mut has_any_masks = false;
    let mut has_semantic_masks = false;
    let mut energy = 0.0f32;

    if let Some(mask) = &adjustments.sky_mask {
        has_any_masks = true;
        has_semantic_masks = true;
        energy += mask_adjustment_energy(&mask.adjustments);
    }
    for mask in &adjustments.subject_masks {
        has_any_masks = true;
        has_semantic_masks = true;
        energy += mask_adjustment_energy(&mask.adjustments);
    }
    if let Some(mask) = &adjustments.background_mask {
        has_any_masks = true;
        has_semantic_masks = true;
        energy += mask_adjustment_energy(&mask.adjustments);
    }
    for mask in &adjustments.masks {
        has_any_masks = true;
        energy += match mask {
            Mask::Sky(mask) => {
                has_semantic_masks = true;
                mask_adjustment_energy(&mask.adjustments)
            }
            Mask::Subject(mask) => {
                has_semantic_masks = true;
                mask_adjustment_energy(&mask.adjustments)
            }
            Mask::Background(mask) => {
                has_semantic_masks = true;
                mask_adjustment_energy(&mask.adjustments)
            }
            Mask::Radial(mask) => mask_adjustment_energy(&mask.adjustments),
            Mask::Linear(mask) => mask_adjustment_energy(&mask.adjustments),
            Mask::Brush(mask) => mask_adjustment_energy(&mask.adjustments),
            Mask::Range(mask) => mask_adjustment_energy(&mask.adjustments),
            Mask::DepthRange(mask) => mask_adjustment_energy(&mask.adjustments),
            Mask::Combined(mask) => mask_adjustment_energy(&mask.adjustments),
        };
    }

    (has_any_masks, has_semantic_masks, energy)
}

macro_rules! edit_energy_axes {
    ($(($field:ident, $weight:expr)),* $(,)?) => {
        /// Per-axis slider magnitudes feeding [`edit_energy`]. One struct for
        /// both the mask and the global caller: an axis a caller lacks is 0.
        #[derive(Debug, Clone, Copy, Default)]
        pub struct EditEnergyFields {
            $(pub $field: f32,)*
        }

        /// Per-axis weights for [`edit_energy`], same axis list as
        /// [`EditEnergyFields`] (the macro pins the two together).
        #[derive(Debug, Clone, Copy)]
        pub struct EditEnergyWeights {
            $(pub $field: f32,)*
        }

        /// The weight table for edit energy, used by both sides of the
        /// mask-reliance ratio.
        pub const EDIT_ENERGY_WEIGHTS: EditEnergyWeights = EditEnergyWeights {
            $($field: $weight,)*
        };

        /// Weighted L1 energy of an edit: the single definition behind both
        /// [`mask_adjustment_energy`] and [`global_adjustment_energy`].
        pub fn edit_energy(fields: &EditEnergyFields, weights: &EditEnergyWeights) -> f32 {
            0.0 $(+ fields.$field.abs() * weights.$field)*
        }
    };
}

edit_energy_axes![
    (exposure, 20.0),
    (contrast, 1.0),
    (highlights, 1.0),
    (shadows, 1.0),
    (whites, 1.0),
    (blacks, 1.0),
    (texture, 1.0),
    (clarity, 1.0),
    (dehaze, 1.0),
    (vibrance, 1.0),
    (saturation, 1.0),
    (temperature, 1.0 / 200.0),
    (tint, 0.5),
    (sharpness, 0.2),
    (sharpness_detail, 0.1),
    (luminance_noise_reduction, 0.25),
    (color_noise_reduction, 0.20),
    (moire, 0.20),
    (defringe, 0.20),
];

pub fn mask_adjustment_energy(adjustments: &MaskAdjustments) -> f32 {
    edit_energy(
        &EditEnergyFields {
            exposure: adjustments.exposure,
            contrast: adjustments.contrast,
            highlights: adjustments.highlights,
            shadows: adjustments.shadows,
            whites: adjustments.whites,
            blacks: adjustments.blacks,
            texture: adjustments.texture,
            clarity: adjustments.clarity,
            dehaze: adjustments.dehaze,
            vibrance: adjustments.vibrance,
            saturation: adjustments.saturation,
            temperature: adjustments.temperature,
            tint: adjustments.tint,
            sharpness: adjustments.sharpness,
            luminance_noise_reduction: adjustments.noise_reduction,
            moire: adjustments.moire,
            defringe: adjustments.defringe,
            ..EditEnergyFields::default()
        },
        &EDIT_ENERGY_WEIGHTS,
    )
}

pub fn global_adjustment_energy(adjustments: &DevelopSettings) -> f32 {
    let core_energy = edit_energy(
        &EditEnergyFields {
            exposure: adjustments.exposure,
            contrast: adjustments.contrast as f32,
            highlights: adjustments.highlights as f32,
            shadows: adjustments.shadows as f32,
            whites: adjustments.whites as f32,
            blacks: adjustments.blacks as f32,
            texture: adjustments.texture as f32,
            clarity: adjustments.clarity as f32,
            dehaze: adjustments.dehaze as f32,
            vibrance: adjustments.vibrance as f32,
            saturation: adjustments.saturation as f32,
            temperature: adjustments.temperature as f32,
            tint: adjustments.tint as f32,
            sharpness: adjustments.sharpening.amount as f32,
            sharpness_detail: adjustments.sharpening.detail as f32,
            luminance_noise_reduction: adjustments.noise_reduction.luminance as f32,
            color_noise_reduction: adjustments.color_noise_reduction.amount as f32,
            ..EditEnergyFields::default()
        },
        &EDIT_ENERGY_WEIGHTS,
    );

    let hsl_energy = [
        &adjustments.hsl.red,
        &adjustments.hsl.orange,
        &adjustments.hsl.yellow,
        &adjustments.hsl.green,
        &adjustments.hsl.aqua,
        &adjustments.hsl.blue,
        &adjustments.hsl.purple,
        &adjustments.hsl.magenta,
    ]
    .iter()
    .map(|channel| {
        (channel.hue.abs() as f32 * 0.20)
            + (channel.saturation.abs() as f32 * 0.25)
            + (channel.luminance.abs() as f32 * 0.25)
    })
    .sum::<f32>();

    let grading_energy = (adjustments.shadows_tint.saturation.abs() as f32 * 0.18)
        + (adjustments.highlights_tint.saturation.abs() as f32 * 0.18)
        + (adjustments.midtones_tint.saturation.abs() as f32 * 0.14)
        + (adjustments.global_tint.saturation.abs() as f32 * 0.14)
        + (adjustments.shadows_tint.luminance.abs() as f32 * 0.10)
        + (adjustments.highlights_tint.luminance.abs() as f32 * 0.10)
        + (adjustments.midtones_tint.luminance.abs() as f32 * 0.08)
        + (adjustments.global_tint.luminance.abs() as f32 * 0.08)
        + (adjustments.color_grading_blending.abs() as f32 * 0.12)
        + (adjustments.split_toning_balance.abs() as f32 * 0.12);

    let calibration_energy = (adjustments.calibration.red_hue.abs()
        + adjustments.calibration.red_saturation.abs()
        + adjustments.calibration.green_hue.abs()
        + adjustments.calibration.green_saturation.abs()
        + adjustments.calibration.blue_hue.abs()
        + adjustments.calibration.blue_saturation.abs())
        * 0.12;

    core_energy + hsl_energy + grading_energy + calibration_energy
}

pub fn mask_behavior_label(behavior: MaskEditingBehavior) -> &'static str {
    match behavior {
        MaskEditingBehavior::GlobalFirst => "global_first",
        MaskEditingBehavior::Balanced => "balanced",
        MaskEditingBehavior::MaskFirst => "mask_first",
    }
}
