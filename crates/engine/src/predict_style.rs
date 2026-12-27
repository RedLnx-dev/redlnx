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

//! `predict_style(ctx, pack) -> StyleVerdict`: the only prediction entry of
//! apply-by-pack (plan, preview, commit).
//!
//! Delegates to `ProcessingPipeline::generate_adjustments_with_shoot` and the adaptive
//! layers behind it, so the stack can change behind this function. Callers
//! never use `synthesize_style_adjustments` directly.

use std::collections::BTreeMap;
use std::path::Path;

use redlnx_common::{
    AdaptiveRegressionModel, DevelopSettings, ImageFeatures, StylePrediction, StyleProfile,
    WrittenLight,
};
use serde::{Deserialize, Serialize};

use crate::ProcessingPipeline;

/// Per-photo context handed to the door. Everything is optional so callers
/// pass what they already have: precomputed `features` skip the RAW decode,
/// and `base` is the photo's existing develop state (sidecar / catalog).
#[derive(Debug, Clone, Default)]
pub struct PhotoCtx<'a> {
    /// The RAW file, used to extract features when `features` is `None`.
    pub raw_path: Option<&'a Path>,
    /// Precomputed image features; when present the facade does NOT touch disk.
    pub features: Option<&'a ImageFeatures>,
    /// The photo's current develop state; the prediction keeps only what is
    /// the photo's own of it ([`crate::settings_paste::reset_develop`]).
    pub base: Option<&'a DevelopSettings>,
    /// The job this photo belongs to; `None` without a bound anchor.
    pub shoot: Option<ShootContext>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShootContext {
    /// The current job's hand-edited anchor bound to this photo. Per-photo, and
    /// present for a solo photo too: an anchor needs no set to compare.
    pub work_anchor: Option<crate::adaptive_model::AnchorBinding>,
    /// The job's majority value of the pack's conditioning axis, the cell of
    /// the discrete plan: one camera profile, black and white and film
    /// simulation for the series. `None` when no other photo of the job has
    /// scene scores: the photo keys on its own value.
    pub job_event: Option<String>,
}

/// The only constructor of the model's layered output.
pub(crate) fn compose_style_prediction(
    base: &DevelopSettings,
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
    context: Option<&DevelopSettings>,
    blend_weight: f32,
    skip_wb: bool,
) -> StylePrediction {
    let parametric = crate::adaptive_model::blend::predict_parametric(
        base,
        model,
        features,
        blend_weight,
        skip_wb,
    );
    let discrete = crate::adaptive_model::blend::decide_discrete(model, features, context, base);
    StylePrediction {
        parametric,
        discrete,
    }
}

/// The per-photo decision, with the abstention gate exposed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StyleDecision {
    /// The style's per-photo prediction.
    Apply,
    /// No adaptive model the current estimator reads: the pack's preset alone.
    Prior { reason: String },
    /// No usable per-photo prediction — the bridge must not write blind.
    Abstain { reason: String },
}

/// The adjustments in crs grammar (translated to RedLnx grammar at the render
/// seam), plus confidence and the decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleVerdict {
    /// Predicted adjustments, `crs:` grammar.
    pub adjustments: DevelopSettings,
    /// Confidence in [0, 1]: the style's own training confidence, 0 on abstain.
    pub confidence: f32,
    /// The exposed apply/prior/abstain decision.
    pub decision: StyleDecision,
    /// What the style's learned correction and the job's corrections added to
    /// the style's own value, per lever: the record's
    /// [`redlnx_common::RecordWrite::shift`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shift: BTreeMap<String, f32>,
    /// The photo's light as the style's light answer reads it: the record's
    /// [`redlnx_common::RecordWrite::light`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<WrittenLight>,
}

/// Delegates to `generate_adjustments_with_shoot`, then names the decision.
/// Writes no file. Borrows the [`ProcessingPipeline`] because the
/// stack is stateful (WB policy, masks).
///
/// Applying a style starts the photo over: the style predicts from the cold
/// start a photo with no develop gets, carrying over only the photo's own film
/// negative inversion, geometry, lens corrections, spots and masks of
/// `ctx.base` ([`crate::settings_paste::reset_develop`]). A develop that cannot
/// be read that way abstains and keeps the photo as it is.
pub fn predict_style(
    pipeline: &ProcessingPipeline,
    ctx: &PhotoCtx<'_>,
    pack: &StyleProfile,
) -> StyleVerdict {
    let start = match ctx.base {
        Some(develop) => match crate::settings_paste::reset_develop(
            develop,
            &crate::pipeline::style_cold_start(pack),
        ) {
            Ok(start) => Some(start),
            Err(reason) => {
                return StyleVerdict {
                    adjustments: develop.clone(),
                    confidence: 0.0,
                    decision: StyleDecision::Abstain { reason },
                    shift: BTreeMap::new(),
                    light: None,
                };
            }
        },
        None => None,
    };
    if pack.uses_auto_preset() {
        let (mut adjustments, auto_applied) =
            pipeline.generate_builtin_adjustments(pack, ctx.raw_path, start.as_ref());
        if start.is_none()
            && ctx.raw_path.is_some_and(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(redlnx_render::nonraw::is_nonraw_render_extension)
            })
        {
            adjustments
                .lens_corrections
                .chromatic_aberration
                .remove_chromatic_aberration = false;
        }
        let style_confidence = (pack.confidence / 100.0).clamp(0.0, 1.0);
        let (decision, confidence) = match (ctx.raw_path, auto_applied) {
            (Some(_), true) => (StyleDecision::Apply, style_confidence),
            (Some(_), false) => (
                StyleDecision::Abstain {
                    reason: "features_unavailable".to_string(),
                },
                0.0,
            ),
            (None, _) => (
                StyleDecision::Prior {
                    reason: "no_adaptive_model".to_string(),
                },
                style_confidence,
            ),
        };
        return StyleVerdict {
            adjustments,
            confidence,
            decision,
            shift: BTreeMap::new(),
            light: None,
        };
    }

    let features: Option<ImageFeatures> = match ctx.features {
        Some(features) => Some(features.clone()),
        None => ctx.raw_path.and_then(|path| {
            let mut features = pipeline.extract_features_for_style(path, pack).ok()?;
            pipeline.record_white_points(&mut [(path, &mut features)], pack, &|_| true);
            Some(features)
        }),
    };

    let (mut adjustments, shift) = pipeline.generate_adjustments_with_shoot(
        pack,
        &features,
        start.as_ref(),
        ctx.shoot.as_ref(),
    );
    if start.is_none()
        && pack
            .adaptive_model
            .as_ref()
            .is_some_and(crate::adaptive_model::blend::uses_mode_first_estimator)
        && ctx.raw_path.is_some_and(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(redlnx_render::nonraw::is_nonraw_render_extension)
        })
    {
        adjustments
            .lens_corrections
            .chromatic_aberration
            .remove_chromatic_aberration = false;
    }

    let style_confidence = (pack.confidence / 100.0).clamp(0.0, 1.0);
    let (decision, confidence) = match (&features, pack.adaptive_model.as_ref()) {
        (None, _) => (
            StyleDecision::Abstain {
                reason: "features_unavailable".to_string(),
            },
            0.0,
        ),
        (Some(_), Some(model))
            if crate::adaptive_model::blend::uses_mode_first_estimator(model) =>
        {
            (StyleDecision::Apply, style_confidence)
        }
        (Some(_), _) => (
            StyleDecision::Prior {
                reason: "no_adaptive_model".to_string(),
            },
            style_confidence,
        ),
    };

    let light = features
        .as_ref()
        .and_then(crate::adaptive_model::features::light_offset_row)
        .map(|(row, measure)| WrittenLight {
            version: measure.version,
            row: row.to_vec(),
        });
    StyleVerdict {
        adjustments,
        confidence,
        decision,
        shift,
        light,
    }
}
