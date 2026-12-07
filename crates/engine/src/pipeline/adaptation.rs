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

//! Feature-, histogram- and scene-content-driven adaptation heuristics.
//!
//! A sibling `impl ProcessingPipeline` block holding the safety-and-style
//! fallback layer of `generate_adjustments_with_shoot`: exposure/clip/dynamic-range
//! corrections from the extracted features (`apply_feature_adaptation`),
//! luminance-histogram tonal recovery (`apply_histogram_guidance`), and
//! per-scene nudges (`apply_scene_content_guidance`).
//! Only the feature-adaptation entry point is `pub(super)`; the histogram and
//! scene-content passes stay private to this module.

use redlnx_common::{DevelopSettings, ImageFeatures, SceneAttribute, StyleProfile};

use super::ProcessingPipeline;
use super::generate::{clamp_exposure, clamp_range, genre_target_brightness};
use super::scene_guidance::{apply_scene_guidance_nudges, default_guidance};
use crate::genre::scene_supports_genre;

impl ProcessingPipeline {
    pub(super) fn apply_feature_adaptation(
        &self,
        adjustments: &mut DevelopSettings,
        features: &ImageFeatures,
        style: &StyleProfile,
        skip_style_deltas: bool,
        has_adaptive_contribution: bool,
        learned_look: bool,
    ) {
        let base_adaptability = if style.is_builtin {
            1.0
        } else {
            (1.1 - style.confidence / 150.0).clamp(0.5, 0.95)
        };
        // When a trained regression model is present, trust the photographer's
        // learned style and keep heuristics to a minimum.
        let (adaptability, safety_factor) = if has_adaptive_contribution {
            (base_adaptability * 0.22, base_adaptability * 0.55)
        } else {
            (base_adaptability, base_adaptability)
        };

        // With ML models, avoid adding extra upward exposure pushes on top of the
        // learned prediction. Keep the downward correction for overly bright frames
        // so daylight photos can still be pulled back toward the learned target.
        let allow_brightness_delta =
            |brightness_delta: f32| !skip_style_deltas || brightness_delta < 0.0;
        {
            let brightness = (features.color_distribution.avg_brightness / 100.0).clamp(0.0, 1.0);
            let target_brightness = style
                .feature_signature
                .as_ref()
                .map(|sig| sig.brightness)
                .unwrap_or_else(|| genre_target_brightness(style.genre));
            let brightness_delta = target_brightness - brightness;
            let brightness_gain = if style.feature_signature.is_some() {
                if has_adaptive_contribution {
                    1.45
                } else {
                    1.35
                }
            } else {
                2.0
            };

            if allow_brightness_delta(brightness_delta) {
                adjustments.exposure = clamp_exposure(
                    adjustments.exposure + brightness_delta * brightness_gain * adaptability,
                );
            }
        }

        let highlight_clip = features.exposure_metrics.highlight_clipping;
        if highlight_clip > 1.2 {
            let clip_strength = ((highlight_clip - 1.2) / 18.0).clamp(0.0, 1.0) * safety_factor;
            let highlight_fix = (clip_strength * 34.0).round() as i32;
            let white_fix = (clip_strength * 21.0).round() as i32;
            adjustments.highlights = clamp_range(adjustments.highlights - highlight_fix, -100, 100);
            adjustments.whites = clamp_range(adjustments.whites - white_fix, -100, 100);
        }

        let shadow_clip = features.exposure_metrics.shadow_clipping;
        if shadow_clip > 1.2 {
            let clip_strength = ((shadow_clip - 1.2) / 18.0).clamp(0.0, 1.0) * safety_factor;
            let shadow_fix = (clip_strength * 30.0).round() as i32;
            let black_fix = (clip_strength * 18.0).round() as i32;
            adjustments.shadows = clamp_range(adjustments.shadows + shadow_fix, -100, 100);
            adjustments.blacks = clamp_range(adjustments.blacks + black_fix, -100, 100);
        }

        let dynamic_range = features.dynamic_range;
        if learned_look {
            // A pack that answers the photo's light owns its contrast,
            // dehaze, clarity and texture: the rules on them stay off.
        } else if dynamic_range < 4.5 {
            let boost = ((4.5 - dynamic_range) * 4.0 * adaptability).round() as i32;
            adjustments.contrast = clamp_range(adjustments.contrast + boost, -100, 100);
            adjustments.dehaze = clamp_range(adjustments.dehaze + (boost / 2), -100, 100);
        } else if dynamic_range > 9.0 {
            let soften = ((dynamic_range - 9.0) * 3.0 * adaptability).round() as i32;
            adjustments.contrast = clamp_range(adjustments.contrast - soften, -100, 100);
            adjustments.highlights = clamp_range(adjustments.highlights - (soften / 2), -100, 100);
        }

        // With the light held the histogram pass would move only the
        // equalizing sliders the pipeline restores afterwards: it is skipped.
        if !learned_look {
            self.apply_histogram_guidance(adjustments, features, adaptability);
            self.apply_scene_content_guidance(adjustments, features, style, adaptability);
        }
    }

    fn apply_histogram_guidance(
        &self,
        adjustments: &mut DevelopSettings,
        features: &ImageFeatures,
        adaptability: f32,
    ) {
        let Some(histogram) = features.histogram.as_ref() else {
            return;
        };

        if histogram.luminance.len() < 256 {
            return;
        }

        let total = histogram.luminance.iter().copied().sum::<u32>() as f32;
        if total <= 0.0 {
            return;
        }

        let pct = |start: usize, end: usize| -> f32 {
            let count = histogram.luminance[start..end].iter().copied().sum::<u32>() as f32;
            (count / total) * 100.0
        };

        let deep_shadows = pct(0, 8);
        let shadows = pct(0, 32);
        let highlights = pct(224, 256);
        let clipped_highlights = pct(252, 256);
        let clipped_shadows = pct(0, 4);
        let midtones = pct(64, 192);

        let scene = features
            .scene_type
            .as_ref()
            .and_then(|l| l.as_scene_type())
            .map(|s| s.name());
        let has_hdr_attribute = features.scene_attributes.contains(&SceneAttribute::HDR);
        let recovery_scene = has_hdr_attribute
            || matches!(
                scene,
                Some(
                    "HDR"
                        | "Landscape"
                        | "Forest"
                        | "Water"
                        | "Panorama"
                        | "Wedding"
                        | "Ceremony"
                        | "Portrait"
                        | "Indoor"
                        | "Street"
                        | "Urban"
                        | "Generic"
                )
            );
        let tonal_split = features.dynamic_range > 8.2
            && shadows > 24.0
            && (highlights > 16.0 || clipped_highlights > 0.35)
            && midtones < 58.0;

        if shadows > 30.0 {
            let push = (((shadows - 30.0) / 45.0) * 0.7 * adaptability).clamp(0.0, 1.0);
            adjustments.exposure = clamp_exposure(adjustments.exposure + push * 0.48);
            adjustments.shadows = clamp_range(
                adjustments.shadows + (push * 18.0).round() as i32,
                -100,
                100,
            );
        }

        if highlights > 26.0 {
            let recover = (((highlights - 26.0) / 42.0) * 0.65 * adaptability).clamp(0.0, 1.0);
            adjustments.highlights = clamp_range(
                adjustments.highlights - (recover * 20.0).round() as i32,
                -100,
                100,
            );
            adjustments.whites = clamp_range(
                adjustments.whites - (recover * 12.0).round() as i32,
                -100,
                100,
            );
        }

        if clipped_highlights > 0.8 {
            let recover = (((clipped_highlights - 0.8) / 4.0) * adaptability).clamp(0.0, 1.0);
            adjustments.highlights = clamp_range(
                adjustments.highlights - (recover * 30.0).round() as i32,
                -100,
                100,
            );
            adjustments.whites = clamp_range(
                adjustments.whites - (recover * 18.0).round() as i32,
                -100,
                100,
            );
        }

        if clipped_shadows > 0.8 || deep_shadows > 8.0 {
            let lift = (((deep_shadows - 8.0).max(0.0) / 20.0) * adaptability).clamp(0.0, 1.0);
            adjustments.blacks =
                clamp_range(adjustments.blacks + (lift * 14.0).round() as i32, -100, 100);
            adjustments.shadows = clamp_range(
                adjustments.shadows + (lift * 12.0).round() as i32,
                -100,
                100,
            );
        }

        if recovery_scene && tonal_split {
            let dr_strength = ((features.dynamic_range - 8.2) / 3.8).clamp(0.0, 1.0);
            let shadow_strength = ((shadows - 24.0) / 34.0)
                .clamp(0.0, 1.0)
                .max((((deep_shadows - 5.0) / 18.0).clamp(0.0, 1.0)) * 0.8);
            let highlight_strength = ((highlights - 16.0) / 32.0)
                .clamp(0.0, 1.0)
                .max((clipped_highlights / 2.5).clamp(0.0, 1.0) * 0.8);
            let context_scale = if has_hdr_attribute || matches!(scene, Some("HDR")) {
                1.15
            } else {
                1.0
            };
            let recovery =
                (dr_strength * 0.34 + shadow_strength * 0.42 + highlight_strength * 0.24)
                    * context_scale;
            let recovery = recovery.clamp(0.0, 1.0) * adaptability.max(0.68);

            adjustments.shadows = clamp_range(
                adjustments.shadows + (recovery * 42.0).round() as i32,
                -100,
                100,
            );
            adjustments.blacks = clamp_range(
                adjustments.blacks + (recovery * 24.0).round() as i32,
                -100,
                100,
            );
            adjustments.highlights = clamp_range(
                adjustments.highlights - (recovery * 28.0).round() as i32,
                -100,
                100,
            );
            adjustments.whites = clamp_range(
                adjustments.whites - (recovery * 16.0).round() as i32,
                -100,
                100,
            );

            if clipped_highlights < 1.2 && midtones < 45.0 {
                adjustments.exposure = clamp_exposure(adjustments.exposure + recovery * 0.35);
            }
        }

        if midtones < 40.0 && features.dynamic_range > 8.5 {
            let pull = (((40.0 - midtones) / 26.0) * adaptability).clamp(0.0, 1.0);
            adjustments.contrast = clamp_range(
                adjustments.contrast - (pull * 10.0).round() as i32,
                -100,
                100,
            );
        } else if midtones > 63.0 && features.dynamic_range < 5.0 {
            let push = (((midtones - 63.0) / 30.0) * adaptability).clamp(0.0, 1.0);
            adjustments.contrast = clamp_range(
                adjustments.contrast + (push * 12.0).round() as i32,
                -100,
                100,
            );
            adjustments.dehaze =
                clamp_range(adjustments.dehaze + (push * 6.0).round() as i32, -100, 100);
        }
    }

    fn apply_scene_content_guidance(
        &self,
        adjustments: &mut DevelopSettings,
        features: &ImageFeatures,
        style: &StyleProfile,
        adaptability: f32,
    ) {
        let guidance = default_guidance();

        let scene = features.scene_type.as_ref().and_then(|l| l.as_scene_type());

        if let Some(scene) = scene {
            let scene_confidence = features
                .scene_type_scores
                .first()
                .map(|(_, score)| *score)
                .or_else(|| features.scene_scores.first().map(|(_, score)| *score))
                .unwrap_or(0.0);
            let runner_up = features
                .scene_type_scores
                .get(1)
                .map(|(_, score)| *score)
                .or_else(|| features.scene_scores.get(1).map(|(_, score)| *score))
                .unwrap_or(0.0);
            let scene_margin = (scene_confidence - runner_up).max(0.0);
            let confidence_scale = if scene_confidence > 0.0 {
                ((scene_confidence - 0.4) / 0.4).clamp(0.12, 1.0)
            } else {
                0.22
            };
            let margin_scale = if scene_margin > 0.0 {
                (scene_margin / 0.18).clamp(0.22, 1.0)
            } else {
                // When the model is uncertain (margin ≈ 0), reduce scene guidance
                // so the photographer’s trained style prevails over generic heuristics.
                0.22
            };
            let genre_scale = if style.genre == redlnx_common::PhotoGenre::General
                || scene_supports_genre(scene.name(), style.genre)
            {
                1.0
            } else {
                0.42
            };
            let scene_strength =
                (adaptability * confidence_scale * margin_scale * genre_scale).clamp(0.05, 0.75);
            apply_scene_guidance_nudges(adjustments, scene, scene_strength, guidance);
        }
    }
}
