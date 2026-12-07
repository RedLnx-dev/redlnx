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
    ADAPTIVE_ESTIMATOR_MODE_FIRST_V1, ADAPTIVE_MODEL_KIND_LINEAR_MODES_V1, AdaptiveRegressionModel,
    CameraProfile, DecisionThresholds, DevelopSettings, DiscreteChoices, ImageFeatures,
    LightMeasure, SliderRegressionModel, StylePrediction,
};

use super::{
    DETAIL_SPECS, EQUALIZING_SLIDER_KEYS, POINT_CURVE_SLIDER_KEYS, SLIDER_SPECS, SliderSpec,
    ensure_point_curve_grid,
    features::{LIGHT_OFFSET_COLUMNS, light_offset_row, neutral_slider},
    training::{scene_residual_key, top_axis_value},
};

/// True when the model's look carries the point-curve sliders. Gates the grid
/// resample so adjustments without a learned curve are not reshaped.
fn model_has_point_curve_sliders(model: &AdaptiveRegressionModel) -> bool {
    POINT_CURVE_SLIDER_KEYS
        .iter()
        .any(|key| model.global_look.contains_key(*key))
}

/// The parametric layer in place, for the tests.
#[cfg(test)]
pub(crate) fn apply_regression_prediction(
    adjustments: &mut DevelopSettings,
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
    blend_weight: f32,
    skip_wb: bool,
) {
    *adjustments = predict_parametric(adjustments, model, features, blend_weight, skip_wb);
}

/// The style's sliders for this photo: the neutral start on the photo's light
/// plus the style's light offsets for the equalizing sliders, the global look
/// for every other one, each bounded by the style's support, blended into
/// `base` at `blend_weight`.
pub(crate) fn predict_parametric(
    base: &DevelopSettings,
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
    blend_weight: f32,
    skip_wb: bool,
) -> DevelopSettings {
    let mut adjustments = base.clone();

    let weight = blend_weight.clamp(0.0, 1.0);
    if weight <= 0.0 {
        return adjustments;
    }

    // An untrained model records no feature schema and predicts nothing.
    if model.feature_names.is_empty() {
        return adjustments;
    }

    // Only the current estimator predicts: a model from an earlier one leaves
    // the base untouched until it is retrained.
    if model.model_kind != ADAPTIVE_MODEL_KIND_LINEAR_MODES_V1 || !uses_mode_first_estimator(model)
    {
        return adjustments;
    }

    // Resample the point curve to the 7-X grid first: otherwise each
    // tc_point_y_* setter reshapes the curve the next getter reads.
    if model_has_point_curve_sliders(model) {
        ensure_point_curve_grid(&mut adjustments.tone_curve_settings.point_curve.points);
    }

    let light = light_offset_row(features).filter(|_| answers_light(model));
    let light = light.as_ref();
    let keep = 1.0 - weight;
    blend_predicted_sliders(&mut adjustments, weight, keep, skip_wb, |spec| {
        let predicted = light_answer(model, spec.key, light)
            .or_else(|| model.global_look.get(spec.key).copied())?;
        Some(clamp_predicted_slider(
            model, spec.key, predicted, spec.min, spec.max,
        ))
    });
    hold_detail_look(&mut adjustments, model, weight, keep);
    hold_effect_look(&mut adjustments, model);
    adjustments
}

/// Per-slider blend loop of the prediction: `current * keep + predicted * weight` for each `SLIDER_SPECS` entry
/// (minus the WB pair when `skip_wb`); `predict` returning `None` leaves the
/// slider untouched. Order and guards are bit-identical by contract.
fn blend_predicted_sliders(
    adjustments: &mut DevelopSettings,
    weight: f32,
    keep: f32,
    skip_wb: bool,
    mut predict: impl FnMut(&SliderSpec) -> Option<f32>,
) {
    for spec in SLIDER_SPECS {
        if skip_wb && (spec.key == "temperature" || spec.key == "tint") {
            continue;
        }
        let Some(predicted) = predict(&spec) else {
            continue;
        };
        let current = (spec.getter)(adjustments);
        let blended = current * keep + predicted * weight;
        (spec.setter)(adjustments, blended);
    }
}

/// The discrete plan for this photo, or `None` (abstain: nothing changes).
/// Keyed by the residual layer's conditioning value
/// ([`top_conditioning_for_residual`]), the cell mining tallied it under.
/// `Some` only when a branch fires (mono, or a profile past the gate and the
/// brand guard), so an abstention leaves the JSON untouched.
pub(crate) fn decide_discrete(
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
    context: Option<&DevelopSettings>,
    base: &DevelopSettings,
) -> Option<DiscreteChoices> {
    let value = top_conditioning_for_residual(model, features).map(|(key, _)| key);
    decide_discrete_in(model, value.as_deref(), context, base)
}

/// [`decide_discrete`] in the cell of `value`, a value of the model's
/// conditioning axis.
pub(crate) fn decide_discrete_in(
    model: &AdaptiveRegressionModel,
    value: Option<&str>,
    context: Option<&DevelopSettings>,
    base: &DevelopSettings,
) -> Option<DiscreteChoices> {
    let plan = &model.decision_plan;
    if plan.is_empty() {
        return None;
    }
    let gate = DecisionThresholds::default();

    let monochrome = plan.black_and_white.decide(value, &gate) == Some(true);

    // Brand guard: prefer the photo's own make (base), then the develop context.
    let make = base
        .camera_make
        .as_deref()
        .or_else(|| context.and_then(|ctx| ctx.camera_make.as_deref()));
    let camera_profile = plan
        .camera_profile
        .decide(value, &gate)
        // `Embedded` names no profile, so it is never decided. The generic
        // Standard is decided like any other: it is the base an imported
        // develop was made on, and its tone is not the one a fresh photo
        // starts on.
        .filter(|profile| !matches!(profile, CameraProfile::Embedded))
        .filter(|profile| redlnx_common::brand_compatible(profile, make));

    // Film simulation: a decided `None` (habit "no film sim") flattens to the
    // same abstention as an ungated cell.
    let film_simulation = plan.film_simulation.decide(value, &gate).flatten();

    if monochrome || camera_profile.is_some() || film_simulation.is_some() {
        Some(DiscreteChoices {
            monochrome,
            camera_profile,
            film_simulation,
        })
    } else {
        None
    }
}

/// Compose a [`StylePrediction`] into `base`.
///
/// Layer 1 (`parametric`) replaces base's surface by assignment; it must not be
/// re-blended (its i32 sliders already rounded). `discrete` composes: mono
/// ORs in.
pub fn apply_style_prediction(base: &mut DevelopSettings, pred: &StylePrediction) {
    *base = pred.parametric.clone();

    // The profile is re-checked for brand compatibility so a hand-built
    // prediction cannot put a Fuji profile on a Canon raw.
    if let Some(discrete) = &pred.discrete {
        base.convert_to_grayscale = base.convert_to_grayscale || discrete.monochrome;
        if let Some(profile) = &discrete.camera_profile
            && redlnx_common::brand_compatible(profile, base.camera_make.as_deref())
        {
            base.camera_profile = profile.clone();
        }
        // No brand guard: `pipeline::merge` gates the sim to Fuji-profile
        // mapping on the target make.
        if let Some(sim) = discrete.film_simulation {
            base.film_simulation = Some(sim);
        }
    }
}

#[inline]
pub(super) fn predict_with_intercept(regression: &SliderRegressionModel, features: &[f32]) -> f32 {
    let mut acc = regression.intercept;
    for (w, x) in regression.weights.iter().zip(features.iter()) {
        acc += *w * *x;
    }
    acc
}

fn clamp_predicted_slider(
    model: &AdaptiveRegressionModel,
    key: &str,
    predicted: f32,
    physical_min: f32,
    physical_max: f32,
) -> f32 {
    let mut lower = physical_min;
    let mut upper = physical_max;
    if let Some(support) = model.slider_support.get(key)
        && support.lower.is_finite()
        && support.upper.is_finite()
        && support.lower <= support.upper
    {
        lower = lower.max(support.lower);
        upper = upper.min(support.upper);
    }
    if lower > upper {
        return predicted.clamp(physical_min, physical_max);
    }
    predicted.clamp(lower, upper)
}

pub fn uses_mode_first_estimator(model: &AdaptiveRegressionModel) -> bool {
    model.estimator_version >= ADAPTIVE_ESTIMATOR_MODE_FIRST_V1
}

/// Whether the style answers a photo's light: it learned light offsets.
pub(crate) fn answers_light(model: &AdaptiveRegressionModel) -> bool {
    !model.light_offsets.is_empty()
}

/// The levers the style sets photo by photo from the photo's measures: the
/// equalizing sliders when it answers the light ([`answers_light`]), the
/// white when it learned its offset from the automatic white point.
pub fn photo_levers(model: &AdaptiveRegressionModel) -> Vec<&'static str> {
    let mut levers = Vec::new();
    if answers_light(model) {
        levers.extend(EQUALIZING_SLIDER_KEYS);
    }
    if model.white_balance_offsets.is_some() {
        levers.extend(["temperature", "tint"]);
    }
    levers
}

/// An equalizing slider on the photo's light: its neutral start on the
/// photo's measures ([`neutral_slider`]) plus the style's offset from there.
/// Uncapped: only the model's own support bounds it. `None` without the
/// offsets or the photo's row (no light row, or no measures): the slider keeps
/// its look, never the neutral start alone and never the look plus an offset.
fn light_answer(
    model: &AdaptiveRegressionModel,
    key: &str,
    light: Option<&([f32; LIGHT_OFFSET_COLUMNS], LightMeasure)>,
) -> Option<f32> {
    let fit = model.light_offsets.get(key)?;
    light
        .filter(|(row, _)| row.len() == fit.weights.len())
        .map(|(row, measure)| neutral_slider(key, measure) + predict_with_intercept(fit, row))
}

/// The style's noise reduction and sharpening, its look on every photo. The
/// ISO seed fills a zero NR slider at render; a learned value is the
/// photographer's, a 0 included, so the seed stays off.
fn hold_detail_look(
    adjustments: &mut DevelopSettings,
    model: &AdaptiveRegressionModel,
    weight: f32,
    keep: f32,
) {
    let mut held = false;
    for spec in &DETAIL_SPECS {
        if let Some(look) = model.global_look.get(spec.key) {
            let current = (spec.getter)(adjustments);
            (spec.setter)(
                adjustments,
                current * keep + look.clamp(spec.min, spec.max) * weight,
            );
            held = true;
        }
    }
    if held {
        adjustments.noise_reduction.auto_iso = false;
    }
}

/// The style's effects (`AdaptiveRegressionModel::effect_look`), each one
/// whole at its learned value on every photo, as the Detail look is held.
fn hold_effect_look(adjustments: &mut DevelopSettings, model: &AdaptiveRegressionModel) {
    if model.effect_look.is_empty() {
        return;
    }
    let Ok(serde_json::Value::Object(mut fields)) = serde_json::to_value(&*adjustments) else {
        return;
    };
    fields.extend(model.effect_look.clone());
    match serde_json::from_value(serde_json::Value::Object(fields)) {
        Ok(held) => *adjustments = held,
        Err(error) => tracing::warn!(%error, "style effects not held"),
    }
}

/// Residual bucket key and weight for this photo under the model's conditioning
/// spec: the top value of the spec axis in `axis_scores`, else the projected
/// `SceneType` key. Must mirror `training::conditioning_bucket_key`. `None`
/// when neither yields a key.
fn top_conditioning_for_residual(
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
) -> Option<(String, f32)> {
    if let Some(hit) = top_axis_value(&features.axis_scores, &model.conditioning.axis) {
        return Some(hit);
    }
    features
        .scene_type_scores
        .first()
        .and_then(|(scene, prob)| {
            scene
                .as_scene_type()
                .map(|s| (scene_residual_key(s), *prob))
        })
}

#[cfg(test)]
#[path = "blend_mode_routing_tests.rs"]
mod tests;
