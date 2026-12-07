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

use redlnx_common::{DevelopSettings, ToneCurvePoint};

pub(crate) mod blend;
pub(crate) mod burst_collapse;
pub(crate) mod color_identity_guard;
pub(crate) mod features;
pub(crate) mod gated_style;
pub(crate) mod provenance;
pub(crate) mod schema;
pub mod software_provenance;
pub(crate) mod stable_hash;
pub(crate) mod style_choice;
pub(crate) mod training;
pub(crate) mod white_balance_offsets;
pub mod work_anchors;

/// Fixed X positions where the Point Tone Curve is sampled for training.
///
/// Endpoints capture black lift and white roll-off; the five intermediate
/// points capture the curve's shape (S-curve, lift).
pub(crate) const POINT_CURVE_GRID_X: [f32; 7] = [0.0, 0.125, 0.25, 0.5, 0.75, 0.875, 1.0];

const POINT_CURVE_GRID_TOLERANCE: f32 = 1e-4;

fn clamp_unit_finite(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The curve the render draws through `points`: the natural spline over the
/// points in order, their ends protected, held flat outside them.
fn point_curve_spline(points: &[ToneCurvePoint]) -> redlnx_render::spline::NaturalSpline {
    redlnx_render::spline::NaturalSpline::new(
        redlnx_common::protect_tone_curve_endpoints(points)
            .iter()
            .map(|point| [point.input, point.output])
            .collect(),
    )
}

/// The Y of a point curve at `x`, on the curve the render draws: a style
/// learns the shape the photographer saw, whatever points it was made with.
pub(crate) fn interpolate_point_curve_at(points: &[ToneCurvePoint], x: f32) -> f32 {
    point_curve_spline(points).sample_flat(clamp_unit_finite(x))
}

/// Insert or update a point curve control point at `x`.
///
/// If a point already exists within `POINT_CURVE_GRID_TOLERANCE` of `x` its
/// output is updated. Otherwise the new point is inserted preserving the
/// ascending-by-input invariant.
pub(crate) fn upsert_point_curve_at(points: &mut Vec<ToneCurvePoint>, x: f32, y: f32) {
    let x_clamped = clamp_unit_finite(x);
    let y_clamped = clamp_unit_finite(y);
    if let Some(idx) = points
        .iter()
        .position(|p| (p.input - x_clamped).abs() < POINT_CURVE_GRID_TOLERANCE)
    {
        points[idx] = ToneCurvePoint::new(x_clamped, y_clamped);
        return;
    }
    let insert_idx = points
        .iter()
        .position(|p| p.input > x_clamped)
        .unwrap_or(points.len());
    points.insert(insert_idx, ToneCurvePoint::new(x_clamped, y_clamped));
}

/// Replace the point curve with exactly the 7 grid X positions, preserving
/// the existing curve's shape via interpolation. Idempotent. Run before the
/// per-slider getter/setter loop so each setter writes a stable point without
/// disturbing the next getter's read.
pub(crate) fn ensure_point_curve_grid(points: &mut Vec<ToneCurvePoint>) {
    let resampled: Vec<ToneCurvePoint> = POINT_CURVE_GRID_X
        .iter()
        .map(|&x| ToneCurvePoint::new(x, interpolate_point_curve_at(points, x)))
        .collect();
    *points = resampled;
}

/// How far the drawn curve may move when grid points are taken off it: one
/// 8-bit step, the step the sidecar keeps a curve output in.
const POINT_CURVE_THIN_TOLERANCE: f32 = 1.0 / 255.0;

/// Steps the drawn curve is compared on.
const POINT_CURVE_THIN_STEPS: usize = 256;

fn drawn_point_curve(points: &[ToneCurvePoint]) -> Vec<f32> {
    let spline = point_curve_spline(points);
    (0..=POINT_CURVE_THIN_STEPS)
        .map(|step| spline.sample_flat(step as f32 / POINT_CURVE_THIN_STEPS as f32))
        .collect()
}

/// Take off a curve that stands on the grid the points it does not need: one
/// at a time, the one the drawn curve misses least, for as long as the curve
/// stays within a step of the one the grid drew. The seven points are how a
/// style samples a curve; a hand shapes one with two or three, and finds
/// here the ones that carry the shape. A curve on other points is left alone.
pub(crate) fn thin_point_curve_grid(points: &mut Vec<ToneCurvePoint>) {
    let on_grid = points.len() == POINT_CURVE_GRID_X.len()
        && points
            .iter()
            .zip(POINT_CURVE_GRID_X)
            .all(|(point, x)| (point.input - x).abs() < POINT_CURVE_GRID_TOLERANCE);
    if !on_grid {
        return;
    }
    let drawn = drawn_point_curve(points);
    while points.len() > 2 {
        let lightest = (1..points.len() - 1)
            .map(|index| {
                let mut without = points.clone();
                without.remove(index);
                let apart = drawn_point_curve(&without)
                    .iter()
                    .zip(&drawn)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                (index, apart)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match lightest {
            Some((index, apart)) if apart <= POINT_CURVE_THIN_TOLERANCE => {
                points.remove(index);
            }
            _ => break,
        }
    }
}

/// Slider keys that drive the Point Tone Curve. Used by inference to decide
/// whether to preflight-resample the curve to the grid.
pub(crate) const POINT_CURVE_SLIDER_KEYS: [&str; 7] = [
    "tc_point_y_0",
    "tc_point_y_125",
    "tc_point_y_25",
    "tc_point_y_50",
    "tc_point_y_75",
    "tc_point_y_875",
    "tc_point_y_100",
];

pub use blend::{apply_style_prediction, photo_levers};
pub use burst_collapse::{BurstCollapse, MINING_BURST_MAX_GAP_SECS, burst_collapse_factors};
pub use features::{
    CameraContextStats, ExposureContextStats, average_signatures, feature_signature,
    feature_vector, feature_vector_with_context,
};
pub use gated_style::{
    gated_style_camera_profile, gated_style_film_simulation, with_gated_style_choices,
};
pub use provenance::{
    DEFAULT_RECENCY_HALF_LIFE_DAYS, EditProvenance, PRESET_BULK_MIN_GROUP_SIZE,
    PresetBulkBaselinePlan, PresetBulkGroupPlan, ProvenanceIdentity, ProvenanceInput,
    ProvenancePlan, ProvenancePlanInput, ProvenanceWeighting, SliderDelta, TouchState,
    detect_provenance, filter_samples_by_provenance, is_adaptive_profile, is_response_sample,
    plan_provenance, recency_weight, weigh_samples,
};
pub use style_choice::{
    JOB_GAP_SECS, JOB_NEIGHBOURS, KIND_AXES, REACH_QUANTILE, affinity, choose_style, covers,
    kind_scores, kind_top, scene_signature,
};
pub use training::{ClusterSampleMetadata, TrainingSample, train_adaptive_model};
pub use work_anchors::{AnchorBinding, WorkAnchor, WorkAnchorInput, collect_work_anchors};

/// Read every lever the bench scores, the sliders of `SLIDER_SPECS`, the
/// Detail levers of `DETAIL_SPECS` then the unlearned ones of
/// `DETAIL_UNLEARNED_SPECS`, as `(key, value)` pairs in spec order, for
/// out-of-crate measurement (per-slider MAE) without exposing the spec tables.
pub fn slider_values(adjustments: &DevelopSettings) -> Vec<(&'static str, f32)> {
    SLIDER_SPECS
        .iter()
        .chain(&DETAIL_SPECS)
        .chain(&DETAIL_UNLEARNED_SPECS)
        .map(|spec| (spec.key, (spec.getter)(adjustments)))
        .collect()
}

pub fn normalized_slider_values(adjustments: &DevelopSettings) -> Vec<f32> {
    SLIDER_SPECS
        .iter()
        .map(|spec| {
            let value = (spec.getter)(adjustments);
            let range = spec.max - spec.min;
            if range > 0.0 && value.is_finite() {
                ((value - spec.min) / range).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .collect()
}

/// Below this many response samples the regression is not fitted at all and
/// the run yields no adaptive model. Public so the pre-train preflight gates
/// on the same number.
pub const MIN_REGRESSION_SAMPLES: usize = 24;

pub(crate) fn is_white_balance_slider(key: &str) -> bool {
    matches!(key, "temperature" | "tint")
}

pub(crate) const CAMERA_CONTEXT_FEATURE_NAMES: [&str; 14] = [
    "ctx_make_fuji",
    "ctx_make_sony",
    "ctx_make_canon",
    "ctx_make_nikon",
    "ctx_profile_fuji",
    "ctx_profile_adobe",
    "ctx_iso_norm",
    "ctx_focal_norm",
    "ctx_aperture_norm",
    "ctx_shutter_norm",
    "ctx_iso_high",
    "ctx_focal_wide",
    "ctx_focal_tele",
    "ctx_aperture_wide",
];

pub(crate) const BASE_FEATURE_NAMES: [&str; 14] = [
    "brightness",
    "dynamic_range",
    "saturation",
    "contrast",
    "noise",
    "sharpness",
    "warmth",
    "tint",
    "perceptual_lightness",
    "avg_chroma",
    "dominant_hue",
    "skin_tone_score",
    "color_cast_magnitude",
    "estimated_cct",
];

#[derive(Clone, Copy)]
pub(crate) struct SliderSpec {
    pub(crate) key: &'static str,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) getter: fn(&DevelopSettings) -> f32,
    pub(crate) setter: fn(&mut DevelopSettings, f32),
}

pub(crate) const SLIDER_SPECS: [SliderSpec; 70] = [
    // Basic tonal (6)
    SliderSpec {
        key: "exposure",
        min: -5.0,
        max: 5.0,
        getter: get_exposure,
        setter: set_exposure,
    },
    SliderSpec {
        key: "contrast",
        min: -100.0,
        max: 100.0,
        getter: get_contrast,
        setter: set_contrast,
    },
    SliderSpec {
        key: "highlights",
        min: -100.0,
        max: 100.0,
        getter: get_highlights,
        setter: set_highlights,
    },
    SliderSpec {
        key: "shadows",
        min: -100.0,
        max: 100.0,
        getter: get_shadows,
        setter: set_shadows,
    },
    SliderSpec {
        key: "whites",
        min: -100.0,
        max: 100.0,
        getter: get_whites,
        setter: set_whites,
    },
    SliderSpec {
        key: "blacks",
        min: -100.0,
        max: 100.0,
        getter: get_blacks,
        setter: set_blacks,
    },
    // Presence (5)
    SliderSpec {
        key: "texture",
        min: -100.0,
        max: 100.0,
        getter: get_texture,
        setter: set_texture,
    },
    SliderSpec {
        key: "clarity",
        min: -100.0,
        max: 100.0,
        getter: get_clarity,
        setter: set_clarity,
    },
    SliderSpec {
        key: "dehaze",
        min: -100.0,
        max: 100.0,
        getter: get_dehaze,
        setter: set_dehaze,
    },
    SliderSpec {
        key: "vibrance",
        min: -100.0,
        max: 100.0,
        getter: get_vibrance,
        setter: set_vibrance,
    },
    SliderSpec {
        key: "saturation",
        min: -100.0,
        max: 100.0,
        getter: get_saturation,
        setter: set_saturation,
    },
    // WB (2)
    SliderSpec {
        key: "temperature",
        min: 2000.0,
        max: 50000.0,
        getter: get_temperature,
        setter: set_temperature,
    },
    SliderSpec {
        key: "tint",
        min: -150.0,
        max: 150.0,
        getter: get_tint,
        setter: set_tint,
    },
    // Parametric tone curve (4)
    SliderSpec {
        key: "tc_param_highlights",
        min: -100.0,
        max: 100.0,
        getter: get_tc_param_highlights,
        setter: set_tc_param_highlights,
    },
    SliderSpec {
        key: "tc_param_lights",
        min: -100.0,
        max: 100.0,
        getter: get_tc_param_lights,
        setter: set_tc_param_lights,
    },
    SliderSpec {
        key: "tc_param_darks",
        min: -100.0,
        max: 100.0,
        getter: get_tc_param_darks,
        setter: set_tc_param_darks,
    },
    SliderSpec {
        key: "tc_param_shadows",
        min: -100.0,
        max: 100.0,
        getter: get_tc_param_shadows,
        setter: set_tc_param_shadows,
    },
    // HSL Hue (8)
    SliderSpec {
        key: "hsl_hue_red",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_red,
        setter: set_hsl_hue_red,
    },
    SliderSpec {
        key: "hsl_hue_orange",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_orange,
        setter: set_hsl_hue_orange,
    },
    SliderSpec {
        key: "hsl_hue_yellow",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_yellow,
        setter: set_hsl_hue_yellow,
    },
    SliderSpec {
        key: "hsl_hue_green",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_green,
        setter: set_hsl_hue_green,
    },
    SliderSpec {
        key: "hsl_hue_aqua",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_aqua,
        setter: set_hsl_hue_aqua,
    },
    SliderSpec {
        key: "hsl_hue_blue",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_blue,
        setter: set_hsl_hue_blue,
    },
    SliderSpec {
        key: "hsl_hue_purple",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_purple,
        setter: set_hsl_hue_purple,
    },
    SliderSpec {
        key: "hsl_hue_magenta",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_hue_magenta,
        setter: set_hsl_hue_magenta,
    },
    // HSL Saturation (8)
    SliderSpec {
        key: "hsl_sat_red",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_red,
        setter: set_hsl_sat_red,
    },
    SliderSpec {
        key: "hsl_sat_orange",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_orange,
        setter: set_hsl_sat_orange,
    },
    SliderSpec {
        key: "hsl_sat_yellow",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_yellow,
        setter: set_hsl_sat_yellow,
    },
    SliderSpec {
        key: "hsl_sat_green",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_green,
        setter: set_hsl_sat_green,
    },
    SliderSpec {
        key: "hsl_sat_aqua",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_aqua,
        setter: set_hsl_sat_aqua,
    },
    SliderSpec {
        key: "hsl_sat_blue",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_blue,
        setter: set_hsl_sat_blue,
    },
    SliderSpec {
        key: "hsl_sat_purple",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_purple,
        setter: set_hsl_sat_purple,
    },
    SliderSpec {
        key: "hsl_sat_magenta",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_sat_magenta,
        setter: set_hsl_sat_magenta,
    },
    // HSL Luminance (8)
    SliderSpec {
        key: "hsl_lum_red",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_red,
        setter: set_hsl_lum_red,
    },
    SliderSpec {
        key: "hsl_lum_orange",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_orange,
        setter: set_hsl_lum_orange,
    },
    SliderSpec {
        key: "hsl_lum_yellow",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_yellow,
        setter: set_hsl_lum_yellow,
    },
    SliderSpec {
        key: "hsl_lum_green",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_green,
        setter: set_hsl_lum_green,
    },
    SliderSpec {
        key: "hsl_lum_aqua",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_aqua,
        setter: set_hsl_lum_aqua,
    },
    SliderSpec {
        key: "hsl_lum_blue",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_blue,
        setter: set_hsl_lum_blue,
    },
    SliderSpec {
        key: "hsl_lum_purple",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_purple,
        setter: set_hsl_lum_purple,
    },
    SliderSpec {
        key: "hsl_lum_magenta",
        min: -100.0,
        max: 100.0,
        getter: get_hsl_lum_magenta,
        setter: set_hsl_lum_magenta,
    },
    // Color grading (14): hue and saturation of the shadows and highlights,
    // then their luminance, the midtone and global wheels, and the two
    // modifiers of the zones (see get_cg_blending).
    SliderSpec {
        key: "cg_shadow_hue",
        min: 0.0,
        max: 360.0,
        getter: get_cg_shadow_hue,
        setter: set_cg_shadow_hue,
    },
    SliderSpec {
        key: "cg_shadow_sat",
        min: 0.0,
        max: 100.0,
        getter: get_cg_shadow_sat,
        setter: set_cg_shadow_sat,
    },
    SliderSpec {
        key: "cg_high_hue",
        min: 0.0,
        max: 360.0,
        getter: get_cg_high_hue,
        setter: set_cg_high_hue,
    },
    SliderSpec {
        key: "cg_high_sat",
        min: 0.0,
        max: 100.0,
        getter: get_cg_high_sat,
        setter: set_cg_high_sat,
    },
    SliderSpec {
        key: "cg_shadow_lum",
        min: -100.0,
        max: 100.0,
        getter: get_cg_shadow_lum,
        setter: set_cg_shadow_lum,
    },
    SliderSpec {
        key: "cg_high_lum",
        min: -100.0,
        max: 100.0,
        getter: get_cg_high_lum,
        setter: set_cg_high_lum,
    },
    SliderSpec {
        key: "cg_mid_hue",
        min: 0.0,
        max: 360.0,
        getter: get_cg_mid_hue,
        setter: set_cg_mid_hue,
    },
    SliderSpec {
        key: "cg_mid_sat",
        min: 0.0,
        max: 100.0,
        getter: get_cg_mid_sat,
        setter: set_cg_mid_sat,
    },
    SliderSpec {
        key: "cg_mid_lum",
        min: -100.0,
        max: 100.0,
        getter: get_cg_mid_lum,
        setter: set_cg_mid_lum,
    },
    SliderSpec {
        key: "cg_global_hue",
        min: 0.0,
        max: 360.0,
        getter: get_cg_global_hue,
        setter: set_cg_global_hue,
    },
    SliderSpec {
        key: "cg_global_sat",
        min: 0.0,
        max: 100.0,
        getter: get_cg_global_sat,
        setter: set_cg_global_sat,
    },
    SliderSpec {
        key: "cg_global_lum",
        min: -100.0,
        max: 100.0,
        getter: get_cg_global_lum,
        setter: set_cg_global_lum,
    },
    SliderSpec {
        key: "cg_blending",
        min: 0.0,
        max: 100.0,
        getter: get_cg_blending,
        setter: set_cg_blending,
    },
    SliderSpec {
        key: "cg_balance",
        min: -100.0,
        max: 100.0,
        getter: get_cg_balance,
        setter: set_cg_balance,
    },
    // Calibration primaries (6)
    SliderSpec {
        key: "cal_red_hue",
        min: -100.0,
        max: 100.0,
        getter: get_cal_red_hue,
        setter: set_cal_red_hue,
    },
    SliderSpec {
        key: "cal_red_sat",
        min: -100.0,
        max: 100.0,
        getter: get_cal_red_sat,
        setter: set_cal_red_sat,
    },
    SliderSpec {
        key: "cal_green_hue",
        min: -100.0,
        max: 100.0,
        getter: get_cal_green_hue,
        setter: set_cal_green_hue,
    },
    SliderSpec {
        key: "cal_green_sat",
        min: -100.0,
        max: 100.0,
        getter: get_cal_green_sat,
        setter: set_cal_green_sat,
    },
    SliderSpec {
        key: "cal_blue_hue",
        min: -100.0,
        max: 100.0,
        getter: get_cal_blue_hue,
        setter: set_cal_blue_hue,
    },
    SliderSpec {
        key: "cal_blue_sat",
        min: -100.0,
        max: 100.0,
        getter: get_cal_blue_sat,
        setter: set_cal_blue_sat,
    },
    // Film simulation strength (1)
    SliderSpec {
        key: "film_sim_strength",
        min: -100.0,
        max: 100.0,
        getter: get_film_sim_strength,
        setter: set_film_sim_strength,
    },
    // Point tone curve sampled at the 7 `POINT_CURVE_GRID_X` positions.
    SliderSpec {
        key: "tc_point_y_0",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_0,
        setter: set_tc_point_y_0,
    },
    SliderSpec {
        key: "tc_point_y_125",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_125,
        setter: set_tc_point_y_125,
    },
    SliderSpec {
        key: "tc_point_y_25",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_25,
        setter: set_tc_point_y_25,
    },
    SliderSpec {
        key: "tc_point_y_50",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_50,
        setter: set_tc_point_y_50,
    },
    SliderSpec {
        key: "tc_point_y_75",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_75,
        setter: set_tc_point_y_75,
    },
    SliderSpec {
        key: "tc_point_y_875",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_875,
        setter: set_tc_point_y_875,
    },
    SliderSpec {
        key: "tc_point_y_100",
        min: 0.0,
        max: 1.0,
        getter: get_tc_point_y_100,
        setter: set_tc_point_y_100,
    },
    // Effects (1): post-crop vignette amount, gated on `enabled` (see
    // get_pcv_amount). Midpoint/feather are not learnable: with amount 0 they
    // have no neutral value, and the default 50 would become a phantom target.
    SliderSpec {
        key: "pcv_amount",
        min: -100.0,
        max: 100.0,
        getter: get_pcv_amount,
        setter: set_pcv_amount,
    },
];

/// The Detail panel's noise reduction and sharpening. A style holds them at
/// its look, the weighted median of the photographer's develops, on every
/// photo: measured leave-one-work-out on two photographers' works, ISO, body
/// and exposure explain at most 13% of their spread, and the style median
/// missed Luminance NR by 0.4 and 8.6 points where a rule on the photo's
/// noise and sharpness missed by 27 to 34. Outside `SLIDER_SPECS`, so
/// provenance and the anchors' sliders do not see them; the anchors move them
/// with the other Detail fields.
pub(crate) const DETAIL_SPECS: [SliderSpec; 7] = [
    SliderSpec {
        key: "nr_luminance",
        min: 0.0,
        max: 100.0,
        getter: get_nr_luminance,
        setter: set_nr_luminance,
    },
    SliderSpec {
        key: "nr_luminance_contrast",
        min: 0.0,
        max: 100.0,
        getter: get_nr_luminance_contrast,
        setter: set_nr_luminance_contrast,
    },
    SliderSpec {
        key: "nr_color",
        min: 0.0,
        max: 100.0,
        getter: get_nr_color,
        setter: set_nr_color,
    },
    SliderSpec {
        key: "sharpen_amount",
        min: 0.0,
        max: 150.0,
        getter: get_sharpen_amount,
        setter: set_sharpen_amount,
    },
    SliderSpec {
        key: "sharpen_radius",
        min: 0.5,
        max: 3.0,
        getter: get_sharpen_radius,
        setter: set_sharpen_radius,
    },
    SliderSpec {
        key: "sharpen_detail",
        min: 0.0,
        max: 100.0,
        getter: get_sharpen_detail,
        setter: set_sharpen_detail,
    },
    SliderSpec {
        key: "sharpen_masking",
        min: 0.0,
        max: 100.0,
        getter: get_sharpen_masking,
        setter: set_sharpen_masking,
    },
];

/// RedLnx's own effects a style learns as fixed values
/// (`AdaptiveRegressionModel::effect_look`): each one the training photos use
/// in their majority, at their typical value. The vignette amount is a slider
/// (`pcv_amount`); lens blur and light wrap read the photo's own depth and
/// masks, so a style does not hold them.
pub(crate) const EFFECT_PATHS: [&str; 13] = [
    "contrast_equalizer",
    "chroma_contrast",
    "grain",
    "soften",
    "bloom",
    "halation",
    "anamorphic",
    "pro_mist",
    "dark_orton",
    "crisp",
    "bleach_bypass",
    "split_toning",
    "colorize",
];

/// Detail levers no style learns: each photo keeps the value its develop
/// starts from. Measured leave-one-work-out on one photographer's works, they
/// follow a recipe per work (0 in three works, 50 in the other three), so the
/// style median missed half the works. Read only by `slider_values`, for the
/// bench.
const DETAIL_UNLEARNED_SPECS: [SliderSpec; 3] = [
    SliderSpec {
        key: "nr_luminance_detail",
        min: 0.0,
        max: 100.0,
        getter: get_nr_luminance_detail,
        setter: set_nr_luminance_detail,
    },
    SliderSpec {
        key: "nr_color_detail",
        min: 0.0,
        max: 100.0,
        getter: get_nr_color_detail,
        setter: set_nr_color_detail,
    },
    SliderSpec {
        key: "nr_color_smoothness",
        min: 0.0,
        max: 100.0,
        getter: get_nr_color_smoothness,
        setter: set_nr_color_smoothness,
    },
];

pub(crate) const EQUALIZING_SLIDER_KEYS: [&str; 5] =
    ["exposure", "highlights", "shadows", "whites", "blacks"];

pub(crate) fn is_equalizing_slider(key: &str) -> bool {
    EQUALIZING_SLIDER_KEYS.contains(&key)
}

/// The equalizing sliders of a develop, in [`EQUALIZING_SLIDER_KEYS`] order.
pub(crate) fn equalizing_values(
    adjustments: &DevelopSettings,
) -> [f32; EQUALIZING_SLIDER_KEYS.len()] {
    EQUALIZING_SLIDER_KEYS.map(|key| {
        SLIDER_SPECS
            .iter()
            .find(|spec| spec.key == key)
            .map_or(0.0, |spec| (spec.getter)(adjustments))
    })
}

/// Write the equalizing sliders back, in [`EQUALIZING_SLIDER_KEYS`] order.
pub(crate) fn set_equalizing_values(
    adjustments: &mut DevelopSettings,
    values: [f32; EQUALIZING_SLIDER_KEYS.len()],
) {
    for (key, value) in EQUALIZING_SLIDER_KEYS.into_iter().zip(values) {
        if let Some(spec) = SLIDER_SPECS.iter().find(|spec| spec.key == key) {
            (spec.setter)(adjustments, value);
        }
    }
}

/// Generate getter/setter function pairs for slider fields on `DevelopSettings`.
/// - `f32` variant: field is already f32, direct access
/// - `i32` variant: field is i32, getter casts to f32, setter rounds back to i32
macro_rules! slider_fn {
    (f32 $getter:ident, $setter:ident, $($field:ident).+) => {
        fn $getter(a: &DevelopSettings) -> f32 { a.$($field).+ }
        fn $setter(a: &mut DevelopSettings, v: f32) { a.$($field).+ = v; }
    };
    (i32 $getter:ident, $setter:ident, $($field:ident).+) => {
        fn $getter(a: &DevelopSettings) -> f32 { a.$($field).+ as f32 }
        fn $setter(a: &mut DevelopSettings, v: f32) { a.$($field).+ = v.round() as i32; }
    };
}

// Basic tonal
slider_fn!(f32 get_exposure, set_exposure, exposure);
slider_fn!(i32 get_contrast, set_contrast, contrast);
slider_fn!(i32 get_highlights, set_highlights, highlights);
slider_fn!(i32 get_shadows, set_shadows, shadows);
slider_fn!(i32 get_whites, set_whites, whites);
slider_fn!(i32 get_blacks, set_blacks, blacks);
// Presence
slider_fn!(i32 get_texture, set_texture, texture);
slider_fn!(i32 get_clarity, set_clarity, clarity);
slider_fn!(i32 get_dehaze, set_dehaze, dehaze);
slider_fn!(i32 get_vibrance, set_vibrance, vibrance);
slider_fn!(i32 get_saturation, set_saturation, saturation);
// White balance
slider_fn!(i32 get_temperature, set_temperature, temperature);
slider_fn!(i32 get_tint, set_tint, tint);
// Parametric tone curve
slider_fn!(f32 get_tc_param_highlights, set_tc_param_highlights, tone_curve_settings.parametric.highlights);
slider_fn!(f32 get_tc_param_lights, set_tc_param_lights, tone_curve_settings.parametric.lights);
slider_fn!(f32 get_tc_param_darks, set_tc_param_darks, tone_curve_settings.parametric.darks);
slider_fn!(f32 get_tc_param_shadows, set_tc_param_shadows, tone_curve_settings.parametric.shadows);
// HSL Hue
slider_fn!(i32 get_hsl_hue_red, set_hsl_hue_red, hsl.red.hue);
slider_fn!(i32 get_hsl_hue_orange, set_hsl_hue_orange, hsl.orange.hue);
slider_fn!(i32 get_hsl_hue_yellow, set_hsl_hue_yellow, hsl.yellow.hue);
slider_fn!(i32 get_hsl_hue_green, set_hsl_hue_green, hsl.green.hue);
slider_fn!(i32 get_hsl_hue_aqua, set_hsl_hue_aqua, hsl.aqua.hue);
slider_fn!(i32 get_hsl_hue_blue, set_hsl_hue_blue, hsl.blue.hue);
slider_fn!(i32 get_hsl_hue_purple, set_hsl_hue_purple, hsl.purple.hue);
slider_fn!(i32 get_hsl_hue_magenta, set_hsl_hue_magenta, hsl.magenta.hue);
// HSL Saturation
slider_fn!(i32 get_hsl_sat_red, set_hsl_sat_red, hsl.red.saturation);
slider_fn!(i32 get_hsl_sat_orange, set_hsl_sat_orange, hsl.orange.saturation);
slider_fn!(i32 get_hsl_sat_yellow, set_hsl_sat_yellow, hsl.yellow.saturation);
slider_fn!(i32 get_hsl_sat_green, set_hsl_sat_green, hsl.green.saturation);
slider_fn!(i32 get_hsl_sat_aqua, set_hsl_sat_aqua, hsl.aqua.saturation);
slider_fn!(i32 get_hsl_sat_blue, set_hsl_sat_blue, hsl.blue.saturation);
slider_fn!(i32 get_hsl_sat_purple, set_hsl_sat_purple, hsl.purple.saturation);
slider_fn!(i32 get_hsl_sat_magenta, set_hsl_sat_magenta, hsl.magenta.saturation);
// HSL Luminance
slider_fn!(i32 get_hsl_lum_red, set_hsl_lum_red, hsl.red.luminance);
slider_fn!(i32 get_hsl_lum_orange, set_hsl_lum_orange, hsl.orange.luminance);
slider_fn!(i32 get_hsl_lum_yellow, set_hsl_lum_yellow, hsl.yellow.luminance);
slider_fn!(i32 get_hsl_lum_green, set_hsl_lum_green, hsl.green.luminance);
slider_fn!(i32 get_hsl_lum_aqua, set_hsl_lum_aqua, hsl.aqua.luminance);
slider_fn!(i32 get_hsl_lum_blue, set_hsl_lum_blue, hsl.blue.luminance);
slider_fn!(i32 get_hsl_lum_purple, set_hsl_lum_purple, hsl.purple.luminance);
slider_fn!(i32 get_hsl_lum_magenta, set_hsl_lum_magenta, hsl.magenta.luminance);
// Color grading
slider_fn!(i32 get_cg_shadow_hue, set_cg_shadow_hue, shadows_tint.hue);
slider_fn!(i32 get_cg_shadow_sat, set_cg_shadow_sat, shadows_tint.saturation);
slider_fn!(i32 get_cg_high_hue, set_cg_high_hue, highlights_tint.hue);
slider_fn!(i32 get_cg_high_sat, set_cg_high_sat, highlights_tint.saturation);
slider_fn!(i32 get_cg_shadow_lum, set_cg_shadow_lum, shadows_tint.luminance);
slider_fn!(i32 get_cg_high_lum, set_cg_high_lum, highlights_tint.luminance);
slider_fn!(i32 get_cg_mid_hue, set_cg_mid_hue, midtones_tint.hue);
slider_fn!(i32 get_cg_mid_sat, set_cg_mid_sat, midtones_tint.saturation);
slider_fn!(i32 get_cg_mid_lum, set_cg_mid_lum, midtones_tint.luminance);
slider_fn!(i32 get_cg_global_hue, set_cg_global_hue, global_tint.hue);
slider_fn!(i32 get_cg_global_sat, set_cg_global_sat, global_tint.saturation);
slider_fn!(i32 get_cg_global_lum, set_cg_global_lum, global_tint.luminance);
// Calibration
slider_fn!(f32 get_cal_red_hue, set_cal_red_hue, calibration.red_hue);
slider_fn!(f32 get_cal_red_sat, set_cal_red_sat, calibration.red_saturation);
slider_fn!(f32 get_cal_green_hue, set_cal_green_hue, calibration.green_hue);
slider_fn!(f32 get_cal_green_sat, set_cal_green_sat, calibration.green_saturation);
slider_fn!(f32 get_cal_blue_hue, set_cal_blue_hue, calibration.blue_hue);
slider_fn!(f32 get_cal_blue_sat, set_cal_blue_sat, calibration.blue_saturation);
// Film simulation
slider_fn!(i32 get_film_sim_strength, set_film_sim_strength, film_simulation_strength);
// Detail panel
slider_fn!(i32 get_nr_luminance, set_nr_luminance, noise_reduction.luminance);
slider_fn!(i32 get_nr_luminance_detail, set_nr_luminance_detail, noise_reduction.luminance_detail);
slider_fn!(i32 get_nr_luminance_contrast, set_nr_luminance_contrast, noise_reduction.luminance_contrast);
slider_fn!(i32 get_nr_color, set_nr_color, color_noise_reduction.amount);
slider_fn!(i32 get_nr_color_detail, set_nr_color_detail, color_noise_reduction.detail);
slider_fn!(i32 get_nr_color_smoothness, set_nr_color_smoothness, color_noise_reduction.smoothness);
slider_fn!(i32 get_sharpen_amount, set_sharpen_amount, sharpening.amount);
slider_fn!(f32 get_sharpen_radius, set_sharpen_radius, sharpening.radius);
slider_fn!(i32 get_sharpen_detail, set_sharpen_detail, sharpening.detail);
slider_fn!(i32 get_sharpen_masking, set_sharpen_masking, sharpening.masking);

// Point tone curve samplers: interpolate Y at fixed X; the setter upserts at
// the same X. With the grid resample in `predict_parametric`,
// successive setters do not disturb each other's reads.
fn get_tc_point_y_0(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.0)
}
fn set_tc_point_y_0(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.0, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_125(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.125)
}
fn set_tc_point_y_125(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.125, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_25(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.25)
}
fn set_tc_point_y_25(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.25, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_50(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.5)
}
fn set_tc_point_y_50(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.5, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_75(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.75)
}
fn set_tc_point_y_75(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.75, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_875(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 0.875)
}
fn set_tc_point_y_875(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 0.875, v);
    a.tone_curve_settings.use_point_curve = true;
}
fn get_tc_point_y_100(a: &DevelopSettings) -> f32 {
    interpolate_point_curve_at(&a.tone_curve_settings.point_curve.points, 1.0)
}
fn set_tc_point_y_100(a: &mut DevelopSettings, v: f32) {
    upsert_point_curve_at(&mut a.tone_curve_settings.point_curve.points, 1.0, v);
    a.tone_curve_settings.use_point_curve = true;
}

/// Blending and Balance shape the zones the wheels push in, so they read as
/// untouched while every wheel is at rest: an imported develop carries the
/// converter's default Blending whether or not it grades, and that default
/// must not become a model target or the sign of a hand.
fn grading_wheels_active(a: &DevelopSettings) -> bool {
    [
        &a.shadows_tint,
        &a.midtones_tint,
        &a.highlights_tint,
        &a.global_tint,
    ]
    .iter()
    .any(|wheel| wheel.saturation != 0 || wheel.luminance != 0)
}
fn get_cg_blending(a: &DevelopSettings) -> f32 {
    if grading_wheels_active(a) {
        a.color_grading_blending as f32
    } else {
        0.0
    }
}
fn set_cg_blending(a: &mut DevelopSettings, v: f32) {
    a.color_grading_blending = v.round() as i32;
}
fn get_cg_balance(a: &DevelopSettings) -> f32 {
    if grading_wheels_active(a) {
        a.split_toning_balance as f32
    } else {
        0.0
    }
}
fn set_cg_balance(a: &mut DevelopSettings, v: f32) {
    a.split_toning_balance = v.round() as i32;
}

/// Post-crop vignette amount, gated on `enabled`. A disabled vignette reads as
/// 0 (neutral) even when a nonzero amount is stored, so disabled effects do not
/// become model targets. Mirrors the XMP parse/write convention
/// (`enabled = |amount| > 0.01`).
fn get_pcv_amount(a: &DevelopSettings) -> f32 {
    if a.post_crop_vignette.enabled {
        a.post_crop_vignette.amount
    } else {
        0.0
    }
}
fn set_pcv_amount(a: &mut DevelopSettings, v: f32) {
    a.post_crop_vignette.amount = v;
    a.post_crop_vignette.enabled = v.abs() > 0.01;
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
mod tests;
