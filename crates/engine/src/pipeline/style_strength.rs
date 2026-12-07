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
//! from: the cold start with the photo's own geometry, lens, spots and masks
//! (`predict_style`), or the neutral develop for a photo with none. The tone
//! corrections (exposure, contrast, highlights, shadows, whites, blacks) stay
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
        let baseline = base.unwrap_or(&neutral);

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
