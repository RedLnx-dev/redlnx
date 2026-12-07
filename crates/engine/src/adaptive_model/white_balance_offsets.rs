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

//! Relative white-balance fitting and prediction.
//!
//! Edited Kelvin/tint values are converted to offsets from the Develop's
//! automatic white point of the same photo before regression; the offset
//! answers to that point, to the camera's as-shot point and to the skin of the
//! largest face (seven columns, see [`WhitePoints::row`]). Prediction returns
//! actuator offsets only; the pipeline owns composition on the destination
//! photo's automatic point.

use redlnx_common::{
    AdaptiveRegressionModel, ImageFeatures, SliderRegressionModel, SliderSupport,
    WhiteBalanceOffsetModel,
};

use super::blend::predict_with_intercept;
use super::training::{
    TrainingSample, WhitePoints, filter_slider_outliers, fit_slider_regression_rows,
    weighted_quantile,
};

const MIRED_OFFSET_MIN: f32 = -500.0;
const MIRED_OFFSET_MAX: f32 = 500.0;
const TINT_OFFSET_MIN: f32 = -300.0;
const TINT_OFFSET_MAX: f32 = 300.0;

#[derive(Debug, Clone, Copy)]
struct OffsetObservation {
    row: [f32; 7],
    mired: f32,
    tint: f32,
    fit_weight: f32,
    look_weight: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PredictedWhiteBalanceOffsets {
    pub mired: f32,
    pub tint: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResolvedWhiteBalance {
    pub kelvin: i32,
    pub tint: i32,
    pub auto_kelvin: f32,
    pub auto_tint: f32,
    pub mired_offset: f32,
    pub tint_offset: f32,
}

/// `fit_weights`, index-aligned with `samples`, weigh the regression.
pub(super) fn fit(
    samples: &[TrainingSample],
    fit_weights: &[f32],
) -> Option<WhiteBalanceOffsetModel> {
    let mut observations = Vec::new();
    let mut unedited = 0usize;
    let mut excluded_white_points = 0usize;
    let mut machine_white = 0usize;

    for (sample, &fit_weight) in samples.iter().zip(fit_weights) {
        if sample.adjustments.temperature <= 0 {
            unedited += 1;
            continue;
        }
        // The offset is measured from the automatic point: a white still where
        // a writer left it says nothing of the photographer and stays out. One
        // whose temperature or tint the photographer set weighs in full.
        let machine = ["temperature", "tint"]
            .into_iter()
            .filter_map(crate::mood::levers::lever)
            .all(|spec| crate::develop_record::accepted(&sample.adjustments, spec));
        if machine {
            machine_white += 1;
            continue;
        }
        let Some((points, row)) = sample
            .white_points
            .and_then(|points| points.row().map(|row| (points, row)))
            .filter(|(_, row)| row.iter().all(|value| value.is_finite()))
        else {
            excluded_white_points += 1;
            continue;
        };
        let mired = 1e6 / sample.adjustments.temperature as f32 - row[0];
        let tint = sample.adjustments.tint as f32 - points.auto_tint;
        if !mired.is_finite() || !tint.is_finite() {
            excluded_white_points += 1;
            continue;
        }
        observations.push(OffsetObservation {
            row,
            mired: mired.clamp(MIRED_OFFSET_MIN, MIRED_OFFSET_MAX),
            tint: tint.clamp(TINT_OFFSET_MIN, TINT_OFFSET_MAX),
            fit_weight,
            look_weight: sample.sample_weight,
        });
    }

    tracing::info!(
        used = observations.len(),
        excluded_white_points,
        unedited,
        machine_white,
        "adaptive white-balance offset samples"
    );

    let mired_regression = fit_axis(
        &observations,
        |observation| observation.mired,
        MIRED_OFFSET_MIN,
        MIRED_OFFSET_MAX,
        "mired_offset",
    )?;
    let tint_regression = fit_axis(
        &observations,
        |observation| observation.tint,
        TINT_OFFSET_MIN,
        TINT_OFFSET_MAX,
        "tint_offset",
    )?;
    let global_mired_offset = weighted_quantile(
        observations
            .iter()
            .map(|observation| (observation.mired, observation.look_weight))
            .collect(),
        0.5,
    )?;
    let global_tint_offset = weighted_quantile(
        observations
            .iter()
            .map(|observation| (observation.tint, observation.look_weight))
            .collect(),
        0.5,
    )?;

    Some(WhiteBalanceOffsetModel {
        global_mired_offset,
        global_tint_offset,
        mired_regression,
        tint_regression,
        mired_support: observed_support(&observations, |observation| observation.mired)?,
        tint_support: observed_support(&observations, |observation| observation.tint)?,
        training_samples: observations.len(),
    })
}

fn fit_axis(
    observations: &[OffsetObservation],
    value: impl Fn(&OffsetObservation) -> f32,
    min: f32,
    max: f32,
    key: &str,
) -> Option<SliderRegressionModel> {
    let targets: Vec<f32> = observations.iter().map(&value).collect();
    let keep = filter_slider_outliers(&targets, key);
    let rows: Vec<&[f32]> = keep
        .iter()
        .map(|index| observations[*index].row.as_slice())
        .collect();
    let targets: Vec<f32> = keep
        .iter()
        .map(|index| value(&observations[*index]))
        .collect();
    let weights: Vec<f32> = keep
        .iter()
        .map(|index| observations[*index].fit_weight)
        .collect();
    fit_slider_regression_rows(&rows, &targets, &weights, min, max)
}

fn observed_support(
    observations: &[OffsetObservation],
    value: impl Fn(&OffsetObservation) -> f32,
) -> Option<SliderSupport> {
    let values: Vec<(f32, f32)> = observations
        .iter()
        .map(|observation| (value(observation), observation.look_weight))
        .collect();
    let lower = weighted_quantile(values.clone(), 0.02)?;
    let upper = weighted_quantile(values, 0.98)?;
    Some(SliderSupport {
        lower: lower.min(upper),
        upper: lower.max(upper),
    })
}

pub(crate) fn predict(
    model: &AdaptiveRegressionModel,
    points: &WhitePoints,
) -> Option<PredictedWhiteBalanceOffsets> {
    let offsets = model.white_balance_offsets.as_ref()?;
    let row = points.row();
    Some(PredictedWhiteBalanceOffsets {
        mired: predict_axis(
            &offsets.mired_regression,
            offsets.global_mired_offset,
            offsets.mired_support,
            row.as_ref().map(|row| row.as_slice()),
        ),
        tint: predict_axis(
            &offsets.tint_regression,
            offsets.global_tint_offset,
            offsets.tint_support,
            row.as_ref().map(|row| row.as_slice()),
        ),
    })
}

pub(crate) fn resolve(
    model: &AdaptiveRegressionModel,
    features: &ImageFeatures,
) -> Option<ResolvedWhiteBalance> {
    let Some(points) = WhitePoints::from_features(features) else {
        tracing::info!("learned white-balance offset skipped: automatic white point unavailable");
        return None;
    };
    let offsets = predict(model, &points)?;
    let auto_kelvin = points.auto_kelvin;
    let min_mired = 1e6 / 50_000.0 - 1e6 / auto_kelvin;
    let max_mired = 1e6 / 2_000.0 - 1e6 / auto_kelvin;
    let mired = offsets.mired.clamp(min_mired, max_mired);
    let kelvin = crate::set_match::kelvin_from_mired_offset(auto_kelvin, mired);
    let kelvin = (kelvin.round() as i32).clamp(2_000, 50_000);
    let tint = (points.auto_tint + offsets.tint)
        .round()
        .clamp(-150.0, 150.0) as i32;
    Some(ResolvedWhiteBalance {
        kelvin,
        tint,
        auto_kelvin,
        auto_tint: points.auto_tint,
        mired_offset: mired,
        tint_offset: offsets.tint,
    })
}

pub(crate) fn predict_axis(
    regression: &SliderRegressionModel,
    global: f32,
    support: SliderSupport,
    features: Option<&[f32]>,
) -> f32 {
    let predicted = features
        .filter(|features| features.len() == regression.weights.len())
        .map(|features| predict_with_intercept(regression, features))
        .filter(|value| value.is_finite())
        .unwrap_or(global);
    if support.lower.is_finite() && support.upper.is_finite() {
        predicted.clamp(
            support.lower.min(support.upper),
            support.lower.max(support.upper),
        )
    } else {
        predicted.clamp(regression.min, regression.max)
    }
}
