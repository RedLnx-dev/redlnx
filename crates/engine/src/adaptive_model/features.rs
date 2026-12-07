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

use redlnx_common::profile_bridge::profile_brand;
use redlnx_common::{DevelopSettings, FeatureSignature, ImageFeatures, LightMeasure};
use redlnx_ml::scene_multiaxis::{EVENT_NONE_VALUE, prediction_from_flat};

use super::CAMERA_CONTEXT_FEATURE_NAMES;
use crate::auto_white_archive::MEASURE_VERSION;

/// The 14 base image-statistic columns. Scene identity lives in the by-name
/// `axis:<axis>:<value>` block that [`feature_vector_with_context`] appends.
pub fn feature_vector(features: &ImageFeatures) -> Vec<f32> {
    vec![
        clamp_unit_finite(features.color_distribution.avg_brightness / 100.0),
        clamp_unit_finite(features.dynamic_range / 12.0),
        clamp_unit_finite(features.color_distribution.avg_saturation / 100.0),
        clamp_unit_finite(features.color_distribution.contrast / 100.0),
        clamp_unit_finite(features.noise_level / 100.0),
        clamp_unit_finite(features.focus_metrics.sharpness_score / 100.0),
        clamp_unit_finite((features.color_distribution.warmth + 100.0) / 200.0),
        clamp_unit_finite((features.color_distribution.tint + 100.0) / 200.0),
        // Lab/LCH perceptual color features
        clamp_unit_finite(features.color_distribution.perceptual_lightness / 100.0),
        clamp_unit_finite(features.color_distribution.avg_chroma / 100.0),
        clamp_unit_finite(features.color_distribution.dominant_hue / 360.0),
        clamp_unit_finite(features.color_distribution.skin_tone_score),
        clamp_unit_finite(features.color_distribution.color_cast_magnitude / 50.0),
        // Normalize CCT: map 2000-15000K range to [0, 1] (source can produce up to 15000K)
        clamp_unit_finite(
            (features.color_distribution.estimated_cct as f32 - 2000.0).max(0.0) / 13000.0,
        ),
    ]
}

pub fn feature_vector_with_context(
    features: &ImageFeatures,
    context: Option<&DevelopSettings>,
) -> Vec<f32> {
    let mut fv = feature_vector(features);

    if let Some(context) = context {
        let make = context
            .camera_make
            .as_deref()
            .unwrap_or_default()
            .to_lowercase();
        fv.push(if make.contains("fujifilm") || make == "fuji" {
            1.0
        } else {
            0.0
        });
        fv.push(if make.contains("sony") { 1.0 } else { 0.0 });
        fv.push(if make.contains("canon") { 1.0 } else { 0.0 });
        fv.push(if make.contains("nikon") { 1.0 } else { 0.0 });

        fv.push(if profile_brand(&context.camera_profile) == "Fujifilm" {
            1.0
        } else {
            0.0
        });
        fv.push(if profile_brand(&context.camera_profile) == "Adobe" {
            1.0
        } else {
            0.0
        });

        // Shared with CameraContextStats so both agree on the source. `None`
        // stays 0.0: trained models expect that fallback.
        let (iso_opt, focal_opt, aperture_opt, shutter_opt) =
            resolve_shooting_context(context, features);
        let iso = iso_opt.unwrap_or(0) as f32;
        let focal_length = focal_opt.unwrap_or(0.0);
        let aperture = aperture_opt.unwrap_or(0.0);
        let shutter = shutter_opt.unwrap_or(0.0);

        fv.push(normalize_iso(iso));
        fv.push(normalize_focal_length(focal_length));
        fv.push(normalize_aperture(aperture));
        fv.push(normalize_shutter_speed(shutter));
        fv.push(if iso >= 1600.0 { 1.0 } else { 0.0 });
        fv.push(if focal_length > 0.0 && focal_length < 35.0 {
            1.0
        } else {
            0.0
        });
        fv.push(if focal_length >= 85.0 { 1.0 } else { 0.0 });
        fv.push(if aperture > 0.0 && aperture <= 2.0 {
            1.0
        } else {
            0.0
        });
    } else {
        fv.extend(std::iter::repeat_n(0.0, CAMERA_CONTEXT_FEATURE_NAMES.len()));
    }

    fv.extend(exposure_feature_values(features));

    // Axis block: one column per emitted (axis, value), in the order
    // `axis_columns` shares with the names schema. Empty for a flat classifier.
    for (_name, score) in super::schema::axis_columns(&features.axis_scores) {
        fv.push(clamp_unit_finite(score));
    }

    // Const prefix matches the registry; total = prefix + `axis_scores.len()`
    // (pairs are unique).
    debug_assert_eq!(
        fv.len(),
        super::schema::assembled_feature_len() + features.axis_scores.len(),
        "feature_vector_with_context drifted from the FEATURE_BLOCKS registry"
    );

    fv
}

fn exposure_feature_values(features: &ImageFeatures) -> [f32; 12] {
    let Some([p05, p25, p50, p75, p95]) = luminance_quantiles(features) else {
        return [0.0; 12];
    };
    let exposure = features.exposure_metrics;
    [
        clamp_unit_finite((exposure.exposure_value + 2.5) / 5.0),
        clamp_unit_finite(exposure.shadow_clipping / 100.0),
        clamp_unit_finite(exposure.highlight_clipping / 100.0),
        clamp_unit_finite(exposure.shadow_detail / 100.0),
        clamp_unit_finite(exposure.highlight_detail / 100.0),
        clamp_unit_finite((exposure.midtone_balance + 1.0) * 0.5),
        p05,
        p25,
        p50,
        p75,
        p95,
        1.0,
    ]
}

/// The preview's lightness percentiles p05, p25, p50, p75 and p95, 0..1;
/// `None` without a full, non-empty luminance histogram.
fn luminance_quantiles(features: &ImageFeatures) -> Option<[f32; 5]> {
    let histogram = features.histogram.as_ref()?;
    let total = histogram
        .luminance
        .iter()
        .take(256)
        .map(|&v| u64::from(v))
        .sum::<u64>();
    if histogram.luminance.len() < 256 || total == 0 {
        return None;
    }
    Some(
        [0.05, 0.25, 0.50, 0.75, 0.95]
            .map(|quantile| luminance_percentile(&histogram.luminance, total, quantile)),
    )
}

/// Columns of [`light_row`], and the ones a probe's light measures are
/// carried along to the other photos of its sequence with: the preview's p95
/// and mean L*, and the exposure value at ISO 100.
pub(crate) const LIGHT_COLUMNS: usize = 20 + LIGHT_SUBJECTS.len();
pub(crate) const LIGHT_P95: usize = 4;
pub(crate) const LIGHT_LIGHTNESS: usize = 5;
pub(crate) const LIGHT_EV100: usize = 7;

/// The scene model's `subject` values the light row carries the presence of,
/// in column order.
const LIGHT_SUBJECTS: [&str; 7] = [
    "person",
    "animal",
    "food",
    "object",
    "architecture",
    "nature-scape",
    "document",
];

/// Columns of [`light_offset_row`]: the light row, then ten from the light
/// measures.
pub(crate) const LIGHT_OFFSET_COLUMNS: usize = LIGHT_COLUMNS + 10;

/// The photo's light in absolute terms, the columns the equalizing sliders
/// answer to: the preview's tone (lightness percentiles p05–p95, mean L*,
/// mean chroma), the exposure the camera chose (EV100 = log2(N²/t) −
/// log2(ISO/100), flash), the camera's as-shot white point (mired, tint) and
/// the faces (present, count, largest area, L* of the largest and the
/// area-weighted L*, both also less the frame's L*, skin a*/b*). Without a
/// face the face lightness is the frame's and the skin columns are zero.
/// Last, the presence of each kind of subject ([`subject_presence`]), so the
/// light learns how bright each kind is made.
/// `None` without a histogram, the shooting triplet or the as-shot point.
pub(crate) fn light_row(features: &ImageFeatures) -> Option<[f32; LIGHT_COLUMNS]> {
    let [p05, p25, p50, p75, p95] = luminance_quantiles(features)?;
    let exif = &features.exif;
    let (aperture, shutter, iso) = (exif.aperture?, exif.shutter_speed?, exif.iso?);
    if aperture <= 0.0 || shutter <= 0.0 || iso == 0 {
        return None;
    }
    let ev100 = (aperture * aperture / shutter).log2() - (iso as f32 / 100.0).log2();
    let color = &features.color_distribution;
    if color.camera_neutral_cct == 0 || !color.camera_neutral_tint.is_finite() {
        return None;
    }
    let frame = color.perceptual_lightness;
    let (present, face) = match features.faces.filter(|faces| faces.count > 0) {
        Some(faces) => (1.0, faces),
        None => (
            0.0,
            redlnx_common::FaceLight {
                largest_lightness: frame,
                weighted_lightness: frame,
                ..Default::default()
            },
        ),
    };
    let mut row = [0.0; LIGHT_COLUMNS];
    let (measured, subjects) = row.split_at_mut(LIGHT_COLUMNS - LIGHT_SUBJECTS.len());
    measured.copy_from_slice(&[
        p05,
        p25,
        p50,
        p75,
        p95,
        frame / 100.0,
        color.avg_chroma / 100.0,
        ev100,
        if exif.flash == Some(true) { 1.0 } else { 0.0 },
        1e6 / color.camera_neutral_cct as f32,
        color.camera_neutral_tint,
        present,
        face.count as f32,
        face.largest_area,
        face.largest_lightness / 100.0,
        face.weighted_lightness / 100.0,
        (face.largest_lightness - frame) / 100.0,
        (face.weighted_lightness - frame) / 100.0,
        face.skin_a / 100.0,
        face.skin_b / 100.0,
    ]);
    subjects.copy_from_slice(&subject_presence(features));
    row.iter().all(|value| value.is_finite()).then_some(row)
}

/// The scene model's presence score of each of [`LIGHT_SUBJECTS`]; all zero
/// on a photo whose top event is not `none` (the scene projection's
/// event-first rule: the event, not the subject, sets its light) and on one
/// the scene model did not read.
fn subject_presence(features: &ImageFeatures) -> [f32; LIGHT_SUBJECTS.len()] {
    let event = prediction_from_flat(&features.axis_scores).event;
    if event.is_some_and(|event| event != EVENT_NONE_VALUE) {
        return [0.0; LIGHT_SUBJECTS.len()];
    }
    LIGHT_SUBJECTS.map(|subject| {
        features
            .axis_scores
            .iter()
            .find(|(axis, value, _)| axis == "subject" && value == subject)
            .map_or(0.0, |(_, _, score)| clamp_unit_finite(*score))
    })
}

/// Where the neutral start puts the light, in EV from middle grey: the
/// subject's median at L* 52 (log2 of Y 0.20 over 0.18) and the diffuse
/// highlights at L* 88 (log2 of Y 0.72 over 0.18). Physical anchors, not
/// calibrated on renders.
const SUBJECT_TARGET_EV: f32 = 0.152;
const HIGHLIGHT_TARGET_EV: f32 = 2.0;
/// Width, in EV, of the soft minimum between the subject's exposure and the
/// highlights': a starting value, not calibrated.
const SOFT_MIN_EV: f32 = 0.5;

/// The exposure that brings the subject to `SUBJECT_TARGET_EV` and the one
/// that brings the diffuse highlights to `HIGHLIGHT_TARGET_EV`.
fn anchor_exposures(measure: &LightMeasure) -> [f32; 2] {
    [
        SUBJECT_TARGET_EV - measure.subject_ev,
        HIGHLIGHT_TARGET_EV - measure.highlight_ev,
    ]
}

/// The neutral start of the light on a photo's measures, a formula with
/// nothing learned: exposure, Highlights and Shadows. The exposure is the
/// soft minimum `-τ·ln(e^(-a/τ) + e^(-b/τ))` (τ = `SOFT_MIN_EV`) of the
/// subject's and the highlights' exposures: the lower one wins, by less when
/// the two are close. Highlights and Shadows start at rest.
pub(crate) fn neutral_light(measure: &LightMeasure) -> [f32; 3] {
    let [subject, ceiling] = anchor_exposures(measure);
    let gap = (subject - ceiling).abs();
    let exposure = subject.min(ceiling) - SOFT_MIN_EV * (-gap / SOFT_MIN_EV).exp().ln_1p();
    [exposure, 0.0, 0.0]
}

/// Where equalizing slider `key` starts on the photo's measures
/// ([`neutral_light`]); Whites and Blacks start at rest.
pub(crate) fn neutral_slider(key: &str, measure: &LightMeasure) -> f32 {
    let [exposure, highlights, shadows] = neutral_light(measure);
    match key {
        "exposure" => exposure,
        "highlights" => highlights,
        "shadows" => shadows,
        _ => 0.0,
    }
}

/// The row a style's light offsets answer to, with the measures it is built
/// on: [`light_row`], then the neutral exposure ([`neutral_light`]), how far
/// the subject's and the highlights' exposures stand above it, the shadows,
/// headroom and scene light measured, whether a face was found, and how the
/// photo stands from its sequence's probe (EV step, preview L* and p95 less
/// the probe's). `None` without the light row or without measures of the
/// current [`MEASURE_VERSION`].
pub(crate) fn light_offset_row(
    features: &ImageFeatures,
) -> Option<([f32; LIGHT_OFFSET_COLUMNS], LightMeasure)> {
    let light = light_row(features)?;
    let measure = features
        .light_measure
        .filter(|measure| measure.version == MEASURE_VERSION)?;
    let [exposure, ..] = neutral_light(&measure);
    let [subject, ceiling] = anchor_exposures(&measure);
    let mut row = [0.0; LIGHT_OFFSET_COLUMNS];
    row[..LIGHT_COLUMNS].copy_from_slice(&light);
    row[LIGHT_COLUMNS..].copy_from_slice(&[
        exposure,
        subject - exposure,
        ceiling - exposure,
        measure.shadow_ev,
        measure.headroom,
        measure.scene_light,
        if measure.face { 1.0 } else { 0.0 },
        measure.ev_step,
        measure.lightness_step,
        measure.p95_step,
    ]);
    row.iter()
        .all(|value| value.is_finite())
        .then_some((row, measure))
}

fn luminance_percentile(histogram: &[u32], total: u64, quantile: f32) -> f32 {
    let threshold = (total as f64 * f64::from(quantile.clamp(0.0, 1.0))).ceil() as u64;
    let mut cumulative = 0_u64;
    for (bin, count) in histogram.iter().take(256).enumerate() {
        cumulative += u64::from(*count);
        if cumulative >= threshold.max(1) {
            return bin as f32 / 255.0;
        }
    }
    1.0
}

#[derive(Debug, Default, Clone)]
pub struct ExposureContextStats {
    pub samples: usize,
    pub missing_histogram: usize,
    pub malformed_histogram: usize,
}

impl ExposureContextStats {
    pub fn record(&mut self, features: &ImageFeatures) {
        self.samples += 1;
        match features.histogram.as_ref() {
            None => self.missing_histogram += 1,
            Some(histogram)
                if histogram.luminance.len() < 256
                    || histogram
                        .luminance
                        .iter()
                        .take(256)
                        .all(|count| *count == 0) =>
            {
                self.malformed_histogram += 1;
            }
            Some(_) => {}
        }
    }

    pub fn log_degradation(&self, source: &str) {
        if self.missing_histogram == 0 && self.malformed_histogram == 0 {
            return;
        }
        tracing::warn!(
            source,
            samples = self.samples,
            missing_histogram = self.missing_histogram,
            malformed_histogram = self.malformed_histogram,
            "exposure feature block degraded; exposure:present is zero for affected samples"
        );
    }
}

/// Resolve the four shooting fields the camera-context block consumes: prefer
/// the develop context (catalog/XMP merge), then the decoded EXIF. Returns
/// `None` per field when neither source has it. Shared by the feature builder
/// and [`CameraContextStats`].
fn resolve_shooting_context(
    context: &DevelopSettings,
    features: &ImageFeatures,
) -> (Option<u32>, Option<f32>, Option<f32>, Option<f32>) {
    (
        context.iso.or(features.exif.iso),
        context.focal_length.or(features.exif.focal_length),
        context.aperture.or(features.exif.aperture),
        context.exposure_time.or(features.exif.shutter_speed),
    )
}

/// Per-run count of missing shooting fields. The feature vector turns them
/// into 0.0, indistinguishable from a real value, so a format whose EXIF fails
/// to read would degrade the regression silently; one warn at the end of the
/// run surfaces it.
#[derive(Debug, Default, Clone)]
pub struct CameraContextStats {
    pub samples: usize,
    pub no_context: usize,
    pub missing_iso: usize,
    pub missing_focal: usize,
    pub missing_aperture: usize,
    pub missing_shutter: usize,
}

impl CameraContextStats {
    /// Record one sample's camera-context presence, resolved as the feature
    /// builder does ([`resolve_shooting_context`]).
    pub fn record(&mut self, features: &ImageFeatures, context: Option<&DevelopSettings>) {
        self.samples += 1;
        let Some(context) = context else {
            // No develop context at all → the whole block is zeros.
            self.no_context += 1;
            self.missing_iso += 1;
            self.missing_focal += 1;
            self.missing_aperture += 1;
            self.missing_shutter += 1;
            return;
        };
        let (iso, focal, aperture, shutter) = resolve_shooting_context(context, features);
        self.missing_iso += usize::from(iso.is_none());
        self.missing_focal += usize::from(focal.is_none());
        self.missing_aperture += usize::from(aperture.is_none());
        self.missing_shutter += usize::from(shutter.is_none());
    }

    /// True when at least one shooting field was missing on at least one sample.
    pub fn is_degraded(&self) -> bool {
        self.no_context > 0
            || self.missing_iso > 0
            || self.missing_focal > 0
            || self.missing_aperture > 0
            || self.missing_shutter > 0
    }

    /// Warn once with the per-field absence counts, only when something was
    /// missing. `source` is the run kind ("xmp"/"lrcat"/…).
    pub fn log_degradation(&self, source: &str) {
        if self.samples == 0 || !self.is_degraded() {
            return;
        }
        tracing::warn!(
            source,
            samples = self.samples,
            no_context = self.no_context,
            missing_iso = self.missing_iso,
            missing_focal = self.missing_focal,
            missing_aperture = self.missing_aperture,
            missing_shutter = self.missing_shutter,
            "camera-context degraded: shooting fields fell back to 0.0 in the feature \
             vector (silent). Likely an EXIF reader gap on this format — conditioning \
             on the camera-context block is weakened for the affected samples."
        );
    }
}

fn normalize_iso(iso: f32) -> f32 {
    if !iso.is_finite() || iso <= 0.0 {
        return 0.0;
    }
    clamp_unit_finite((iso.log2() - 6.0) / 8.0)
}

fn normalize_focal_length(focal_length: f32) -> f32 {
    if !focal_length.is_finite() || focal_length <= 0.0 {
        return 0.0;
    }
    clamp_unit_finite((focal_length.log2() - 3.0) / 5.5)
}

fn normalize_aperture(aperture: f32) -> f32 {
    if !aperture.is_finite() || aperture <= 0.0 {
        return 0.0;
    }
    clamp_unit_finite((aperture - 1.0) / 15.0)
}

fn normalize_shutter_speed(exposure_time: f32) -> f32 {
    if !exposure_time.is_finite() || exposure_time <= 0.0 {
        return 0.0;
    }
    let clamped = exposure_time.clamp(1.0 / 8000.0, 30.0);
    let stops = (1.0 / clamped).log2();
    clamp_unit_finite(stops / 13.0)
}

fn clamp_unit_finite(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn feature_signature(features: &ImageFeatures) -> FeatureSignature {
    let fv = feature_vector(features);
    FeatureSignature {
        brightness: fv[0],
        dynamic_range: fv[1],
        saturation: fv[2],
        contrast: fv[3],
        noise: fv[4],
        sharpness: fv[5],
        warmth: fv[6],
        tint: fv[7],
    }
}

pub(crate) fn median_signature_value(values: impl IntoIterator<Item = f32>) -> Option<f32> {
    let mut values: Vec<f32> = values
        .into_iter()
        .filter(|value| value.is_finite())
        .collect();
    if values.is_empty() {
        return None;
    }

    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len().is_multiple_of(2) {
        Some((values[mid - 1] + values[mid]) / 2.0)
    } else {
        Some(values[mid])
    }
}

pub fn average_signatures(signatures: &[FeatureSignature]) -> Option<FeatureSignature> {
    if signatures.is_empty() {
        return None;
    }

    Some(FeatureSignature {
        brightness: median_signature_value(signatures.iter().map(|sig| sig.brightness))?,
        dynamic_range: median_signature_value(signatures.iter().map(|sig| sig.dynamic_range))?,
        saturation: median_signature_value(signatures.iter().map(|sig| sig.saturation))?,
        contrast: median_signature_value(signatures.iter().map(|sig| sig.contrast))?,
        noise: median_signature_value(signatures.iter().map(|sig| sig.noise))?,
        sharpness: median_signature_value(signatures.iter().map(|sig| sig.sharpness))?,
        warmth: median_signature_value(signatures.iter().map(|sig| sig.warmth))?,
        tint: median_signature_value(signatures.iter().map(|sig| sig.tint))?,
    })
}
