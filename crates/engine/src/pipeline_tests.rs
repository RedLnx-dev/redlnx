#![allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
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

use super::*;
use redlnx_common::{
    AdaptiveRegressionModel, ImageFeatures, MaskEditingBehavior, MaskType, PhotoGenre,
    PipelineConfig, SliderRegressionModel, SliderSupport, StyleProfile, WhiteBalanceOffsetModel,
    WhiteBalancePolicy,
};
use std::path::PathBuf;
use std::sync::Arc;

struct StaticFeatureCache(ImageFeatures);

impl ImageFeatureCache for StaticFeatureCache {
    fn load_features(
        &self,
        _raw_path: &std::path::Path,
        _max_dimension: u32,
    ) -> Option<ImageFeatures> {
        Some(self.0.clone())
    }

    fn store_features(
        &self,
        _raw_path: &std::path::Path,
        _max_dimension: u32,
        _features: &ImageFeatures,
    ) {
    }
}

fn test_style() -> StyleProfile {
    let mut style = StyleProfile::new(
        "Test Concert".to_string(),
        PhotoGenre::Concert,
        PathBuf::from("nonexistent.onnx"),
    );
    style.sample_adjustments.temperature = 4800;
    style.sample_adjustments.tint = 12;
    style.sample_adjustments.exposure = 0.25;
    style.sample_adjustments.contrast = 20;
    style
}

fn white_balance_offsets(mired: f32, tint: f32) -> AdaptiveRegressionModel {
    AdaptiveRegressionModel {
        white_balance_offsets: Some(WhiteBalanceOffsetModel {
            global_mired_offset: mired,
            global_tint_offset: tint,
            mired_regression: SliderRegressionModel {
                intercept: mired,
                weights: Vec::new(),
                min: -500.0,
                max: 500.0,
            },
            tint_regression: SliderRegressionModel {
                intercept: tint,
                weights: Vec::new(),
                min: -300.0,
                max: 300.0,
            },
            mired_support: SliderSupport {
                lower: mired,
                upper: mired,
            },
            tint_support: SliderSupport {
                lower: tint,
                upper: tint,
            },
            training_samples: 24,
        }),
        ..AdaptiveRegressionModel::default()
    }
}

#[test]
fn feature_cache_hit_skips_raw_access_for_batch_and_preview() {
    let mut expected = ImageFeatures::default();
    expected.image_id = "cached".to_string();
    let pipeline = ProcessingPipeline::new_without_scene_classifier(PipelineConfig::default())
        .with_image_feature_cache(Some(Arc::new(StaticFeatureCache(expected.clone()))));
    let missing = PathBuf::from("redlnx-feature-cache-missing.raw");

    assert_eq!(
        pipeline.load_and_extract_features(&missing).unwrap(),
        expected
    );
}

fn mask_style() -> StyleProfile {
    let mut style = test_style();
    style.mask_editing_behavior = MaskEditingBehavior::MaskFirst;
    style.semantic_mask_usage_pct = 62.0;
    style.mask_reliance_score = 68.0;
    style.mask_patterns = vec![redlnx_common::MaskPattern {
        mask_type: MaskType::Sky,
        usage_pct: 78.0,
        adjustments: MaskAdjustments {
            exposure: -0.8,
            highlights: -60.0,
            dehaze: 28.0,
            saturation: -10.0,
            ..MaskAdjustments::default()
        },
        enabled: true,
    }];
    style
}

#[test]
fn style_learned_wb_composes_offset_on_auto_white_point() {
    let mut config = PipelineConfig::default();
    config.wb_policy = WhiteBalancePolicy::StyleLearned;
    let pipeline = ProcessingPipeline::new(config);
    let mut style = test_style();
    style.adaptive_model = Some(white_balance_offsets(-20.0, 6.0));

    let mut features = ImageFeatures::default();
    features.color_distribution.develop_auto_cct = 5000;
    features.color_distribution.develop_auto_tint = 2.0;

    let (out, _) = pipeline.generate_adjustments_with_shoot(&style, &Some(features), None, None);
    assert_eq!(out.temperature, 5556);
    assert_eq!(out.tint, 8);
}

#[test]
fn generate_adjustments_leaves_semantic_masks_untouched() {
    let config = PipelineConfig::default();
    let pipeline = ProcessingPipeline::new(config);
    let style = mask_style();

    let (out, _) = pipeline.generate_adjustments_with_shoot(&style, &None, None, None);

    assert!(out.sky_mask.is_none());
}

#[test]
fn style_strength_zero_preserves_base_creative_edits() {
    let mut config = PipelineConfig::default();
    config.style_strength = 0.0;
    config.wb_policy = WhiteBalancePolicy::StyleLearned;
    let pipeline = ProcessingPipeline::new(config);

    let mut style = test_style();
    style.sample_adjustments.clarity = 44;
    style.sample_adjustments.vibrance = 38;
    style.sample_adjustments.hsl.red.saturation = 60;
    style.sample_adjustments.shadows_tint.hue = 20;
    style.sample_adjustments.shadows_tint.saturation = 70;
    style.sample_adjustments.tone_curve = vec![(0.0, 0.05), (1.0, 0.95)];
    style.sample_adjustments.point_colors = Some(redlnx_common::PointColorPayload {
        entries: vec!["style".to_string()],
        variances: vec![],
        translated: false,
    });

    let mut base = DevelopSettings::default();
    base.clarity = 7;
    base.vibrance = 9;
    base.hsl.red.saturation = 11;
    base.shadows_tint.hue = 220;
    base.shadows_tint.saturation = 30;
    base.tone_curve = vec![(0.0, 0.0), (1.0, 1.0)];
    base.point_colors = Some(redlnx_common::PointColorPayload {
        entries: vec!["base".to_string()],
        variances: vec![],
        translated: false,
    });

    let (out, _) = pipeline.generate_adjustments_with_shoot(&style, &None, Some(&base), None);

    assert_eq!(out.clarity, base.clarity);
    assert_eq!(out.vibrance, base.vibrance);
    assert_eq!(out.hsl.red.saturation, base.hsl.red.saturation);
    assert_eq!(out.shadows_tint.hue, base.shadows_tint.hue);
    assert_eq!(out.shadows_tint.saturation, base.shadows_tint.saturation);
    assert_eq!(out.tone_curve, base.tone_curve);
    assert_eq!(out.point_colors, base.point_colors);
}
