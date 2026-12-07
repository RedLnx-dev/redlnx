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

use nalgebra::{DMatrix, DVector};
use rayon::prelude::*;
use redlnx_common::{
    ADAPTIVE_ESTIMATOR_MODE_FIRST_V1, AdaptiveRegressionModel, ColourMode, ConditioningSpec,
    DevelopSettings, ImageFeatures, LightMeasure, SceneType, SliderRegressionModel, SliderSupport,
};
use std::collections::{BTreeMap, HashMap};

use super::{
    DETAIL_SPECS, EFFECT_PATHS, MIN_REGRESSION_SAMPLES, SLIDER_SPECS, SliderSpec,
    blend::predict_with_intercept,
    features::{LIGHT_OFFSET_COLUMNS, light_offset_row, neutral_slider},
    provenance::{EditProvenance, filter_samples_by_provenance},
    schema::assembled_feature_names_for,
};
use crate::develop_record::{accepted, lever_weight};

/// One training sample for `train_adaptive_model`. `scene` and
/// `cluster_metadata` are optional: without them the sample still feeds the
/// global layers, but it carries no conditioning bucket and no shoot
/// grouping, so it cannot contribute to the layers keyed on those.
#[derive(Debug, Clone)]
pub struct TrainingSample {
    pub features: Vec<f32>,
    pub adjustments: DevelopSettings,
    pub scene: Option<SceneType>,
    pub cluster_metadata: Option<ClusterSampleMetadata>,
    /// Native multi-axis scores `(axis, value, score)` for residual
    /// conditioning. Empty for flat samples, whose bucket key falls back to
    /// `scene` (see [`conditioning_bucket_key`]).
    pub axis_scores: Vec<(String, String, f32)>,
    /// Edit-provenance hygiene metadata. `None` for legacy callers — those
    /// samples pass [`filter_samples_by_provenance`] untouched.
    pub provenance: Option<EditProvenance>,
    /// Composite sample weight (provenance response weight × recency weight).
    /// 1.0 for legacy callers; consumed by the regression in a later turn.
    pub sample_weight: f32,
    /// White points paired with the edited WB target. Missing points exclude
    /// only this sample's WB channels.
    pub white_points: Option<WhitePoints>,
    /// The photo's light row and the light measures it is built on
    /// ([`light_offset_row`]); missing excludes the sample from the equalizing
    /// sliders' light offsets only.
    pub light: Option<([f32; LIGHT_OFFSET_COLUMNS], LightMeasure)>,
}

/// A photo's white points in native Kelvin/tint: the Develop's automatic one,
/// which anchors the learned WB offset, and the camera's as-shot one, which
/// the offset also answers to, with the skin colour of its largest face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhitePoints {
    pub auto_kelvin: f32,
    pub auto_tint: f32,
    pub camera: Option<(f32, f32)>,
    /// a*, b* of the largest face's skin; `None` without a face.
    pub skin: Option<(f32, f32)>,
}

impl WhitePoints {
    pub fn from_features(features: &ImageFeatures) -> Option<Self> {
        let color = &features.color_distribution;
        (color.develop_auto_cct > 0 && color.develop_auto_tint.is_finite()).then(|| Self {
            auto_kelvin: color.develop_auto_cct as f32,
            auto_tint: color.develop_auto_tint,
            camera: (color.camera_neutral_cct > 0 && color.camera_neutral_tint.is_finite())
                .then_some((color.camera_neutral_cct as f32, color.camera_neutral_tint)),
            skin: features
                .faces
                .filter(|faces| faces.count > 0)
                .map(|faces| (faces.skin_a, faces.skin_b)),
        })
    }

    /// Regression row: `[auto mired, auto tint, camera mired, camera tint,
    /// face present, skin a*, skin b*]`, the skin columns zero without a face.
    pub(crate) fn row(&self) -> Option<[f32; 7]> {
        let (camera_kelvin, camera_tint) = self.camera?;
        let (present, (skin_a, skin_b)) = self.skin.map_or((0.0, (0.0, 0.0)), |skin| (1.0, skin));
        Some([
            1e6 / self.auto_kelvin,
            self.auto_tint,
            1e6 / camera_kelvin,
            camera_tint,
            present,
            skin_a,
            skin_b,
        ])
    }
}

impl TrainingSample {
    /// The model learns Classic HSL and Calibration: a develop whose colour
    /// lives in the Perceptual or Colorist set enters as its Classic
    /// equivalent (see [`classic_colour`]).
    pub fn new(features: Vec<f32>, adjustments: DevelopSettings, scene: Option<SceneType>) -> Self {
        Self {
            features,
            adjustments: classic_colour(adjustments),
            scene,
            cluster_metadata: None,
            axis_scores: Vec::new(),
            provenance: None,
            sample_weight: 1.0,
            white_points: None,
            light: None,
        }
    }

    /// Builder-style setter for cluster metadata.
    pub fn with_cluster_metadata(mut self, metadata: ClusterSampleMetadata) -> Self {
        self.cluster_metadata = Some(metadata);
        self
    }

    /// Builder-style helper for attaching native axis scores after
    /// construction (same no-ripple rationale as `with_cluster_metadata`).
    pub fn with_axis_scores(mut self, axis_scores: Vec<(String, String, f32)>) -> Self {
        self.axis_scores = axis_scores;
        self
    }

    /// Builder-style helper for attaching edit-provenance metadata (same
    /// no-ripple rationale as `with_cluster_metadata`).
    pub fn with_provenance(mut self, provenance: EditProvenance) -> Self {
        self.provenance = Some(provenance);
        self
    }

    /// Builder-style helper for the composite sample weight (provenance
    /// response weight × recency weight, computed by the caller).
    pub fn with_sample_weight(mut self, sample_weight: f32) -> Self {
        self.sample_weight = sample_weight;
        self
    }

    pub fn with_white_points(mut self, features: &ImageFeatures) -> Self {
        self.white_points = WhitePoints::from_features(features);
        self
    }

    pub fn with_light(mut self, features: &ImageFeatures) -> Self {
        self.light = light_offset_row(features);
        self
    }
}

/// Top value (most-confident) of `axis` within a flattened `(axis, value,
/// score)` list, or `None` when the axis is absent. Shared by training
/// (bucketing) and inference (lookup) so both read the same signal.
pub(crate) fn top_axis_value(
    axis_scores: &[(String, String, f32)],
    axis: &str,
) -> Option<(String, f32)> {
    axis_scores
        .iter()
        .filter(|(a, _, _)| a == axis)
        .max_by(|x, y| x.2.partial_cmp(&y.2).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, value, score)| (value.clone(), *score))
}

/// Residual bucket key for one sample under `spec`: the top value for
/// `spec.axis`, else the projected `SceneType` key. Must mirror
/// `blend::top_conditioning_for_residual`.
pub(crate) fn conditioning_bucket_key(
    spec: &ConditioningSpec,
    scene: Option<SceneType>,
    axis_scores: &[(String, String, f32)],
) -> Option<String> {
    if let Some((value, _)) = top_axis_value(axis_scores, &spec.axis) {
        return Some(value);
    }
    scene.map(scene_residual_key)
}

/// Per-sample context not recoverable from the feature vector: capture time
/// (recency, burst collapse) and the shoot key `event_id`.
#[derive(Debug, Clone)]
pub struct ClusterSampleMetadata {
    pub capture_time_seconds: Option<i64>,
    pub event_id: Option<String>,
}

/// `adjustments` with the colour of its Perceptual and Colorist sets carried
/// into Classic HSL and Calibration by the colour bridge, on the bridge's
/// fixed sample colours (a sample holds no frame). A develop with nothing to
/// carry, or one the bridge fails on, stays as it is. The record of machine
/// writes follows the levers the colour lands on.
fn classic_colour(adjustments: DevelopSettings) -> DevelopSettings {
    use redlnx_render::colour_bridge;
    if !colour_bridge::folds(&adjustments, ColourMode::Classic) {
        return adjustments;
    }
    match colour_bridge::convert(&adjustments, ColourMode::Classic, None) {
        Ok(mut conversion) => {
            crate::develop_record::carry(&adjustments, &mut conversion.develop);
            conversion.develop
        }
        Err(error) => {
            tracing::warn!(?error, "training sample colour kept outside Classic");
            adjustments
        }
    }
}

impl ClusterSampleMetadata {
    pub fn new(capture_time_seconds: Option<i64>, event_id: Option<String>) -> Self {
        Self {
            capture_time_seconds,
            event_id,
        }
    }
}

/// Minimum IQR width below which no outlier filtering is applied for a slider.
/// Prevents over-filtering when all values are clustered tightly.
const MIN_IQR_WIDTH: f64 = 5.0;

/// IQR multiplier for outlier bounds. Using 2.0 (instead of the classic 1.5)
/// to keep creative choices and only remove genuine data-entry errors.
const IQR_MULTIPLIER: f64 = 2.0;

/// Treat near-constant targets as a constant model instead of sending a
/// rank-deficient endpoint curve through SVD.
const CONSTANT_TARGET_EPSILON: f32 = 1e-6;

/// Coefficients above this range are usually SVD artifacts from near-singular
/// feature matrices and are unsafe to serialize/apply.
const MAX_REGRESSION_COEFFICIENT_ABS: f32 = 1_000_000.0;

/// Samples below this composite weight are dropped before the WLS fit: a
/// ~0 row adds nothing and pushes the SVD toward rank-deficiency.
const MIN_SAMPLE_WEIGHT: f32 = 1e-6;

/// The style of a set of develops: the global look, the white-balance
/// offsets, the light offsets of the equalizing sliders and the discrete
/// plan. One fit for every source, a collection or a union of them.
pub fn train_adaptive_model(samples: &[TrainingSample]) -> Option<AdaptiveRegressionModel> {
    // Wall-clock of the whole fit, logged per call; stage logs sit inside.
    let fit_start = std::time::Instant::now();
    let mut stage_started = std::time::Instant::now();
    let mut lap_ms = move || {
        let elapsed = stage_started.elapsed().as_millis() as u64;
        stage_started = std::time::Instant::now();
        elapsed
    };
    // Provenance hygiene first: retain only effective response observations.
    // Preset-bulk look observations never enter regression.
    let samples = filter_samples_by_provenance(samples);
    let samples = samples.as_slice();
    if samples.len() < MIN_REGRESSION_SAMPLES {
        return None;
    }

    let base_feature_len = samples
        .iter()
        .map(|s| s.features.len())
        .find(|len| *len > 0)?;

    // The only owned copy of the retained samples; every layer reads by index.
    let valid_samples: Vec<TrainingSample> = samples
        .iter()
        .filter(|s| {
            s.features.len() == base_feature_len && s.features.iter().all(|value| value.is_finite())
        })
        .cloned()
        .collect();

    // Composite weights (provenance response × recency), index-aligned with
    // `valid_samples`.
    let valid_weights: Vec<f32> = valid_samples.iter().map(|s| s.sample_weight).collect();

    let removed_invalid = samples.len() - valid_samples.len();
    if removed_invalid > 0 {
        tracing::warn!(
            total = samples.len(),
            kept = valid_samples.len(),
            removed = removed_invalid,
            feature_count = base_feature_len,
            "discarded invalid adaptive training samples"
        );
    }

    if valid_samples.len() < MIN_REGRESSION_SAMPLES {
        return None;
    }
    let prep_ms = lap_ms();

    // Axis names come from the first sample's axis_scores (feature length is
    // uniform, enforced above); both names and columns use `schema::axis_columns`.
    let feature_names: Vec<String> = assembled_feature_names_for(
        valid_samples
            .first()
            .map(|sample| sample.axis_scores.as_slice())
            .unwrap_or(&[]),
    );

    let mut model = AdaptiveRegressionModel {
        feature_names,
        estimator_version: ADAPTIVE_ESTIMATOR_MODE_FIRST_V1,
        global_look: robust_parametric_look(
            valid_samples
                .iter()
                .map(|sample| (&sample.adjustments, sample.sample_weight)),
        ),
        // White balance weighs every work alike; the sliders weigh every photo
        // alike (per-work weights cost exposure accuracy on the bench).
        white_balance_offsets: super::white_balance_offsets::fit(
            &valid_samples,
            &work_balanced_weights(&valid_samples, &valid_weights),
        ),
        slider_support: observed_slider_support(
            valid_samples
                .iter()
                .map(|sample| (&sample.adjustments, sample.sample_weight)),
        ),
        training_samples: valid_samples.len(),
        // Fresh models re-key residual conditioning onto the native event axis
        // (samples without native axes fall back to SceneType at keying time).
        conditioning: ConditioningSpec::event(),
        // model_kind / schema_version: the canonical linear-v1 defaults.
        ..Default::default()
    };
    model.global_look.extend(detail_look(&valid_samples));
    model.effect_look = effect_look(&valid_samples);
    let look_ms = lap_ms();

    // The equalizing sliders are learned as offsets from their neutral start
    // on the photo's light measures. All of them or none: without them they
    // keep the look. Every other slider takes the look: measured
    // leave-one-work-out on seven real jobs, a per-photo fit over the feature
    // vector predicted them worse in five jobs of seven.
    let offsets: HashMap<String, SliderRegressionModel> = SLIDER_SPECS
        .iter()
        .filter(|spec| super::is_equalizing_slider(spec.key))
        .filter_map(|spec| {
            fit_light_offset(spec, &valid_samples).map(|fit| (spec.key.to_string(), fit))
        })
        .collect();
    if offsets.len() == super::EQUALIZING_SLIDER_KEYS.len() {
        model.light_offsets = offsets;
    }
    let regression_ms = lap_ms();
    model.model_kind = redlnx_common::ADAPTIVE_MODEL_KIND_LINEAR_MODES_V1.to_string();

    // Discrete decision plan: B&W, camera profile and film simulation as
    // conditional statistics on the conditioning axis. Predict applies the
    // abstention gate, so a sparse catalog yields a plan that abstains.
    model.decision_plan = mine_decision_plan(&valid_samples, &model.conditioning);
    let plan_ms = lap_ms();

    tracing::info!(
        duration_ms = fit_start.elapsed().as_millis() as u64,
        prep_ms,
        look_ms,
        regression_ms,
        plan_ms,
        training_samples = model.training_samples,
        "adaptive model fit timing"
    );

    Some(model)
}

/// Indices of targets inside the IQR outlier bounds. Fewer than 4 values, or
/// an IQR below `MIN_IQR_WIDTH`, return every index.
pub(crate) fn filter_slider_outliers(targets: &[f32], _slider_key: &str) -> Vec<usize> {
    let finite_targets: Vec<(usize, f64)> = targets
        .iter()
        .enumerate()
        .filter_map(|(idx, value)| value.is_finite().then_some((idx, *value as f64)))
        .collect();

    if finite_targets.len() < 4 {
        return finite_targets.into_iter().map(|(idx, _)| idx).collect();
    }

    let mut sorted: Vec<f64> = finite_targets.iter().map(|(_, value)| *value).collect();
    sorted.sort_by(|a, b| a.total_cmp(b));

    let q1 = percentile_sorted(&sorted, 25.0);
    let q3 = percentile_sorted(&sorted, 75.0);
    let iqr = q3 - q1;

    if iqr < MIN_IQR_WIDTH {
        return finite_targets.into_iter().map(|(idx, _)| idx).collect();
    }

    let lower = q1 - IQR_MULTIPLIER * iqr;
    let upper = q3 + IQR_MULTIPLIER * iqr;

    finite_targets
        .into_iter()
        .filter(|(_, value)| *value >= lower && *value <= upper)
        .map(|(idx, _)| idx)
        .collect()
}

/// p-th percentile of a sorted slice, linear interpolation (numpy's default).
///
/// Panics if `sorted` is empty.
fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    debug_assert!(!sorted.is_empty());
    debug_assert!((0.0..=100.0).contains(&p));

    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }

    let rank = p / 100.0 * (n as f64 - 1.0);
    let lo = rank.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    let frac = rank - lo as f64;

    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}

/// Median of a non-empty set; 0 for an empty one.
pub(crate) fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => 0.0,
        len if len.is_multiple_of(2) => (values[middle - 1] + values[middle]) * 0.5,
        _ => values[middle],
    }
}

pub(crate) fn weighted_quantile(mut values: Vec<(f32, f32)>, quantile: f32) -> Option<f32> {
    values.retain(|(value, weight)| value.is_finite() && weight.is_finite() && *weight > 0.0);
    if values.is_empty() {
        return None;
    }
    values.sort_by(|left, right| left.0.total_cmp(&right.0));
    let total = values.iter().map(|(_, weight)| *weight).sum::<f32>();
    let threshold = total * quantile.clamp(0.0, 1.0);
    let mut cumulative = 0.0;
    for (value, weight) in &values {
        cumulative += *weight;
        if cumulative >= threshold {
            return Some(*value);
        }
    }
    values.last().map(|(value, _)| *value)
}

/// A lever's value on a sample's develop, with the sample's weight scaled by
/// whose the lever is.
fn weighted(spec: &SliderSpec, adjustments: &DevelopSettings, weight: f32) -> (f32, f32) {
    let weight = weight * lever_weight(adjustments, spec);
    ((spec.getter)(adjustments), weight)
}

pub(crate) fn robust_parametric_look<'a>(
    samples: impl IntoIterator<Item = (&'a DevelopSettings, f32)>,
) -> HashMap<String, f32> {
    let samples: Vec<(&DevelopSettings, f32)> = samples.into_iter().collect();
    let mut look_adjustments = DevelopSettings::default();
    for spec in SLIDER_SPECS
        .iter()
        .filter(|spec| !super::is_white_balance_slider(spec.key))
    {
        let values = samples
            .iter()
            .map(|(adjustments, weight)| weighted(spec, adjustments, *weight))
            .collect();
        if let Some(value) = weighted_quantile(values, 0.5) {
            (spec.setter)(&mut look_adjustments, value.clamp(spec.min, spec.max));
        }
    }

    let color_population: Vec<DevelopSettings> = samples
        .iter()
        .map(|(adjustments, _)| (*adjustments).clone())
        .collect();
    super::color_identity_guard::neutralize_bimodal_color_identity(
        &mut look_adjustments,
        &color_population,
    );

    SLIDER_SPECS
        .iter()
        .filter(|spec| !super::is_white_balance_slider(spec.key))
        .map(|spec| (spec.key.to_string(), (spec.getter)(&look_adjustments)))
        .collect()
}

/// The style's noise reduction and sharpening: the weighted median of each
/// Detail lever, as the look of the sliders.
fn detail_look(samples: &[TrainingSample]) -> impl Iterator<Item = (String, f32)> + '_ {
    DETAIL_SPECS.iter().filter_map(|spec| {
        let values = samples
            .iter()
            .map(|sample| weighted(spec, &sample.adjustments, sample.sample_weight))
            .collect();
        weighted_quantile(values, 0.5)
            .map(|value| (spec.key.to_string(), value.clamp(spec.min, spec.max)))
    })
}

/// The effects the style holds ([`EFFECT_PATHS`]): each one the training
/// photos use in their weighted majority, at the typical value of the photos
/// that use it ([`typical_value`]). An effect most photos leave off is not
/// learned.
fn effect_look(samples: &[TrainingSample]) -> BTreeMap<String, serde_json::Value> {
    let rest = serde_json::to_value(DevelopSettings::default()).unwrap_or_default();
    let develops: Vec<(serde_json::Value, f32)> = samples
        .iter()
        .filter(|sample| sample.sample_weight.is_finite() && sample.sample_weight > 0.0)
        .map(|sample| {
            (
                serde_json::to_value(&sample.adjustments).unwrap_or_default(),
                sample.sample_weight,
            )
        })
        .collect();
    let total: f32 = develops.iter().map(|(_, weight)| weight).sum();
    EFFECT_PATHS
        .iter()
        .filter_map(|&key| {
            let users: Vec<(&serde_json::Value, f32)> = develops
                .iter()
                .filter_map(|(develop, weight)| Some((develop.get(key)?, *weight)))
                .filter(|(value, _)| effect_in_use(value, rest.get(key)))
                .collect();
            let used: f32 = users.iter().map(|(_, weight)| weight).sum();
            (used * 2.0 > total).then(|| (key.to_string(), typical_value(&users)))
        })
        .collect()
}

/// An effect with an `enabled` switch is in use when it is on; any other one
/// when it stands away from its rest value.
fn effect_in_use(value: &serde_json::Value, rest: Option<&serde_json::Value>) -> bool {
    match value.get("enabled").and_then(serde_json::Value::as_bool) {
        Some(enabled) => enabled,
        None => Some(value) != rest,
    }
}

/// The typical value of one develop field over weighted values, one at least:
/// an object field by field, a number by its weighted median (an integer
/// stays an integer), any other value the one most weight holds.
fn typical_value(values: &[(&serde_json::Value, f32)]) -> serde_json::Value {
    use serde_json::Value;
    if let Some(Value::Object(fields)) = values
        .first()
        .map(|(value, _)| *value)
        .filter(|_| values.iter().all(|(value, _)| value.is_object()))
    {
        return Value::Object(
            fields
                .keys()
                .map(|key| {
                    let held: Vec<(&Value, f32)> = values
                        .iter()
                        .filter_map(|(value, weight)| Some((value.get(key)?, *weight)))
                        .collect();
                    (key.clone(), typical_value(&held))
                })
                .collect(),
        );
    }
    if values.iter().all(|(value, _)| value.is_number()) {
        let numbers = values
            .iter()
            .map(|(value, weight)| (value.as_f64().unwrap_or(0.0) as f32, *weight))
            .collect();
        if let Some(median) = weighted_quantile(numbers, 0.5) {
            return if values
                .iter()
                .all(|(value, _)| value.is_i64() || value.is_u64())
            {
                Value::from(median.round() as i64)
            } else {
                Value::from(median)
            };
        }
    }
    let weight_of = |held: &Value| -> f32 {
        values
            .iter()
            .filter(|(value, _)| *value == held)
            .map(|(_, weight)| weight)
            .sum()
    };
    values
        .iter()
        .map(|(value, _)| *value)
        .max_by(|left, right| weight_of(left).total_cmp(&weight_of(right)))
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn observed_slider_support<'a>(
    samples: impl IntoIterator<Item = (&'a DevelopSettings, f32)>,
) -> HashMap<String, SliderSupport> {
    let samples: Vec<(&DevelopSettings, f32)> = samples.into_iter().collect();
    SLIDER_SPECS
        .iter()
        .filter(|spec| !super::is_white_balance_slider(spec.key))
        .filter_map(|spec| {
            let values: Vec<(f32, f32)> = samples
                .iter()
                .map(|(adjustments, weight)| weighted(spec, adjustments, *weight))
                .collect();
            let lower = weighted_quantile(values.clone(), 0.02)?.clamp(spec.min, spec.max);
            let upper = weighted_quantile(values, 0.98)?.clamp(spec.min, spec.max);
            Some((
                spec.key.to_string(),
                SliderSupport {
                    lower: lower.min(upper),
                    upper: lower.max(upper),
                },
            ))
        })
        .collect()
}

/// One slider's weighted least-squares problem over row views. `weights` is
/// index-aligned with `rows`/`targets` (provenance response × recency); a
/// missing entry counts as `1.0`.
pub(crate) struct SliderProblem<'a> {
    pub(crate) rows: Vec<&'a [f32]>,
    pub(crate) targets: Vec<f32>,
    pub(crate) weights: Vec<f32>,
    pub(crate) min: f32,
    pub(crate) max: f32,
}

/// Fit one slider's regression by weighted least squares.
///
/// Rows of X and y are scaled by `sqrt(w_i)` before the SVD solve, which
/// minimizes `Σ wᵢ(yᵢ - xᵢ·b)²`; duplicating a sample equals doubling its weight.
/// All-`1.0` weights give the OLS fit bit-for-bit.
pub(crate) fn fit_slider_regression_rows(
    rows: &[&[f32]],
    targets: &[f32],
    weights: &[f32],
    min: f32,
    max: f32,
) -> Option<SliderRegressionModel> {
    fit_slider_regressions(&[SliderProblem {
        rows: rows.to_vec(),
        targets: targets.to_vec(),
        weights: weights.to_vec(),
        min,
        max,
    }])
    .pop()
    .flatten()
}

/// [`fit_slider_regression_rows`] for many sliders at once, index-aligned with
/// `problems`. Problems over the same weighted rows (the same row slices, the
/// same weights) share one design matrix: its SVD is computed once and solved
/// for each slider's targets. The decomposition is deterministic, so every
/// solution is bit-identical to the one a separate SVD gives. A corpus needs
/// one SVD plus one per distinct set of rows the outlier filters kept.
pub(crate) fn fit_slider_regressions(
    problems: &[SliderProblem<'_>],
) -> Vec<Option<SliderRegressionModel>> {
    let prepared: Vec<PreparedFit<'_>> = problems.par_iter().map(prepare_slider_fit).collect();
    let mut designs: HashMap<Vec<(usize, usize, u32)>, Vec<usize>> = HashMap::new();
    for (index, fit) in prepared.iter().enumerate() {
        if let PreparedFit::Solve { valid, .. } = fit {
            let key = valid
                .iter()
                .map(|(row, _, sqrt_w)| (row.as_ptr() as usize, row.len(), sqrt_w.to_bits()))
                .collect();
            designs.entry(key).or_default().push(index);
        }
    }
    let solved: Vec<(usize, Option<SliderRegressionModel>)> = designs
        .into_values()
        .collect::<Vec<_>>()
        .into_par_iter()
        .flat_map_iter(|members| {
            let PreparedFit::Solve { valid, .. } = &prepared[members[0]] else {
                unreachable!("only solvable fits are grouped");
            };
            let svd = weighted_design(valid).svd(true, true);
            members
                .into_iter()
                .map(|index| (index, solve_slider_fit(&svd, &prepared[index])))
                .collect::<Vec<_>>()
        })
        .collect();

    let mut fits: Vec<Option<SliderRegressionModel>> = prepared
        .into_iter()
        .map(|fit| match fit {
            PreparedFit::Done(fit) => fit,
            PreparedFit::Solve { .. } => None,
        })
        .collect();
    for (index, fit) in solved {
        fits[index] = fit;
    }
    fits
}

enum PreparedFit<'a> {
    Done(Option<SliderRegressionModel>),
    /// Usable rows as (row, normalized target, sqrt(weight)).
    Solve {
        valid: Vec<(&'a [f32], f32, f32)>,
        min: f32,
        max: f32,
    },
}

fn prepare_slider_fit<'a>(problem: &SliderProblem<'a>) -> PreparedFit<'a> {
    let SliderProblem {
        rows,
        targets,
        weights,
        min,
        max,
    } = problem;
    let (min, max) = (*min, *max);
    let Some(feature_count) = rows.first().map(|row| row.len()) else {
        return PreparedFit::Done(None);
    };
    if feature_count == 0 || targets.is_empty() {
        return PreparedFit::Done(None);
    }

    let range = max - min;
    if range <= 0.0 {
        return PreparedFit::Done(None);
    }

    // Normalize targets to [0, 1] so all sliders live in the same scale.
    let normalized_targets: Vec<f32> = targets.iter().map(|t| (*t - min) / range).collect();

    // Keep rows with matching length, finite inputs and weight above
    // `MIN_SAMPLE_WEIGHT`, as (row, normalized target, sqrt(weight)).
    let valid: Vec<(&[f32], f32, f32)> = rows
        .iter()
        .zip(normalized_targets.iter())
        .enumerate()
        .filter_map(|(idx, (features, target))| {
            let weight = weights.get(idx).copied().unwrap_or(1.0);
            let usable = features.len() == feature_count
                && features.iter().all(|value| value.is_finite())
                && target.is_finite()
                && weight.is_finite()
                && weight >= MIN_SAMPLE_WEIGHT;
            usable.then_some((*features, *target, weight.sqrt()))
        })
        .collect();

    if valid.is_empty() {
        return PreparedFit::Done(None);
    }

    let (target_min, target_max) = valid.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(min_value, max_value), (_, target, _)| (min_value.min(*target), max_value.max(*target)),
    );
    if target_max - target_min <= CONSTANT_TARGET_EPSILON {
        let normalized = (target_min + target_max) * 0.5;
        return PreparedFit::Done(Some(constant_slider_regression(
            normalized * range + min,
            feature_count,
            min,
            max,
        )));
    }
    PreparedFit::Solve { valid, min, max }
}

/// The sqrt(w)-scaled design matrix X (n × (feature_count+1)) with a leading
/// intercept column (1 → sqrt(w)).
fn weighted_design(valid: &[(&[f32], f32, f32)]) -> DMatrix<f64> {
    let cols = valid[0].0.len() + 1;
    let x_data: Vec<f64> = valid
        .iter()
        .flat_map(|(features, _, sqrt_w)| {
            let scale = *sqrt_w as f64;
            std::iter::once(scale).chain(features.iter().map(move |v| *v as f64 * scale))
        })
        .collect();
    DMatrix::from_row_slice(valid.len(), cols, &x_data)
}

fn solve_slider_fit(
    svd: &nalgebra::SVD<f64, nalgebra::Dyn, nalgebra::Dyn>,
    fit: &PreparedFit<'_>,
) -> Option<SliderRegressionModel> {
    let PreparedFit::Solve { valid, min, max } = fit else {
        return None;
    };
    let (min, max) = (*min, *max);
    let range = max - min;
    let y = DVector::from_vec(
        valid
            .iter()
            .map(|(_, target, sqrt_w)| *target as f64 * *sqrt_w as f64)
            .collect(),
    );

    // SVD-based least squares: removes near-zero singular values below epsilon,
    // providing implicit regularisation without requiring a hand-tuned lambda.
    let params_f64 = svd.solve(&y, 1e-8).ok()?;
    if !params_f64.iter().all(|value| value.is_finite()) {
        return None;
    }

    // Convert params back to original scale: prediction = params_norm * range + min
    // So: intercept_orig = intercept_norm * range + min, weights_orig = weights_norm * range
    let intercept = params_f64[0] as f32 * range + min;
    let weights: Vec<f32> = params_f64
        .iter()
        .skip(1)
        .map(|w| *w as f32 * range)
        .collect();

    if !intercept.is_finite()
        || intercept.abs() > MAX_REGRESSION_COEFFICIENT_ABS
        || !weights
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_REGRESSION_COEFFICIENT_ABS)
    {
        return None;
    }

    Some(SliderRegressionModel {
        intercept,
        weights,
        min,
        max,
    })
}

/// How far the photographer moves one equalizing slider from its neutral
/// start on the photo's light measures ([`neutral_slider`]), answered on the
/// photo's light row ([`light_offset_row`]) and pooled over the corpus. A
/// lever still where a writer left it says nothing of the photographer and
/// stays out, as a machine white does of the white offset. Huber ridge
/// ([`fit_huber_ridge_rows`]), deterministic. `None` under
/// [`MIN_REGRESSION_SAMPLES`] photos with a row, or with fewer photos than the
/// row has columns.
fn fit_light_offset(
    spec: &SliderSpec,
    samples: &[TrainingSample],
) -> Option<SliderRegressionModel> {
    let observed: Vec<(&[f32], f32, f32)> = samples
        .iter()
        .filter(|sample| !accepted(&sample.adjustments, spec))
        .filter_map(|sample| {
            let (row, measure) = sample.light.as_ref()?;
            let offset = (spec.getter)(&sample.adjustments) - neutral_slider(spec.key, measure);
            Some((row.as_slice(), offset, sample.sample_weight))
        })
        .filter(|(_, offset, weight)| offset.is_finite() && *weight >= MIN_SAMPLE_WEIGHT)
        .collect();
    if observed.len() < MIN_REGRESSION_SAMPLES {
        return None;
    }
    let rows: Vec<&[f32]> = observed.iter().map(|(row, _, _)| *row).collect();
    let offsets: Vec<f32> = observed.iter().map(|(_, offset, _)| *offset).collect();
    let weights: Vec<f32> = observed.iter().map(|(_, _, weight)| *weight).collect();
    let travel = spec.max - spec.min;
    fit_huber_ridge_rows(
        &rows,
        &offsets,
        &weights,
        light_step(spec.key),
        -travel,
        travel,
    )
}

/// The step an equalizing slider moves by: hundredths of a stop for the
/// exposure, units for the others.
pub(crate) fn light_step(key: &str) -> f32 {
    if key == "exposure" { 0.01 } else { 1.0 }
}

/// `weights` rescaled so every work (`event_id`; the samples without one
/// form one work) carries the same total, the mean weight unchanged: a work
/// of thousands of photos otherwise outvotes the others.
fn work_balanced_weights(samples: &[TrainingSample], weights: &[f32]) -> Vec<f32> {
    fn work(sample: &TrainingSample) -> Option<&str> {
        sample
            .cluster_metadata
            .as_ref()
            .and_then(|metadata| metadata.event_id.as_deref())
    }
    let mut totals: HashMap<Option<&str>, f64> = HashMap::new();
    for (sample, &weight) in samples.iter().zip(weights) {
        *totals.entry(work(sample)).or_default() += f64::from(weight.max(0.0));
    }
    totals.retain(|_, total| *total > 0.0);
    if totals.is_empty() {
        return weights.to_vec();
    }
    let share = totals.values().sum::<f64>() / totals.len() as f64;
    samples
        .iter()
        .zip(weights)
        .map(|(sample, &weight)| match totals.get(&work(sample)) {
            Some(total) => (f64::from(weight) * share / total) as f32,
            None => weight,
        })
        .collect()
}

/// Penalties [`fit_ridge_rows`] chooses from on standardized columns, in
/// half decades: 10^(k/2) for each k, from 10^-2 to 10^4.
const RIDGE_ALPHA_HALF_DECADES: std::ops::RangeInclusive<i32> = -4..=8;

/// Weighted ridge regression returned in the rows' own units. Columns are
/// centred and scaled by their weighted mean and deviation; the penalty is the
/// one with the lowest leave-one-out error, read in closed form from the hat
/// matrix of the SVD. A column without spread gets no weight.
fn fit_ridge_rows(
    rows: &[&[f32]],
    targets: &[f32],
    weights: &[f32],
    min: f32,
    max: f32,
) -> Option<SliderRegressionModel> {
    let columns = rows.first()?.len();
    let n = rows.len();
    if columns == 0 || n <= columns || targets.len() != n || weights.len() != n {
        return None;
    }
    let weight: Vec<f64> = weights.iter().map(|w| f64::from(w.max(0.0))).collect();
    let total: f64 = weight.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let weighted_mean =
        |value: &dyn Fn(usize) -> f64| (0..n).map(|i| weight[i] * value(i)).sum::<f64>() / total;
    let mean: Vec<f64> = (0..columns)
        .map(|c| weighted_mean(&|i| f64::from(rows[i][c])))
        .collect();
    let scale: Vec<f64> = (0..columns)
        .map(|c| weighted_mean(&|i| (f64::from(rows[i][c]) - mean[c]).powi(2)).sqrt())
        .collect();
    let target_mean = weighted_mean(&|i| f64::from(targets[i]));
    let x = DMatrix::from_fn(n, columns, |i, c| {
        if scale[c] > 1e-9 {
            weight[i].sqrt() * (f64::from(rows[i][c]) - mean[c]) / scale[c]
        } else {
            0.0
        }
    });
    let y = DVector::from_fn(n, |i, _| {
        weight[i].sqrt() * (f64::from(targets[i]) - target_mean)
    });
    let svd = x.svd(true, true);
    let (u, v_t) = (svd.u.as_ref()?, svd.v_t.as_ref()?);
    let singular = &svd.singular_values;
    let projected = u.transpose() * &y;

    let mut best: Option<(f64, DVector<f64>)> = None;
    for step in RIDGE_ALPHA_HALF_DECADES {
        let alpha = 10f64.powf(f64::from(step) * 0.5);
        let shrink: Vec<f64> = singular.iter().map(|s| s * s / (s * s + alpha)).collect();
        let mut loo = 0.0;
        for i in 0..n {
            let (mut fitted, mut leverage) = (0.0, weight[i] / total);
            for (k, shrink) in shrink.iter().enumerate() {
                fitted += u[(i, k)] * shrink * projected[k];
                leverage += u[(i, k)] * u[(i, k)] * shrink;
            }
            loo += ((y[i] - fitted) / (1.0 - leverage).max(1e-9)).powi(2);
        }
        if best.as_ref().is_none_or(|(error, _)| loo < *error) {
            let coefficients = DVector::from_iterator(
                singular.len(),
                singular
                    .iter()
                    .zip(&projected)
                    .map(|(s, p)| s / (s * s + alpha) * p),
            );
            best = Some((loo, v_t.transpose() * coefficients));
        }
    }
    let (_, standardized) = best?;
    let weights: Vec<f32> = (0..columns)
        .map(|c| {
            if scale[c] > 1e-9 {
                (standardized[c] / scale[c]) as f32
            } else {
                0.0
            }
        })
        .collect();
    let intercept = (target_mean
        - weights
            .iter()
            .zip(&mean)
            .map(|(w, m)| f64::from(*w) * m)
            .sum::<f64>()) as f32;
    (intercept.is_finite() && weights.iter().all(|w| w.is_finite())).then_some(
        SliderRegressionModel {
            intercept,
            weights,
            min,
            max,
        },
    )
}

/// Huber's threshold in standard deviations of the residuals: 95% of the
/// least-squares efficiency when they are normal.
const HUBER_THRESHOLD: f32 = 1.345;
/// A median absolute residual as a standard deviation, when they are normal.
const MEDIAN_TO_DEVIATION: f32 = 1.4826;
/// Reweighted fits of [`fit_huber_ridge_rows`] after the first.
const HUBER_PASSES: usize = 5;

/// [`fit_ridge_rows`] under Huber's loss: a residual counts as its square up
/// to the threshold and by its size past it, so a few develops far from the
/// rest do not bend the fit, and none is cut away. Solved by reweighting:
/// after each fit a row past the threshold keeps the share threshold over
/// residual of its weight, and the ridge is fitted again with its penalty
/// chosen anew. The threshold is [`HUBER_THRESHOLD`] deviations of the
/// residuals, read off their median, and at least `step`: residuals within
/// one step of the slider all weigh in full.
pub(crate) fn fit_huber_ridge_rows(
    rows: &[&[f32]],
    targets: &[f32],
    weights: &[f32],
    step: f32,
    min: f32,
    max: f32,
) -> Option<SliderRegressionModel> {
    let mut fit = fit_ridge_rows(rows, targets, weights, min, max)?;
    for _ in 0..HUBER_PASSES {
        let residuals: Vec<f32> = rows
            .iter()
            .zip(targets)
            .map(|(row, target)| (target - predict_with_intercept(&fit, row)).abs())
            .collect();
        let threshold =
            (HUBER_THRESHOLD * MEDIAN_TO_DEVIATION * median(residuals.clone())).max(step);
        let reweighted: Vec<f32> = weights
            .iter()
            .zip(&residuals)
            .map(|(weight, residual)| weight * (threshold / residual).min(1.0))
            .collect();
        fit = fit_ridge_rows(rows, targets, &reweighted, min, max)?;
    }
    Some(fit)
}

fn constant_slider_regression(
    value: f32,
    feature_count: usize,
    min: f32,
    max: f32,
) -> SliderRegressionModel {
    SliderRegressionModel {
        intercept: if value.is_finite() {
            value.clamp(min, max)
        } else {
            min
        },
        weights: vec![0.0; feature_count],
        min,
        max,
    }
}

/// Stable conditioning key for a `SceneType`. Mirrors
/// `redlnx_ml::scene_labels::scene_label_for_type`, kept local so the engine
/// does not depend on `redlnx_ml`.
pub(crate) fn scene_residual_key(scene: SceneType) -> String {
    match scene {
        SceneType::Landscape => "Landscape",
        SceneType::Desert => "Desert",
        SceneType::Snow => "Snow",
        SceneType::Forest => "Forest",
        SceneType::Water => "Water",
        SceneType::Architecture => "Architecture",
        SceneType::Urban => "Urban",
        SceneType::Street => "Street",
        SceneType::Indoor => "Indoor",
        SceneType::Studio => "Studio",
        SceneType::Portrait => "Portrait",
        SceneType::Wedding => "Wedding",
        SceneType::Ceremony => "Ceremony",
        SceneType::Wildlife => "Wildlife",
        SceneType::Underwater => "Underwater",
        SceneType::Astro => "Astro",
        SceneType::Food => "Food",
        SceneType::Concert => "Concert",
        SceneType::Sports => "Sports",
        SceneType::Document => "Document",
        SceneType::Night => "Night",
        SceneType::Macro => "Macro",
        SceneType::Product => "Product",
        SceneType::Monochrome => "Monochrome",
        SceneType::Panorama => "Panorama",
        SceneType::HDR => "HDR",
        SceneType::Generic => "Generic",
        SceneType::Unknown => "Unknown",
    }
    .to_string()
}

/// Mine the discrete [`DecisionPlan`] from the filtered samples, tallied
/// globally and per [`conditioning_bucket_key`] cell. No thresholds here: the
/// abstention gate lives at predict, tunable without re-mining.
fn mine_decision_plan(
    samples: &[TrainingSample],
    conditioning: &ConditioningSpec,
) -> redlnx_common::DecisionPlan {
    let mut plan = redlnx_common::DecisionPlan::default();

    for sample in samples {
        let adj = &sample.adjustments;
        let value = conditioning_bucket_key(conditioning, sample.scene, &sample.axis_scores);
        let value = value.as_deref();

        // B&W yes/no (broad signal: profile ∪ film-sim ∪ grayscale flag).
        plan.black_and_white.observe(value, adj.is_blackwhite());

        // Camera profile (typed; the parser already canonicalizes the naming
        // variants into the enum, so equality keying is normalized).
        plan.camera_profile.observe(value, &adj.camera_profile);

        // The Fuji look travels on the film simulation (the profile maps to the
        // Standard baseline). `None` is observed, not skipped, so a few Fuji
        // frames in a mixed catalog cannot out-vote the absence of a film sim.
        plan.film_simulation.observe(value, &adj.film_simulation);
    }

    log_decision_plan(&plan);
    plan
}

/// Info log of the mined plan for the two applied decisions (B&W, camera
/// profile): global share and the most populated cells, as the predict gate
/// sees them.
fn log_decision_plan(plan: &redlnx_common::DecisionPlan) {
    // B&W: global share, then the top-3 cells by support.
    let bw = &plan.black_and_white.global;
    let bw_share = if bw.support > 0 {
        bw.positive as f32 / bw.support as f32
    } else {
        0.0
    };
    let bw_cells = top_binary_cells(&plan.black_and_white.by_value, 3);
    tracing::info!(
        support = bw.support,
        positive = bw.positive,
        share = bw_share,
        top_cells = %bw_cells,
        "decision plan: black_and_white"
    );

    // Camera profile: global top value + its share, then the top-3 cells.
    let (cam_support, cam_top, cam_top_share) = global_top(&plan.camera_profile.global);
    let cam_cells = top_categorical_cells(&plan.camera_profile.by_value, 3);
    tracing::info!(
        support = cam_support,
        top = %cam_top,
        top_share = cam_top_share,
        top_cells = %cam_cells,
        "decision plan: camera_profile"
    );

    // Film simulation: same shape. `None` is a counted outcome, so a top of
    // `None` in the log means "the habit is no film sim", not "nothing mined".
    let (sim_support, sim_top, sim_top_share) = global_top(&plan.film_simulation.global);
    let sim_cells = top_categorical_cells(&plan.film_simulation.by_value, 3);
    tracing::info!(
        support = sim_support,
        top = %sim_top,
        top_share = sim_top_share,
        top_cells = %sim_cells,
        "decision plan: film_simulation"
    );
}

/// `(support, top-outcome label, top share)` of a categorical cell — the shape
/// every categorical axis logs.
fn global_top<T: std::fmt::Debug>(counts: &[(T, usize)]) -> (usize, String, f32) {
    let support: usize = counts.iter().map(|(_, c)| c).sum();
    let (top, share) = counts
        .iter()
        .max_by_key(|(_, c)| *c)
        .map(|(v, c)| (format!("{v:?}"), *c as f32 / support.max(1) as f32))
        .unwrap_or_else(|| ("<none>".to_string(), 0.0));
    (support, top, share)
}

/// `"cell(support,share); …"` for the N most-populated binary cells.
fn top_binary_cells(
    by_value: &std::collections::BTreeMap<String, redlnx_common::BinaryTally>,
    n: usize,
) -> String {
    let mut cells: Vec<(&String, &redlnx_common::BinaryTally)> = by_value.iter().collect();
    cells.sort_unstable_by_key(|c| std::cmp::Reverse(c.1.support));
    cells
        .into_iter()
        .take(n)
        .map(|(name, t)| {
            let share = if t.support > 0 {
                t.positive as f32 / t.support as f32
            } else {
                0.0
            };
            format!("{name}({},{:.2})", t.support, share)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// `"cell(support,top,share); …"` for the N most-populated categorical cells.
fn top_categorical_cells<T: std::fmt::Debug>(
    by_value: &std::collections::BTreeMap<String, Vec<(T, usize)>>,
    n: usize,
) -> String {
    let mut cells: Vec<(&String, &Vec<(T, usize)>)> = by_value.iter().collect();
    cells.sort_unstable_by_key(|(_, counts)| {
        std::cmp::Reverse(counts.iter().map(|(_, c)| c).sum::<usize>())
    });
    cells
        .into_iter()
        .take(n)
        .map(|(name, counts)| {
            let support: usize = counts.iter().map(|(_, c)| c).sum();
            let (top, share) = counts
                .iter()
                .max_by_key(|(_, c)| *c)
                .map(|(p, c)| (format!("{p:?}"), *c as f32 / support.max(1) as f32))
                .unwrap_or_else(|| ("<none>".to_string(), 0.0));
            format!("{name}({support},{top},{share:.2})")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "training_tests.rs"]
mod tests;
