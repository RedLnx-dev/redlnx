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

//! Multi-axis scene model decoder and legacy adapter.
//!
//! The multi-axis model (`redlnx.model_kind = "multi_axis_scene"`) emits one
//! logits tensor per axis (`environment / subject / animal_type / event`).
//! This module:
//!
//! 1. builds the axis tables from the model's embedded metadata
//!    ([`build_spec`]), none hardcoded;
//! 2. decodes heads by name: softmax for single-label axes, sigmoid and
//!    threshold for the multi-label `subject`; `animal_type` counts only when
//!    `subject` contains `animal`;
//! 3. projects the result onto a legacy [`SceneClassification`] via
//!    [`crate::scene_labels::scene_type_from_axes`] for the existing consumers.
//!
//! Without `model_kind = multi_axis_scene`, [`parse_spec_from_session`]
//! returns `None` and the scene classifier refuses the model.

use std::collections::HashMap;
use std::path::Path;

use image::DynamicImage;
use ndarray::Array4;
use ort::session::Session;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result, SceneType};

use crate::runtime::InferenceSession;

use crate::scene_labels::{MultiAxisPrediction, MultiAxisSubtype, scene_type_from_axes};

/// `redlnx.model_kind` value that selects the multi-axis path.
pub const MULTI_AXIS_MODEL_KIND: &str = "multi_axis_scene";

/// ImageNet normalisation, identical to the flat classifier
/// (`redlnx.normalization = "imagenet_mean_std"`).
const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Fallback input size if the model omits `redlnx.image_size`.
const DEFAULT_IMAGE_SIZE: usize = 224;

/// Sigmoid score above which a multi-label `subject` value counts as present.
/// 0.6 rather than 0.5 cuts false `animal` on landscapes (landscape->Wildlife).
const SUBJECT_PRESENCE_THRESHOLD: f32 = 0.6;

/// Post-hoc logit-adjustment temperature `τ`.
const DEFAULT_LOGIT_ADJUST_TAU: f32 = 1.0;

/// Minimum training support for a class to be eligible for logit adjustment.
/// Classes below this (the essentially-absent event values: photojournalism=0,
/// business=1, family-celebration=1, ritual-ceremony=2, party=7, performing-arts=19)
/// pass through with their raw logit: boosting a class the model never learned
/// makes it over-fire on ambiguous frames. Encoded as a sentinel prior of `0.0`.
const MIN_TRAIN_SUPPORT_FOR_ADJUST: u64 = 100;

/// Metadata key for training counts per axis value; preferred over the sidecar
/// when the model embeds it.
const AXIS_PRIORS_METADATA_KEY: &str = "redlnx.axis_priors";

/// Sidecar filename suffix: `<model_stem>.priors.json` next to the `.onnx`.
const PRIORS_SIDECAR_SUFFIX: &str = "priors.json";

/// Optional metadata key holding per-head calibration temperatures `{axis: T}`,
/// fitted by the trainer's temperature scaling. Advisory: absent or malformed
/// means `T=1.0`.
const AXIS_TEMPERATURES_METADATA_KEY: &str = "redlnx.axis_temperatures";

/// Neutral calibration temperature: `softmax(logits / 1.0) == softmax(logits)`.
const DEFAULT_AXIS_TEMPERATURE: f32 = 1.0;

/// Optional metadata key declaring conditional/masked heads explicitly:
/// `{axis: [parent_axis, parent_value]}`, overriding the built-in convention
/// ([`default_axis_condition`]) per axis. Value lists come from metadata
/// either way.
const AXIS_CONDITIONAL_METADATA_KEY: &str = "redlnx.axis_conditional";

/// Axis names with special handling (the rest are plain top-1 softmax).
const ENVIRONMENT_AXIS: &str = "environment";
const SUBJECT_AXIS: &str = "subject";
const ANIMAL_TYPE_AXIS: &str = "animal_type";
const EVENT_AXIS: &str = "event";
/// Conditional event sub-type heads, gated on the `event` top-1. These names
/// only key the built-in parent convention; value lists come from metadata.
const SPORT_SUBTYPE_AXIS: &str = "sport_subtype";
const PERF_SUBTYPE_AXIS: &str = "perf_subtype";
const CONCERT_SUBTYPE_AXIS: &str = "concert_subtype";
/// The `subject` value that unlocks the conditional `animal_type` axis.
const ANIMAL_SUBJECT_VALUE: &str = "animal";
/// The `event` values that unlock each conditional sub-type head.
const EVENT_SPORT_VALUE: &str = "sport";
const EVENT_PERFORMING_ARTS_VALUE: &str = "performing-arts";
const EVENT_CONCERT_VALUE: &str = "concert";
/// The `event` value meaning "no event present".
pub const EVENT_NONE_VALUE: &str = "none";

/// Per-axis training counts `{axis: {value: count}}` (logit-adjustment priors source).
type AxisCounts = HashMap<String, HashMap<String, u64>>;

/// Per-axis head type, read from `redlnx.axis_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisKind {
    Softmax,
    Multilabel,
}

/// Parent-axis gate for a conditional/masked head: the head only carries a
/// prediction when the parent `axis` decodes to `value` (softmax top-1, or
/// present above threshold for the multi-label axis). Mirrors the trainer's
/// `conditional_on`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisCondition {
    pub axis: String,
    pub value: String,
}

/// One decoded axis: its name, the ONNX output tensor that carries it, the head
/// kind, and the ordered value labels (index = logit position).
#[derive(Debug, Clone)]
pub struct AxisSpec {
    pub name: String,
    pub output_name: String,
    pub kind: AxisKind,
    pub values: Vec<String>,
    /// `Some` for a conditional/masked head (`animal_type` and the event
    /// sub-types): its prediction is suppressed unless the parent fired —
    /// without the gate a masked head emits untrained garbage off-distribution.
    /// Sourced from `redlnx.axis_conditional` if embedded, else from
    /// [`default_axis_condition`].
    pub conditional_on: Option<AxisCondition>,
}

/// Self-describing spec parsed from the model's embedded metadata.
#[derive(Debug, Clone, Default)]
pub struct MultiAxisSpec {
    pub axes: Vec<AxisSpec>,
    pub image_size: usize,
    /// Per-softmax-axis class priors, aligned to that axis's value order, for
    /// post-hoc logit adjustment. Value `0.0` at an index = "do not adjust this
    /// class" (unsupported/below floor). Empty map = no priors found (LA off).
    pub axis_priors: HashMap<String, Vec<f32>>,
    /// Logit-adjustment temperature `τ` (`0.0` = OFF).
    pub logit_adjust_tau: f32,
    /// Per-head calibration temperature `{axis: T}` (temperature scaling), read
    /// from `redlnx.axis_temperatures`. Applied as `softmax(prior_adjusted / T)`
    /// for softmax heads and `sigmoid(logits / T)` for the multi-label head,
    /// after the prior adjustment because the trainer fitted `T` on adjusted
    /// logits. A missing axis means `T=1.0`.
    pub axis_temperatures: HashMap<String, f32>,
}

/// Rich per-image multi-axis result: ranked `(value, score)` per axis plus the
/// condensed top-1/present-set [`MultiAxisPrediction`] used for projection.
///
/// Returned by [`crate::scene_classifier::SceneClassifier::classify_with_axes`];
/// the legacy classify path uses only the projection.
#[derive(Debug, Clone)]
pub struct MultiAxisClassification {
    /// axis name -> ranked `(value, score)`, most-confident first. Softmax axes
    /// sum to ~1; the multi-label axis carries independent sigmoids.
    pub axis_scores: HashMap<String, Vec<(String, f32)>>,
    /// Condensed top-1 / present-set prediction.
    pub prediction: MultiAxisPrediction,
}

impl MultiAxisClassification {
    /// Flatten `axis_scores` into a deterministic `(axis, value, score)` list
    /// (sorted by axis, then value) for `ImageFeatures.axis_scores`. The
    /// alter-ego conditions on these native axes by name; a stable order keeps
    /// the carried representation reproducible.
    pub fn flatten(&self) -> Vec<(String, String, f32)> {
        let mut out: Vec<(String, String, f32)> = self
            .axis_scores
            .iter()
            .flat_map(|(axis, ranked)| {
                ranked
                    .iter()
                    .map(move |(value, score)| (axis.clone(), value.clone(), *score))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        out
    }
}

/// Read the embedded metadata of a loaded session and, if it is a multi-axis
/// model, build its [`MultiAxisSpec`]. `Ok(None)` for a flat model; `Err` when
/// a model that declares itself multi-axis has broken or missing metadata.
pub fn parse_spec_from_session(
    session: &Session,
    model_path: &Path,
) -> Result<Option<MultiAxisSpec>> {
    let metadata = session.metadata().map_err(|error| {
        PhotoStyleError::Inference(format!("Failed reading scene model metadata: {error}"))
    })?;
    let get = |key: &str| -> Option<String> { metadata.custom(key) };

    let Some(mut spec) = build_spec(
        get("redlnx.model_kind").as_deref(),
        get("redlnx.axes").as_deref(),
        get("redlnx.output_names").as_deref(),
        get("redlnx.axis_values").as_deref(),
        get("redlnx.axis_kind").as_deref(),
        get(AXIS_CONDITIONAL_METADATA_KEY).as_deref(),
        get("redlnx.image_size").as_deref(),
    )?
    else {
        return Ok(None);
    };

    // Post-hoc logit adjustment config: priors from embedded metadata
    // (preferred) or the `<stem>.priors.json` sidecar (fallback).
    spec.logit_adjust_tau = DEFAULT_LOGIT_ADJUST_TAU;
    let loaded = load_axis_counts(get(AXIS_PRIORS_METADATA_KEY).as_deref(), model_path);
    let source = loaded.as_ref().map(|(_, src)| *src).unwrap_or("none");
    spec.axis_priors = build_axis_priors(&spec.axes, loaded.as_ref().map(|(counts, _)| counts));

    let adjusted_classes: usize = spec
        .axis_priors
        .values()
        .flat_map(|v| v.iter())
        .filter(|p| **p > 0.0)
        .count();
    if adjusted_classes == 0 {
        tracing::warn!(
            tau = spec.logit_adjust_tau,
            "multi-axis logit adjustment requested but no priors found ({} / {}); \
             behaving as τ=0",
            AXIS_PRIORS_METADATA_KEY,
            PRIORS_SIDECAR_SUFFIX
        );
    } else {
        tracing::info!(
            tau = spec.logit_adjust_tau,
            source,
            adjusted_classes,
            axes = spec.axis_priors.len(),
            "multi-axis logit adjustment ACTIVE"
        );
    }

    // Per-head calibration temperatures, read like the priors; applied after
    // the prior adjustment in `decode_logits`.
    spec.axis_temperatures = read_axis_temperatures(get(AXIS_TEMPERATURES_METADATA_KEY).as_deref());
    let calibrated_heads = spec
        .axis_temperatures
        .values()
        .filter(|t| **t != DEFAULT_AXIS_TEMPERATURE)
        .count();
    if calibrated_heads > 0 {
        tracing::info!(
            heads = calibrated_heads,
            "multi-axis temperature calibration ACTIVE"
        );
    }

    Ok(Some(spec))
}

/// Pure spec builder (no ORT dependency) so the metadata contract is unit-
/// testable. `model_kind != multi_axis_scene` (or absent) -> `Ok(None)`.
fn build_spec(
    model_kind: Option<&str>,
    axes_json: Option<&str>,
    output_names_json: Option<&str>,
    axis_values_json: Option<&str>,
    axis_kind_json: Option<&str>,
    axis_conditional_json: Option<&str>,
    image_size: Option<&str>,
) -> Result<Option<MultiAxisSpec>> {
    if model_kind != Some(MULTI_AXIS_MODEL_KIND) {
        return Ok(None);
    }

    let axes: Vec<String> = parse_json("redlnx.axes", axes_json)?;
    let output_names: Vec<String> = parse_json("redlnx.output_names", output_names_json)?;
    let values: HashMap<String, Vec<String>> = parse_json("redlnx.axis_values", axis_values_json)?;
    let kinds: HashMap<String, String> = parse_json("redlnx.axis_kind", axis_kind_json)?;
    // `redlnx.axis_conditional` is advisory: a malformed/absent value just falls
    // back to the built-in convention rather than failing an otherwise-valid load.
    let conditionals: HashMap<String, (String, String)> = axis_conditional_json
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();

    if axes.len() != output_names.len() {
        return Err(PhotoStyleError::Inference(format!(
            "multi-axis metadata mismatch: {} axes vs {} output_names",
            axes.len(),
            output_names.len()
        )));
    }

    let mut axis_specs = Vec::with_capacity(axes.len());
    for (idx, name) in axes.iter().enumerate() {
        let value_list = values.get(name).cloned().ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "multi-axis metadata: redlnx.axis_values missing axis '{name}'"
            ))
        })?;
        if value_list.is_empty() {
            return Err(PhotoStyleError::Inference(format!(
                "multi-axis metadata: axis '{name}' has no values"
            )));
        }
        let kind = match kinds.get(name).map(String::as_str) {
            Some("multilabel") => AxisKind::Multilabel,
            Some("softmax") | None => AxisKind::Softmax,
            Some(other) => {
                return Err(PhotoStyleError::Inference(format!(
                    "multi-axis metadata: unknown axis_kind '{other}' for axis '{name}'"
                )));
            }
        };
        // Explicit metadata wins; otherwise the built-in convention covers the
        // known masked heads (animal_type + the event sub-types).
        let conditional_on = conditionals
            .get(name)
            .map(|(axis, value)| AxisCondition {
                axis: axis.clone(),
                value: value.clone(),
            })
            .or_else(|| default_axis_condition(name));
        axis_specs.push(AxisSpec {
            name: name.clone(),
            output_name: output_names[idx].clone(),
            kind,
            values: value_list,
            conditional_on,
        });
    }

    let image_size = image_size
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_IMAGE_SIZE)
        .max(1);

    Ok(Some(MultiAxisSpec {
        axes: axis_specs,
        image_size,
        ..Default::default()
    }))
}

fn parse_json<T: serde::de::DeserializeOwned>(key: &str, raw: Option<&str>) -> Result<T> {
    let raw = raw.ok_or_else(|| {
        PhotoStyleError::Inference(format!("multi-axis model missing metadata '{key}'"))
    })?;
    serde_json::from_str(raw).map_err(|error| {
        PhotoStyleError::Inference(format!(
            "multi-axis metadata '{key}' is not valid JSON: {error}"
        ))
    })
}

/// Built-in parents of the known masked axes, used when the model omits
/// `redlnx.axis_conditional`. Mirrors the trainer's `conditional_on`; only
/// the parents are fixed here, the
/// sub-type value lists still come from metadata.
fn default_axis_condition(axis_name: &str) -> Option<AxisCondition> {
    let (axis, value) = match axis_name {
        ANIMAL_TYPE_AXIS => (SUBJECT_AXIS, ANIMAL_SUBJECT_VALUE),
        SPORT_SUBTYPE_AXIS => (EVENT_AXIS, EVENT_SPORT_VALUE),
        PERF_SUBTYPE_AXIS => (EVENT_AXIS, EVENT_PERFORMING_ARTS_VALUE),
        CONCERT_SUBTYPE_AXIS => (EVENT_AXIS, EVENT_CONCERT_VALUE),
        _ => return None,
    };
    Some(AxisCondition {
        axis: axis.to_string(),
        value: value.to_string(),
    })
}

// Post-hoc logit adjustment (Menon et al., ICLR 2021) — inference-only.

/// Read per-head calibration temperatures from `redlnx.axis_temperatures`
/// (advisory). Keeps only finite, strictly-positive values — a non-positive `T`
/// would divide-by-zero or invert the logits — so a bad entry just falls back to
/// the neutral `T=1.0` at use-site. Absent/malformed JSON -> empty map (all T=1).
fn read_axis_temperatures(metadata_json: Option<&str>) -> HashMap<String, f32> {
    let Some(raw) = metadata_json else {
        return HashMap::new();
    };
    match serde_json::from_str::<HashMap<String, f32>>(raw) {
        Ok(map) => map
            .into_iter()
            .filter(|(_, t)| t.is_finite() && *t > 0.0)
            .collect(),
        Err(error) => {
            tracing::warn!(
                %error,
                "{AXIS_TEMPERATURES_METADATA_KEY} present but not valid {{axis:T}} JSON; \
                 ignoring (T=1)"
            );
            HashMap::new()
        }
    }
}

/// Per-axis training counts `{axis: {value: count}}` from the embedded metadata
/// (preferred) or the `<stem>.priors.json` sidecar next to the model. Returns the
/// counts plus a source tag for logging; `None` if neither is available.
fn load_axis_counts(
    metadata_json: Option<&str>,
    model_path: &Path,
) -> Option<(AxisCounts, &'static str)> {
    if let Some(raw) = metadata_json {
        match serde_json::from_str::<AxisCounts>(raw) {
            Ok(counts) => return Some((counts, "metadata")),
            Err(error) => tracing::warn!(
                %error,
                "{AXIS_PRIORS_METADATA_KEY} present but not valid {{axis:{{value:count}}}} JSON; \
                 falling back to sidecar"
            ),
        }
    }
    let sidecar = priors_sidecar_path(model_path);
    let raw = std::fs::read_to_string(&sidecar).ok()?;
    match serde_json::from_str::<AxisCounts>(&raw) {
        Ok(counts) => Some((counts, "sidecar")),
        Err(error) => {
            tracing::warn!(path = %sidecar.display(), %error, "priors sidecar is not valid JSON; ignoring");
            None
        }
    }
}

fn priors_sidecar_path(model_path: &Path) -> std::path::PathBuf {
    let stem = model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("scene");
    model_path.with_file_name(format!("{stem}.{PRIORS_SIDECAR_SUFFIX}"))
}

/// Build per-softmax-axis priors aligned to each axis's value order. Multi-label
/// axes are skipped. `counts == None` -> empty map (LA off).
fn build_axis_priors(axes: &[AxisSpec], counts: Option<&AxisCounts>) -> HashMap<String, Vec<f32>> {
    let mut out = HashMap::new();
    let Some(counts) = counts else {
        return out;
    };
    for axis in axes {
        if axis.kind != AxisKind::Softmax {
            continue;
        }
        let Some(axis_counts) = counts.get(&axis.name) else {
            continue;
        };
        out.insert(
            axis.name.clone(),
            build_priors_vec(&axis.values, axis_counts),
        );
    }
    out
}

/// Normalise counts over the axis's value list (sum includes absent values as 0).
/// A class with count `< MIN_TRAIN_SUPPORT_FOR_ADJUST` maps to `0.0` (pass-through,
/// not boosted). Returns a vec aligned to `values`.
fn build_priors_vec(values: &[String], counts: &HashMap<String, u64>) -> Vec<f32> {
    let total: u64 = values
        .iter()
        .map(|value| counts.get(value).copied().unwrap_or(0))
        .sum();
    if total == 0 {
        return vec![0.0; values.len()];
    }
    values
        .iter()
        .map(|value| {
            let count = counts.get(value).copied().unwrap_or(0);
            if count >= MIN_TRAIN_SUPPORT_FOR_ADJUST {
                count as f32 / total as f32
            } else {
                0.0
            }
        })
        .collect()
}

/// Post-hoc logit adjustment: `adj_c = logit_c − τ·ln(prior_c)`. A class with
/// `prior_c <= 0` (unsupported) or `τ == 0` passes through unchanged.
fn apply_logit_adjustment(logits: &[f32], priors: &[f32], tau: f32) -> Vec<f32> {
    logits
        .iter()
        .enumerate()
        .map(|(idx, &logit)| {
            let prior = priors.get(idx).copied().unwrap_or(0.0);
            if tau != 0.0 && prior > 0.0 {
                logit - tau * prior.ln()
            } else {
                logit
            }
        })
        .collect()
}

/// Run the multi-axis model on `img` and decode every head into a
/// [`MultiAxisClassification`]. `image_size` and normalisation come from the
/// spec/metadata, not hardcoded constants; resize is **bilinear** for parity
/// with the trainer (`InterpolationMode.BILINEAR`).
pub fn decode(
    spec: &MultiAxisSpec,
    session: &mut InferenceSession,
    img: &DynamicImage,
) -> Result<MultiAxisClassification> {
    let input = preprocess(img, spec.image_size);
    let raw = session.run("Multi-axis scene inference", |ort_session| {
        let tensor_ref = TensorRef::from_array_view(&input)?;
        let outputs = ort_session.run(ort::inputs![tensor_ref])?;
        outputs
            .iter()
            .map(|(name, value)| {
                let (_, values) = value.try_extract_tensor::<f32>()?;
                Ok((name.to_string(), values.to_vec()))
            })
            .collect::<ort::Result<HashMap<_, _>>>()
    })?;

    decode_logits(spec, &raw)
}

pub fn decode_batch(
    spec: &MultiAxisSpec,
    session: &mut InferenceSession,
    images: &[&DynamicImage],
) -> Result<Vec<MultiAxisClassification>> {
    if images.is_empty() {
        return Ok(Vec::new());
    }
    let input = preprocess_batch(images, spec.image_size);
    let per_image = session.run("Batched multi-axis scene inference", |ort_session| {
        let tensor_ref = TensorRef::from_array_view(&input)?;
        let outputs = ort_session.run(ort::inputs![tensor_ref])?;
        let mut per_image: Vec<HashMap<String, Vec<f32>>> =
            (0..images.len()).map(|_| HashMap::new()).collect();
        for (name, value) in outputs.iter() {
            let (_, values) = value.try_extract_tensor::<f32>()?;
            if values.len() % images.len() != 0 {
                return Err(ort::Error::new(format!(
                    "Batched scene output {name} length {} is not divisible by batch {}",
                    values.len(),
                    images.len()
                )));
            }
            let width = values.len() / images.len();
            for (index, raw) in per_image.iter_mut().enumerate() {
                let start = index * width;
                raw.insert(name.to_string(), values[start..start + width].to_vec());
            }
        }
        Ok(per_image)
    })?;
    per_image
        .iter()
        .map(|raw| decode_logits(spec, raw))
        .collect()
}

/// Pure logits decoder (no ORT) so head decoding + axis gating are unit-testable.
fn decode_logits(
    spec: &MultiAxisSpec,
    raw: &HashMap<String, Vec<f32>>,
) -> Result<MultiAxisClassification> {
    let mut axis_scores: HashMap<String, Vec<(String, f32)>> =
        HashMap::with_capacity(spec.axes.len());

    for axis in &spec.axes {
        let logits = raw.get(&axis.output_name).ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "multi-axis output '{}' (axis '{}') not produced by model",
                axis.output_name, axis.name
            ))
        })?;
        // Defend against a length disagreement between metadata values and the
        // tensor width: only score the overlap, in value order.
        let n = axis.values.len().min(logits.len());
        // Per-head calibration temperature (T=1.0 when the head is uncalibrated).
        let temperature = spec
            .axis_temperatures
            .get(&axis.name)
            .copied()
            .unwrap_or(DEFAULT_AXIS_TEMPERATURE);
        let probs: Vec<f32> = match axis.kind {
            // Logit adjustment (Menon et al., ICLR 2021) counters the training
            // count bias, then temperature: `T` was fitted on adjusted logits.
            AxisKind::Softmax => {
                let adjusted = match spec.axis_priors.get(&axis.name) {
                    Some(priors) => apply_logit_adjustment(
                        &logits[..n],
                        &priors[..n.min(priors.len())],
                        spec.logit_adjust_tau,
                    ),
                    None => logits[..n].to_vec(),
                };
                softmax_with_temperature(&adjusted, temperature)
            }
            // Sigmoid/BCE head: logit adjustment is a softmax technique and
            // does not apply; the presence threshold runs on the result.
            AxisKind::Multilabel => logits[..n]
                .iter()
                .map(|x| sigmoid(*x / temperature))
                .collect(),
        };
        axis_scores.insert(axis.name.clone(), rank(&axis.values[..n], &probs));
    }

    let environment = top_value(&axis_scores, ENVIRONMENT_AXIS);
    let event = top_value(&axis_scores, EVENT_AXIS);
    let subject = present_subjects(&axis_scores);

    // A masked head predicts only when its parent fired: off-distribution its
    // logits are untrained. `animal_type` keeps its named field for the
    // projection; event sub-types go into `subtypes`.
    let mut animal_type = None;
    let mut subtypes: Vec<MultiAxisSubtype> = Vec::new();
    for axis in &spec.axes {
        let Some(condition) = axis.conditional_on.as_ref() else {
            continue;
        };
        if !parent_axis_carries(spec, &axis_scores, &condition.axis, &condition.value) {
            continue;
        }
        let Some((value, score)) = axis_scores
            .get(&axis.name)
            .and_then(|scored| scored.first())
            .cloned()
        else {
            continue;
        };
        if axis.name == ANIMAL_TYPE_AXIS {
            animal_type = Some(value);
        } else {
            subtypes.push(MultiAxisSubtype {
                axis: axis.name.clone(),
                value,
                score,
            });
        }
    }

    let prediction = MultiAxisPrediction {
        environment,
        subject,
        animal_type,
        event,
        subtypes,
    };

    Ok(MultiAxisClassification {
        axis_scores,
        prediction,
    })
}

/// Whether `axis`'s decoded result carries `value`: the argmax for a softmax
/// axis, or a present value (≥ [`SUBJECT_PRESENCE_THRESHOLD`]) for the
/// multi-label axis. Used to gate the conditional heads on their parent.
fn parent_axis_carries(
    spec: &MultiAxisSpec,
    axis_scores: &HashMap<String, Vec<(String, f32)>>,
    axis: &str,
    value: &str,
) -> bool {
    let Some(scored) = axis_scores.get(axis) else {
        return false;
    };
    let kind = spec.axes.iter().find(|a| a.name == axis).map(|a| a.kind);
    match kind {
        Some(AxisKind::Multilabel) => scored
            .iter()
            .any(|(candidate, score)| candidate == value && *score >= SUBJECT_PRESENCE_THRESHOLD),
        // Softmax (or an unknown parent): `rank()` sorts desc, so first() is the argmax.
        _ => scored
            .first()
            .map(|(candidate, _)| candidate == value)
            .unwrap_or(false),
    }
}

/// Project a decoded multi-axis result onto the legacy contract: the top-1
/// [`SceneType`], a confidence, and a `(SceneType, score)` ranking that the
/// funnel / `is_confident` / scene-residual already consume.
///
/// The ranking is the distribution **induced by the driving axis**: for the
/// axis that decided the scene (event if present, else the dominant subject,
/// else environment) each of its values is projected through
/// [`scene_type_from_axes`] and paired with that value's score (deduped by
/// scene, max kept). The projected top-1 is therefore the first entry, with a
/// real runner-up for the margin checks.
pub fn project(
    classification: &MultiAxisClassification,
) -> (SceneType, f32, Vec<(SceneType, f32)>) {
    let pred = &classification.prediction;
    let scene = scene_type_from_axes(pred);
    let ranked = induced_ranking(classification, pred);
    let confidence = ranked.first().map(|(_, score)| *score).unwrap_or(0.0);
    (scene, confidence, ranked)
}

/// Which axis decided the scene — drives both confidence and the ranking.
fn driving_axis(pred: &MultiAxisPrediction) -> &'static str {
    if pred
        .event
        .as_deref()
        .is_some_and(|event| event != EVENT_NONE_VALUE)
    {
        return EVENT_AXIS;
    }
    // A subject drives only when a *concrete* subject (one that maps to a scene
    // on its own) is present; nature-scape/object alone defer to environment.
    let concrete = pred.subject.iter().any(|subject| {
        matches!(
            subject.as_str(),
            "food" | "document" | "architecture" | "person" | ANIMAL_SUBJECT_VALUE
        )
    });
    if concrete {
        SUBJECT_AXIS
    } else {
        ENVIRONMENT_AXIS
    }
}

fn induced_ranking(
    classification: &MultiAxisClassification,
    pred: &MultiAxisPrediction,
) -> Vec<(SceneType, f32)> {
    let axis = driving_axis(pred);
    let mut ranked: Vec<(SceneType, f32)> = Vec::new();
    if let Some(scored) = classification.axis_scores.get(axis) {
        for (value, score) in scored {
            let candidate = with_axis_value(pred, axis, value);
            let scene = scene_type_from_axes(&candidate);
            if !ranked.iter().any(|(existing, _)| *existing == scene) {
                ranked.push((scene, *score));
            }
        }
    }
    // `scored` is sorted desc and dedup keeps each scene's highest score; the
    // sort guards an unsorted axis.
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    if ranked.is_empty() {
        ranked.push((scene_type_from_axes(pred), 0.0));
    }
    ranked
}

/// A copy of `pred` with one axis pinned to `value` (the other axes unchanged),
/// used to ask "what scene would this axis-value yield?" for the ranking.
fn with_axis_value(pred: &MultiAxisPrediction, axis: &str, value: &str) -> MultiAxisPrediction {
    let mut candidate = pred.clone();
    match axis {
        EVENT_AXIS => candidate.event = Some(value.to_string()),
        ENVIRONMENT_AXIS => candidate.environment = Some(value.to_string()),
        SUBJECT_AXIS => candidate.subject = vec![value.to_string()],
        _ => {}
    }
    candidate
}

/// The prediction a stored [`MultiAxisClassification::flatten`] list decodes
/// to, rebuilt as `decode_logits` builds it: the top-1 environment and
/// event, the present subjects, the top-1 animal type when `animal` is
/// present (the built-in parent convention, `default_axis_condition`). The
/// event sub-types are not rebuilt: [`scene_type_from_axes`] does not read
/// them.
pub fn prediction_from_flat(flat: &[(String, String, f32)]) -> MultiAxisPrediction {
    let mut axis_scores: HashMap<String, Vec<(String, f32)>> = HashMap::new();
    for (axis, value, score) in flat {
        axis_scores
            .entry(axis.clone())
            .or_default()
            .push((value.clone(), *score));
    }
    for scored in axis_scores.values_mut() {
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    }
    let subject = present_subjects(&axis_scores);
    let animal_type = if subject.iter().any(|value| value == ANIMAL_SUBJECT_VALUE) {
        top_value(&axis_scores, ANIMAL_TYPE_AXIS)
    } else {
        None
    };
    MultiAxisPrediction {
        environment: top_value(&axis_scores, ENVIRONMENT_AXIS),
        subject,
        animal_type,
        event: top_value(&axis_scores, EVENT_AXIS),
        subtypes: Vec::new(),
    }
}

/// The `subject` values present, most-confident first.
fn present_subjects(axis_scores: &HashMap<String, Vec<(String, f32)>>) -> Vec<String> {
    axis_scores
        .get(SUBJECT_AXIS)
        .map(|scored| {
            scored
                .iter()
                .filter(|(_, score)| *score >= SUBJECT_PRESENCE_THRESHOLD)
                .map(|(value, _)| value.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn top_value(axis_scores: &HashMap<String, Vec<(String, f32)>>, axis: &str) -> Option<String> {
    axis_scores
        .get(axis)
        .and_then(|scored| scored.first())
        .map(|(value, _)| value.clone())
}

/// Pair value labels with their scores and sort most-confident first.
fn rank(values: &[String], probs: &[f32]) -> Vec<(String, f32)> {
    let mut scored: Vec<(String, f32)> = values
        .iter()
        .zip(probs.iter())
        .map(|(value, prob)| (value.clone(), *prob))
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
}

fn softmax(logits: &[f32]) -> Vec<f32> {
    let max_logit = logits.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = logits.iter().map(|x| (x - max_logit).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 {
        return vec![0.0; logits.len()];
    }
    exps.iter().map(|e| e / sum).collect()
}

/// Temperature-scaled softmax: `softmax(logits / T)`. `T=1.0` is exactly
/// [`softmax`]; `T>1` softens the distribution (lower peak), `T<1` sharpens it.
/// `T` is filtered to be finite and positive at load, so the divide is safe.
fn softmax_with_temperature(logits: &[f32], temperature: f32) -> Vec<f32> {
    if temperature == DEFAULT_AXIS_TEMPERATURE {
        return softmax(logits);
    }
    let scaled: Vec<f32> = logits.iter().map(|x| x / temperature).collect();
    softmax(&scaled)
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Bilinear resize + ImageNet normalisation, NCHW `[1, 3, size, size]`.
fn preprocess(img: &DynamicImage, size: usize) -> Array4<f32> {
    let resized = img.resize_exact(
        size as u32,
        size as u32,
        image::imageops::FilterType::Triangle,
    );
    let rgb = resized.to_rgb8();
    let mut tensor = Array4::<f32>::zeros((1, 3, size, size));
    for y in 0..size {
        for x in 0..size {
            let pixel = rgb.get_pixel(x as u32, y as u32);
            for c in 0..3 {
                let val = pixel[c] as f32 / 255.0;
                tensor[[0, c, y, x]] = (val - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
            }
        }
    }
    tensor
}

fn preprocess_batch(images: &[&DynamicImage], size: usize) -> Array4<f32> {
    let mut tensor = Array4::<f32>::zeros((images.len(), 3, size, size));
    for (batch, image) in images.iter().enumerate() {
        let resized = image.resize_exact(
            size as u32,
            size as u32,
            image::imageops::FilterType::Triangle,
        );
        let rgb = resized.to_rgb8();
        for y in 0..size {
            for x in 0..size {
                let pixel = rgb.get_pixel(x as u32, y as u32);
                for c in 0..3 {
                    let value = pixel[c] as f32 / 255.0;
                    tensor[[batch, c, y, x]] = (value - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
                }
            }
        }
    }
    tensor
}

#[cfg(test)]
#[path = "scene_multiaxis_tests.rs"]
mod tests;
