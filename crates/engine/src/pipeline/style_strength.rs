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

//! Creative-strength attenuation.
//!
//! A sibling `impl ProcessingPipeline` block holding `apply_style_strength`,
//! which scales the creative half of an adjustment recipe toward the baseline
//! according to the configured `style_strength`. Presence, HSL, colour
//! grading, tone curve, grain, film simulation, vignette, calibration, the
//! Perceptual and Colorist sets, lens blur and masks are blended toward the
//! baseline when strength < 1.0. The baseline is the develop the style starts
//! from: the cold start with the photo's own inversion, geometry, lens, spots
//! and masks (`predict_style`), or the neutral develop for a photo with none.
//! The tone corrections (exposure, contrast, highlights, shadows, whites, blacks) stay
//! whole, so the image always looks developed. `land_style_colour` then
//! carries the scaled Classic colour into the photo's colour mode.

use redlnx_common::DevelopSettings;

use super::ProcessingPipeline;
use super::blend::{
    blend_bloom_settings, blend_calibration, blend_colorist, blend_grain_settings,
    blend_halation_settings, blend_hsl_perceptual, blend_hue_i32, blend_lens_blur,
    blend_mask_adjustments_toward, blend_pro_mist_settings, blend_soften_settings,
    blend_tone_curve_settings, blend_vignette_settings, mask_adjustments_ref,
};
use super::generate::blend_i32_value;

impl ProcessingPipeline {
    /// Scale the style according to the configured `style_strength`. Creative
    /// sliders (clarity, texture, dehaze, vibrance, saturation, film sim,
    /// masks, etc.) are attenuated toward `base`, the develop the style starts
    /// from, when strength < 1.0.
    pub(super) fn apply_style_strength(
        &self,
        adjustments: &mut DevelopSettings,
        base: Option<&DevelopSettings>,
    ) {
        let s = self.config.style_strength.clamp(0.0, 1.0);
        if s >= 0.999 {
            return;
        }
        let neutral = DevelopSettings::default();
        Self::attenuate_creative(adjustments, base.unwrap_or(&neutral), s);
    }

    /// Bring the creative half of `adjustments` to `s` of the way from
    /// `baseline`.
    fn attenuate_creative(adjustments: &mut DevelopSettings, baseline: &DevelopSettings, s: f32) {
        let mix_i = |from: i32, to: i32| -> i32 { blend_i32_value(from, to, s) };

        // Presence (creative)
        adjustments.clarity = mix_i(baseline.clarity, adjustments.clarity);
        adjustments.texture = mix_i(baseline.texture, adjustments.texture);
        adjustments.dehaze = mix_i(baseline.dehaze, adjustments.dehaze);
        adjustments.vibrance = mix_i(baseline.vibrance, adjustments.vibrance);
        adjustments.saturation = mix_i(baseline.saturation, adjustments.saturation);

        // HSL per-channel
        let blend_hsl = |from: &redlnx_common::HSLChannel, to: &mut redlnx_common::HSLChannel| {
            to.hue = mix_i(from.hue, to.hue);
            to.saturation = mix_i(from.saturation, to.saturation);
            to.luminance = mix_i(from.luminance, to.luminance);
        };
        blend_hsl(&baseline.hsl.red, &mut adjustments.hsl.red);
        blend_hsl(&baseline.hsl.orange, &mut adjustments.hsl.orange);
        blend_hsl(&baseline.hsl.yellow, &mut adjustments.hsl.yellow);
        blend_hsl(&baseline.hsl.green, &mut adjustments.hsl.green);
        blend_hsl(&baseline.hsl.aqua, &mut adjustments.hsl.aqua);
        blend_hsl(&baseline.hsl.blue, &mut adjustments.hsl.blue);
        blend_hsl(&baseline.hsl.purple, &mut adjustments.hsl.purple);
        blend_hsl(&baseline.hsl.magenta, &mut adjustments.hsl.magenta);

        // Color grading / split toning
        let blend_cg = |from: &redlnx_common::ColorGrading,
                        to: &mut redlnx_common::ColorGrading| {
            to.hue = blend_hue_i32(from.hue, to.hue, s);
            to.saturation = mix_i(from.saturation, to.saturation);
            to.luminance = mix_i(from.luminance, to.luminance);
        };
        blend_cg(&baseline.shadows_tint, &mut adjustments.shadows_tint);
        blend_cg(&baseline.highlights_tint, &mut adjustments.highlights_tint);
        blend_cg(&baseline.midtones_tint, &mut adjustments.midtones_tint);
        blend_cg(&baseline.global_tint, &mut adjustments.global_tint);
        adjustments.color_grading_blending = mix_i(
            baseline.color_grading_blending,
            adjustments.color_grading_blending,
        );
        adjustments.split_toning_balance = mix_i(
            baseline.split_toning_balance,
            adjustments.split_toning_balance,
        );

        adjustments.tone_curve_settings = blend_tone_curve_settings(
            &baseline.tone_curve_settings,
            &adjustments.tone_curve_settings,
            s,
        );
        if s < 0.5 {
            adjustments.tone_curve = baseline.tone_curve.clone();
            adjustments.point_colors = baseline.point_colors.clone();
            adjustments.native_point_colors = baseline.native_point_colors.clone();
        }

        // Grain (f32 fields)
        blend_grain_settings(&baseline.grain, &mut adjustments.grain, s);

        // Film simulation / camera profile: drop below 50 % strength
        if s < 0.5 {
            adjustments.film_simulation = baseline.film_simulation;
            adjustments.film_simulation_strength = baseline.film_simulation_strength;
            adjustments.camera_profile = baseline.camera_profile.clone();
        } else {
            adjustments.film_simulation_strength = mix_i(
                baseline.film_simulation_strength,
                adjustments.film_simulation_strength,
            );
        }

        // Post-crop vignette and optical diffusion effects
        blend_vignette_settings(
            &baseline.post_crop_vignette,
            &mut adjustments.post_crop_vignette,
            s,
        );
        blend_soften_settings(&baseline.soften, &mut adjustments.soften, s);
        blend_bloom_settings(&baseline.bloom, &mut adjustments.bloom, s);
        blend_halation_settings(&baseline.halation, &mut adjustments.halation, s);
        blend_pro_mist_settings(&baseline.pro_mist, &mut adjustments.pro_mist, s);

        // Calibration (creative color shifts)
        blend_calibration(&baseline.calibration, &mut adjustments.calibration, s);

        // The Perceptual and Colorist colour, toward the develop under the
        // style like the rest; a set the style leaves as the photo has it
        // stays untouched, so applying a style never wipes it. The mode the
        // photo shows follows the camera profile's rule.
        if adjustments.hsl_perceptual != baseline.hsl_perceptual {
            blend_hsl_perceptual(&baseline.hsl_perceptual, &mut adjustments.hsl_perceptual, s);
        }
        if adjustments.colorist != baseline.colorist {
            blend_colorist(&baseline.colorist, &mut adjustments.colorist, s);
        }
        if s < 0.5 {
            adjustments.colour_mode = baseline.colour_mode;
        }

        adjustments.lens_blur = blend_lens_blur(
            baseline.lens_blur.as_ref(),
            adjustments.lens_blur.as_ref(),
            s,
        );

        // Masks: attenuate adjustments but keep geometry
        let default_mask = redlnx_common::masking::MaskAdjustments::default();
        use redlnx_common::Mask;
        for (idx, mask) in adjustments.masks.iter_mut().enumerate() {
            let baseline_adj = baseline
                .masks
                .get(idx)
                .map(mask_adjustments_ref)
                .unwrap_or(&default_mask);
            match mask {
                Mask::Subject(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Sky(m) => blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s),
                Mask::Background(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Radial(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Linear(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Brush(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Range(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::DepthRange(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
                Mask::Combined(m) => {
                    blend_mask_adjustments_toward(baseline_adj, &mut m.adjustments, s)
                }
            }
        }
        for (idx, mask) in adjustments.subject_masks.iter_mut().enumerate() {
            let baseline_adj = baseline
                .subject_masks
                .get(idx)
                .map(|mask| &mask.adjustments)
                .unwrap_or(&default_mask);
            blend_mask_adjustments_toward(baseline_adj, &mut mask.adjustments, s);
        }
        if let Some(mask) = &mut adjustments.sky_mask {
            let baseline_adj = baseline
                .sky_mask
                .as_ref()
                .map(|mask| &mask.adjustments)
                .unwrap_or(&default_mask);
            blend_mask_adjustments_toward(baseline_adj, &mut mask.adjustments, s);
        }
        if let Some(mask) = &mut adjustments.background_mask {
            let baseline_adj = baseline
                .background_mask
                .as_ref()
                .map(|mask| &mask.adjustments)
                .unwrap_or(&default_mask);
            blend_mask_adjustments_toward(baseline_adj, &mut mask.adjustments, s);
        }
    }

    /// A style's colour is Classic HSL and Calibration. On a photo shown in
    /// another colour mode, the Classic colour the style leaves, already
    /// scaled by the strength, lands in that mode through the colour bridge,
    /// folded with the photo's own colour there, so the photo keeps its mode.
    /// The frame is not at hand here, so the bridge matches its fixed colours.
    /// At strength zero, or when the style leaves the Classic colour as the
    /// photo has it, nothing moves; if the bridge fails the Classic colour
    /// stays active.
    pub(super) fn land_style_colour(
        &self,
        adjustments: &mut DevelopSettings,
        base: Option<&DevelopSettings>,
    ) {
        let mode = adjustments.colour_mode;
        if mode.is_classic() || self.config.style_strength <= 0.0 {
            return;
        }
        let neutral = DevelopSettings::default();
        let baseline = base.unwrap_or(&neutral);
        if adjustments.hsl == baseline.hsl && adjustments.calibration == baseline.calibration {
            return;
        }
        match redlnx_render::colour_bridge::convert(adjustments, mode, None) {
            Ok(conversion) => *adjustments = conversion.develop,
            Err(error) => tracing::warn!("style colour kept in Classic: {error:?}"),
        }
    }
}

/// Settings [`ProcessingPipeline::attenuate_creative`] and [`preset_at_strength`] have no halfway
/// for: a preset brings them from half strength up.
const STEPPED: [&str; 25] = [
    "camera_profile_source",
    "tonal_zones",
    "hl_recon_mode",
    "hdr",
    "capture_sharpen",
    "ai_denoise",
    "output_sharpening",
    "clarity_mode",
    "clarity_lr_translated",
    "anamorphic",
    "dark_orton",
    "crisp",
    "light_wrap",
    "bleach_bypass",
    "split_toning",
    "colorize",
    "dynamic_range",
    "highlight_tone",
    "shadow_tone",
    "film_color",
    "film_sharpness",
    "film_noise_reduction",
    "monochrome_settings",
    "convert_to_grayscale",
    "colorize_grayscale",
];

/// `preset`, a develop a preset was laid on, at `strength` (`0..=1`) of the way
/// from `base`, the develop under it. Unlike a trained style, whose tone lands
/// whole so the photo always looks developed, a preset fades out entirely. What
/// the preset leaves as `base` has it is not touched.
pub fn preset_at_strength(
    base: &DevelopSettings,
    preset: DevelopSettings,
    strength: f32,
) -> Result<DevelopSettings, String> {
    let s = strength.clamp(0.0, 1.0);
    if s >= 0.999 {
        return Ok(preset);
    }
    if s <= 0.001 {
        return Ok(base.clone());
    }
    let mix_i = |from: i32, to: i32| -> i32 { blend_i32_value(from, to, s) };
    let mix_f = |from: f32, to: f32| -> f32 { from + (to - from) * s };
    let mut faded = preset.clone();
    ProcessingPipeline::attenuate_creative(&mut faded, base, s);

    faded.exposure = (mix_f(base.exposure, preset.exposure) * 100.0).round() / 100.0;
    faded.contrast = mix_i(base.contrast, preset.contrast);
    faded.highlights = mix_i(base.highlights, preset.highlights);
    faded.shadows = mix_i(base.shadows, preset.shadows);
    faded.whites = mix_i(base.whites, preset.whites);
    faded.blacks = mix_i(base.blacks, preset.blacks);
    faded.chroma_contrast = mix_i(base.chroma_contrast, preset.chroma_contrast);

    let (from, to) = (&base.contrast_equalizer, &mut faded.contrast_equalizer);
    to.fine = mix_i(from.fine, to.fine);
    to.coarse = mix_i(from.coarse, to.coarse);
    to.edge = mix_i(from.edge, to.edge);
    let (from, to) = (&base.sharpening, &mut faded.sharpening);
    to.amount = mix_i(from.amount, to.amount);
    to.radius = mix_f(from.radius, to.radius);
    to.detail = mix_i(from.detail, to.detail);
    to.masking = mix_i(from.masking, to.masking);
    let (from, to) = (&base.noise_reduction, &mut faded.noise_reduction);
    to.luminance = mix_i(from.luminance, to.luminance);
    to.luminance_detail = mix_i(from.luminance_detail, to.luminance_detail);
    to.luminance_contrast = mix_i(from.luminance_contrast, to.luminance_contrast);
    to.smoothness = mix_i(from.smoothness, to.smoothness);
    let (from, to) = (
        &base.color_noise_reduction,
        &mut faded.color_noise_reduction,
    );
    to.amount = mix_i(from.amount, to.amount);
    to.detail = mix_i(from.detail, to.detail);
    to.smoothness = mix_i(from.smoothness, to.smoothness);

    let mut stepped: Vec<&str> = STEPPED.to_vec();
    // As Shot (`<= 0`) has no Kelvin here to start from.
    if base.temperature > 0 && preset.temperature > 0 {
        faded.temperature = mix_i(base.temperature, preset.temperature);
        faded.tint = mix_i(base.tint, preset.tint);
    } else {
        stepped.extend(["temperature", "tint"]);
    }
    match (base.incremental_temperature, preset.incremental_temperature) {
        (Some(from), Some(to)) => faded.incremental_temperature = Some(mix_f(from, to)),
        _ => stepped.push("incremental_temperature"),
    }
    match (base.incremental_tint, preset.incremental_tint) {
        (Some(from), Some(to)) => faded.incremental_tint = Some(mix_f(from, to)),
        _ => stepped.push("incremental_tint"),
    }
    let mut kept = unmoved_fields(base, &preset)?;
    if s < 0.5 {
        kept.extend(stepped.into_iter().map(str::to_owned));
    }
    crate::settings_paste::merge_paths(&faded, base, &kept)
}

/// The top-level settings `preset` has as `base` does.
fn unmoved_fields(base: &DevelopSettings, preset: &DevelopSettings) -> Result<Vec<String>, String> {
    let fields = |develop: &DevelopSettings| match serde_json::to_value(develop) {
        Ok(serde_json::Value::Object(fields)) => Ok(fields),
        Ok(_) => Err("develop settings are not an object".to_string()),
        Err(error) => Err(format!("serialize develop: {error}")),
    };
    let base = fields(base)?;
    let preset = fields(preset)?;
    Ok(base
        .keys()
        .chain(preset.keys())
        .filter(|field| base.get(*field) == preset.get(*field))
        .cloned()
        .collect())
}
