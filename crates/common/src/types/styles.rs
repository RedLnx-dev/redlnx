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

//! Multi-style training system types.
//!
//! This module provides types for managing multiple photography styles,
//! genre detection, and style profiles for different types of photography.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::{DecisionPlan, DevelopSettings};

/// Photography genre classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, Default)]
pub enum PhotoGenre {
    /// Concert and live music photography
    /// Characteristics: High ISO, stage lighting, fast action
    Concert,

    /// Wedding photography
    /// Characteristics: Mixed lighting, skin tones, emotional moments
    Wedding,

    /// Event and corporate photography
    /// Characteristics: Ambient light, group shots, documentary style
    Event,

    /// Landscape and nature photography
    /// Characteristics: Natural light, wide angles, scenery
    Landscape,

    /// Architecture and interior photography
    /// Characteristics: Geometric lines, structure, perspective control
    Architecture,

    /// Street and documentary photography
    /// Characteristics: Candid moments, urban environments, storytelling
    Street,

    /// Portrait and studio photography
    /// Characteristics: Controlled lighting, skin focus, posed subjects
    Portrait,

    /// Sports and action photography
    /// Characteristics: Fast shutter, outdoor/indoor arenas, dynamic poses
    Sports,

    /// Wildlife photography
    /// Characteristics: Animals, long lenses, natural environments, motion tracking
    Wildlife,

    /// Macro and product photography
    /// Characteristics: Close-up details, shallow DOF, precise focus
    Macro,

    /// Still life photography
    /// Characteristics: Controlled scenes, arranged objects, product/tabletop setups
    StillLife,

    /// Astrophotography and night photography
    /// Characteristics: Long exposure, high ISO, dark scenes
    Astrophotography,

    /// Food photography
    /// Characteristics: Controlled lighting, detail focus, styling
    Food,

    /// Generic/fallback for uncategorized photos
    #[default]
    General,
}

impl PhotoGenre {
    /// Get human-readable name for the genre
    pub fn display_name(&self) -> &'static str {
        match self {
            PhotoGenre::Concert => "Concert & Live Music",
            PhotoGenre::Wedding => "Wedding Photography",
            PhotoGenre::Event => "Events & Corporate",
            PhotoGenre::Landscape => "Landscape & Travel",
            PhotoGenre::Architecture => "Architecture & Interiors",
            PhotoGenre::Street => "Street & Documentary",
            PhotoGenre::Portrait => "Portrait & Studio",
            PhotoGenre::Sports => "Sports & Action",
            PhotoGenre::Wildlife => "Wildlife Photography",
            PhotoGenre::Macro => "Macro & Product",
            PhotoGenre::StillLife => "Still Life Photography",
            PhotoGenre::Astrophotography => "Astro & Night",
            PhotoGenre::Food => "Food Photography",
            PhotoGenre::General => "General Photography",
        }
    }

    /// Get emoji/icon for the genre
    pub fn icon(&self) -> &'static str {
        match self {
            PhotoGenre::Concert => "🎵",
            PhotoGenre::Wedding => "💒",
            PhotoGenre::Event => "🎉",
            PhotoGenre::Landscape => "🏔️",
            PhotoGenre::Architecture => "🏛️",
            PhotoGenre::Street => "📸",
            PhotoGenre::Portrait => "👤",
            PhotoGenre::Sports => "⚽",
            PhotoGenre::Wildlife => "🦌",
            PhotoGenre::Macro => "🔍",
            PhotoGenre::StillLife => "🧺",
            PhotoGenre::Astrophotography => "🌌",
            PhotoGenre::Food => "🍽️",
            PhotoGenre::General => "📷",
        }
    }
}

/// Compact feature signature used for collection-level matching.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeatureSignature {
    pub brightness: f32,
    pub dynamic_range: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub noise: f32,
    pub sharpness: f32,
    pub warmth: f32,
    pub tint: f32,
}

/// Normalized CLIP centroid of a set of photos: the prototype a look layer is
/// found by. `model_id` gates any comparison, since two CLIP models' vectors
/// are not comparable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct StyleSemanticSignature {
    pub model_id: String,
    pub embedding: Vec<f32>,
    pub sample_count: usize,
}

impl Default for FeatureSignature {
    fn default() -> Self {
        Self {
            brightness: 0.5,
            dynamic_range: 0.5,
            saturation: 0.5,
            contrast: 0.5,
            noise: 0.2,
            sharpness: 0.5,
            warmth: 0.5,
            tint: 0.5,
        }
    }
}

/// Regression model for a single slider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SliderRegressionModel {
    pub intercept: f32,
    pub weights: Vec<f32>,
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub struct SliderSupport {
    pub lower: f32,
    pub upper: f32,
}

/// Offsets of the edited white balance from the Develop's automatic white
/// point, in mired/tint actuator units. The regressions read
/// `[auto mired, auto tint, camera mired, camera tint]`; their robust medians
/// serve a photo without a camera point. `training_samples` counts edited-WB
/// rows with both points.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WhiteBalanceOffsetModel {
    pub global_mired_offset: f32,
    pub global_tint_offset: f32,
    pub mired_regression: SliderRegressionModel,
    pub tint_regression: SliderRegressionModel,
    pub mired_support: SliderSupport,
    pub tint_support: SliderSupport,
    pub training_samples: usize,
}

impl Default for SliderRegressionModel {
    fn default() -> Self {
        Self {
            intercept: 0.0,
            weights: Vec::new(),
            min: -100.0,
            max: 100.0,
        }
    }
}

/// Predictor family of an [`AdaptiveRegressionModel`], so a loader tells
/// families apart without inferring them from the weight shapes.
pub const ADAPTIVE_MODEL_KIND_LINEAR_V1: &str = "linear_regression_v1";

/// Predictor family of trained styles: the global look, the light offsets
/// and the white-balance offsets. The parametric layer predicts only with this
/// kind and the current estimator; any other model leaves the photo untouched.
pub const ADAPTIVE_MODEL_KIND_LINEAR_MODES_V1: &str = "linear_modes_v1";

/// Estimator algebra of trained packs, the only one that predicts.
pub const ADAPTIVE_ESTIMATOR_MODE_FIRST_V1: u32 = 1;

/// Current feature-schema generation. Bump only when a column's *meaning* or
/// normalization changes while its name stays the same — the single kind of
/// drift the by-name feature alignment cannot catch on its own.
pub const ADAPTIVE_FEATURE_SCHEMA_VERSION: u32 = 2;

/// Generation of the style fit. Raise it whenever the fit's logic or what a
/// trained style stores changes: a style keeps the generation that fitted it
/// ([`StyleProfile::fit_version`]), and a pack fitted by a lower one is fitted
/// again from its stored samples. Generation 1 stores the scene signature;
/// generation 3 learns the light as the residual from a neutral start computed
/// on each photo's stored light measures (`neutral_light` in the engine's
/// adaptive model). A change to that formula raises it too: every style is
/// fitted again from its stored samples, with no photo read. Generation 4
/// stores the scene types' shares ([`SceneSignature::scenes`]) and the scene
/// light's spread ([`StyleProfile::light_distribution`]).
pub const STYLE_FIT_VERSION: u32 = 4;

fn default_model_kind() -> String {
    ADAPTIVE_MODEL_KIND_LINEAR_V1.to_string()
}

fn default_schema_version() -> u32 {
    ADAPTIVE_FEATURE_SCHEMA_VERSION
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// How the alter-ego buckets its per-context residuals. Serialized on the
/// model so training and inference agree.
///
/// `axis = "event"` keys by the native event-axis top value: ~11 event values against 27 `SceneType`s give more samples per
/// bucket. A photo without native axes falls back to the `SceneType` key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ConditioningSpec {
    /// Native axis whose top value keys the residual bucket (e.g. `"event"`).
    #[serde(default)]
    pub axis: String,
}

impl ConditioningSpec {
    /// The default for freshly trained models: bucket by the native event axis.
    pub fn event() -> Self {
        Self {
            axis: "event".to_string(),
        }
    }
}

/// Adaptive feature-to-adjustments model.
///
/// Self-describing: `model_kind` names the predictor family, `schema_version`
/// the feature-schema generation, and `feature_names` the columns the model
/// was trained on.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdaptiveRegressionModel {
    /// Predictor family discriminator (see [`ADAPTIVE_MODEL_KIND_LINEAR_V1`]).
    /// Absent deserializes as the linear kind.
    #[serde(default = "default_model_kind")]
    pub model_kind: String,
    /// Feature-schema generation the model was trained against (see
    /// [`ADAPTIVE_FEATURE_SCHEMA_VERSION`]).
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Composition algebra version: trained packs set
    /// [`ADAPTIVE_ESTIMATOR_MODE_FIRST_V1`]; zero predicts nothing.
    #[serde(default)]
    pub estimator_version: u32,
    /// Long-edge decode dimension used to extract the training features.
    /// Zero marks old packs, whose apply path keeps its default.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub feature_max_dimension: u32,
    /// Feature columns this model was trained on, in order. Empty on an
    /// untrained model, which predicts nothing.
    pub feature_names: Vec<String>,
    /// How far the photographer moves the equalizing sliders from their
    /// neutral start on the photo's light measures (exposure from a formula,
    /// the other four at rest), keyed by slider, over the engine's light-offset
    /// row instead of `feature_names`. Empty on a style without them; all five
    /// or none.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub light_offsets: HashMap<String, SliderRegressionModel>,
    /// Robust global parametric look in native slider units: what the style
    /// predicts for every slider the light offsets do not answer. It also
    /// holds the Detail levers (noise reduction, sharpening) every pack applies
    /// to every photo.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub global_look: HashMap<String, f32>,
    /// The effects the style holds on every photo, keyed by their develop
    /// field (Soften, Bloom, the contrast equalizer, ...), each at the typical
    /// value of the training photos that use it. Only an effect most of the
    /// training photos use is held; an absent one stays as the photo has it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub effect_look: BTreeMap<String, serde_json::Value>,
    /// Photographer WB tendency in offsets from each camera as-shot anchor.
    /// Absent fields leave absolute-Kelvin model channels inactive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_balance_offsets: Option<WhiteBalanceOffsetModel>,
    /// Weighted p2/p98 support observed in this photographer's response
    /// population, in native slider units.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub slider_support: HashMap<String, SliderSupport>,
    pub training_samples: usize,
    /// How the discrete plan's cells are keyed: the event axis.
    #[serde(default = "ConditioningSpec::event")]
    pub conditioning: ConditioningSpec,
    /// Discrete decision plan: catalog-mined conditional statistics for the
    /// *choices* before the regression (B&W yes/no, camera profile, film
    /// simulation). Empty on old models and when
    /// nothing cleared mining; an empty plan abstains, leaving the prediction
    /// byte-identical. See [`crate::DecisionPlan`].
    #[serde(default, skip_serializing_if = "DecisionPlan::is_empty")]
    pub decision_plan: DecisionPlan,
}

impl Default for AdaptiveRegressionModel {
    fn default() -> Self {
        Self {
            model_kind: default_model_kind(),
            schema_version: default_schema_version(),
            estimator_version: 0,
            feature_max_dimension: 0,
            feature_names: Vec::new(),
            light_offsets: HashMap::new(),
            global_look: HashMap::new(),
            effect_look: BTreeMap::new(),
            white_balance_offsets: None,
            slider_support: HashMap::new(),
            training_samples: 0,
            // Freshly built models bucket by the native event axis; a sample
            // with no native axes falls back to SceneType at keying time.
            conditioning: ConditioningSpec::event(),
            decision_plan: DecisionPlan::default(),
        }
    }
}

/// The kind of photos a style was trained on, as the scene model reads them:
/// what a job is compared with to tell whether the style answers for it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SceneSignature {
    /// Mean scene-model score per `axis:value` over the training photos, on
    /// the event, subject and environment axes.
    pub scores: BTreeMap<String, f32>,
    /// Lowest affinity to `scores` at which a job is still of this kind: a
    /// low percentile of the training photos' own affinity to them.
    pub reach: f32,
    /// Share of the training photos the scene model read, by the scene type
    /// its projection gives each, named as the scene labels name it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scenes: BTreeMap<String, f32>,
}

/// Mean and standard deviation, in EV, of the scene light
/// (`LightMeasure::scene_light`) of a style's training photos.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LightDistribution {
    pub mean: f32,
    pub std: f32,
}

impl LightDistribution {
    /// Over `values`; `None` for none.
    pub fn of(values: impl IntoIterator<Item = f32>) -> Option<Self> {
        let values: Vec<f32> = values.into_iter().collect();
        if values.is_empty() {
            return None;
        }
        let count = values.len() as f32;
        let mean = values.iter().sum::<f32>() / count;
        let variance = values
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f32>()
            / count;
        Some(Self {
            mean,
            std: variance.sqrt(),
        })
    }
}

/// Individual style profile for a specific genre.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StyleProfile {
    /// Unique identifier
    pub id: Uuid,

    /// Display name (e.g., "Wedding Pro (Your Name)")
    pub name: String,

    /// Photography genre this style covers
    pub genre: PhotoGenre,

    /// Path to a per-profile `.onnx` asset. Read-only: packs on disk carry a
    /// value, training writes none (no such asset is produced), and an empty
    /// path resolves to no model rather than to the library directory.
    pub model_path: PathBuf,

    /// Training metadata
    pub training_info: TrainingMetadata,

    /// Sample adjustments (for preview/demo)
    pub sample_adjustments: crate::DevelopSettings,

    /// Confidence score (0-100) based on training quality
    pub confidence: f32,

    /// Is this a built-in preset or user-trained?
    pub is_builtin: bool,

    /// Creator/author name
    pub creator: Option<String>,

    /// Description of the style
    pub description: Option<String>,

    /// Thumbnail/preview image path
    pub preview_image: Option<PathBuf>,

    /// Persistent pack grouping for user-trained substyles.
    #[serde(default)]
    pub pack_id: Option<String>,

    /// Display name of the pack this substyle belongs to.
    #[serde(default)]
    pub pack_name: Option<String>,

    /// Marks the default substyle used when the user chooses the pack itself.
    #[serde(default)]
    pub is_pack_default: bool,

    /// Stable id of the declared collection this substyle was trained from.
    /// A join addresses a collection by it, so retraining one collection
    /// replaces exactly that substyle instead of matching on display name.
    /// `None` on the pack signature and on profiles trained before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_source_id: Option<String>,

    /// When this style was created
    pub created_at: String,

    /// Last used timestamp
    pub last_used: Option<String>,

    /// Optional adaptive model learned from training data.
    #[serde(default)]
    pub adaptive_model: Option<AdaptiveRegressionModel>,

    /// Average feature signature learned from deep training samples.
    #[serde(default)]
    pub feature_signature: Option<FeatureSignature>,

    /// The kind of photos the style was trained on. `None` when the scene
    /// model read none of them: the style answers for no kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_signature: Option<SceneSignature>,

    /// The scene light of the training photos whose light the fit read (the
    /// light measures of the current version). `None` when it read none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_distribution: Option<LightDistribution>,

    /// [`STYLE_FIT_VERSION`] of the fit that made this style. Zero on a style
    /// no fit made, or fitted before the generation was recorded.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub fit_version: u32,

    /// Learned mask patterns (sky, subject, etc.) from training data.
    #[serde(default)]
    pub mask_patterns: Vec<MaskPattern>,

    /// Estimated reliance on local masks vs global sliders (0-100).
    #[serde(default)]
    pub mask_reliance_score: f32,

    /// Percentage of training photos using semantic masks.
    #[serde(default)]
    pub semantic_mask_usage_pct: f32,

    /// Overall editing behavior inferred from the training set.
    #[serde(default)]
    pub mask_editing_behavior: MaskEditingBehavior,

    /// Aggregated shooting preferences inferred from the training set.
    #[serde(default)]
    pub shooting_signature: ShootingPreferenceSignature,

    /// Auto-generated descriptive tags for the style.
    #[serde(default)]
    pub tags: Vec<String>,

    /// `.lrcat` this profile was trained from, so the replicate flow can
    /// attach it as crop/straighten/mask seed. `None` for profiles trained
    /// from XMP sidecars or folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_catalog_path: Option<String>,

    /// The photographer's correction of what the style learned (Styles →
    /// Edit), applied on top of the style wherever it runs. `None` is the style
    /// as trained, which is what restoring it returns to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photographer_edit: Option<StyleEdit>,

    /// The photographer locked what the pack learned from their corrections
    /// ([`LearnedCorrection`]): it stays applied and is no longer updated. On
    /// the pack's signature.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub learning_locked: bool,

    /// The photographer took the pack out of Auto smart: it never chooses the
    /// pack, which stays applicable by hand. On the pack's signature.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smart_auto_off: bool,
}

/// Deltas over the style's own result, plus the camera profile it should use
/// instead of the one it decides.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct StyleEdit {
    #[serde(default)]
    pub exposure: f32,
    #[serde(default)]
    pub contrast: i32,
    #[serde(default)]
    pub highlights: i32,
    #[serde(default)]
    pub shadows: i32,
    #[serde(default)]
    pub saturation: i32,
    #[serde(default)]
    pub vibrance: i32,
    #[serde(default)]
    pub clarity: i32,
    #[serde(default)]
    pub texture: i32,
    /// White balance: the temperature in mired, warmer for a positive value,
    /// and the tint in its slider's steps. The pipeline lands them after the
    /// white-balance policy, which sets both whole.
    #[serde(default)]
    pub temperature: i32,
    #[serde(default)]
    pub tint: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_profile: Option<crate::CameraProfile>,
}

impl StyleEdit {
    /// crs: slider domain: integer levers, exposure in stops.
    const LEVER: (i32, i32) = (-100, 100);
    const EXPOSURE: (f32, f32) = (-5.0, 5.0);

    pub fn apply(&self, adjustments: &mut DevelopSettings) {
        let nudge = |value: &mut i32, delta: i32| {
            *value = (*value + delta).clamp(Self::LEVER.0, Self::LEVER.1);
        };
        adjustments.exposure =
            (adjustments.exposure + self.exposure).clamp(Self::EXPOSURE.0, Self::EXPOSURE.1);
        nudge(&mut adjustments.contrast, self.contrast);
        nudge(&mut adjustments.highlights, self.highlights);
        nudge(&mut adjustments.shadows, self.shadows);
        nudge(&mut adjustments.saturation, self.saturation);
        nudge(&mut adjustments.vibrance, self.vibrance);
        nudge(&mut adjustments.clarity, self.clarity);
        nudge(&mut adjustments.texture, self.texture);
        // A profile of another brand never lands on this body, as for the
        // profile a style decides itself.
        if let Some(profile) = &self.camera_profile
            && crate::brand_compatible(profile, adjustments.camera_make.as_deref())
        {
            adjustments.camera_profile = profile.clone();
        }
    }
}

/// What a style learned from the photographer's corrections of the photos it
/// developed, on top of the trained style, which it never changes: colour
/// develops and black-and-white ones apart.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LearnedCorrection {
    pub colour: LearnedLayer,
    pub black_white: LearnedLayer,
}

/// One kind's learned correction, lever by lever.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LearnedLayer {
    /// Corrected the same way in enough jobs: applied.
    pub levers: Vec<LearnedLever>,
    /// Corrected in too few jobs so far: not applied.
    pub waiting: Vec<LearnedLever>,
}

/// One lever's learned correction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LearnedLever {
    /// The lever's key in the develop record.
    pub key: String,
    /// The constant shift on the lever's own scale, the temperature in mired;
    /// with a light answer, the shift of a photo whose light is not known.
    pub shift: f32,
    /// Jobs whose typical correction agrees with the constant shift; with a
    /// light answer, the jobs it was weighed on.
    pub jobs: u32,
    /// Photos with the lever corrected, in every job.
    pub photos: u32,
    /// The share of the error on held-out jobs the regression on the photo's
    /// light takes off the same regression without the light, when the
    /// corrections were enough to weigh it: above zero the lever follows the
    /// photo's light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_out_gain: Option<f32>,
    /// The correction on the photo's light, when it predicted the held-out
    /// jobs better.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<LearnedLight>,
}

/// A correction that follows the photo's light: a regression on the light
/// columns of the photo (`WrittenLight`), bounded by the support of the
/// corrections it was fitted on.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LearnedLight {
    pub regression: SliderRegressionModel,
    pub support: SliderSupport,
}

/// A learned mask pattern from style profiling.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MaskPattern {
    pub mask_type: MaskType,
    pub usage_pct: f32,
    pub adjustments: crate::masking::MaskAdjustments,
    pub enabled: bool,
}

/// Overall editing behavior inferred from the training set.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MaskEditingBehavior {
    #[default]
    GlobalFirst,
    Balanced,
    MaskFirst,
}

/// Aggregated shooting preferences inferred from the training set.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ShootingPreferenceSignature {
    pub sample_count: usize,
    pub metadata_coverage_pct: f32,
    pub median_iso: Option<u32>,
    pub median_focal_length: Option<f32>,
    pub median_aperture: Option<f32>,
    pub median_exposure_time: Option<f32>,
    pub wide_focal_pct: f32,
    pub normal_focal_pct: f32,
    pub tele_focal_pct: f32,
    pub low_iso_pct: f32,
    pub high_iso_pct: f32,
    pub wide_aperture_pct: f32,
    pub fast_shutter_pct: f32,
    pub slow_shutter_pct: f32,
}

/// Types of masks that can be learned and reapplied.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum MaskType {
    Sky,
    Subject,
    Background,
    RadialGradient,
    LinearGradient,
    Range,
}

impl StyleProfile {
    /// Create a new style profile
    pub fn new(name: String, genre: PhotoGenre, model_path: PathBuf) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            genre,
            model_path,
            training_info: TrainingMetadata::default(),
            sample_adjustments: crate::DevelopSettings::default(),
            confidence: 50.0,
            is_builtin: false,
            pack_source_id: None,
            creator: None,
            description: None,
            preview_image: None,
            pack_id: None,
            pack_name: None,
            is_pack_default: false,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_used: None,
            adaptive_model: None,
            feature_signature: None,
            scene_signature: None,
            light_distribution: None,
            fit_version: 0,
            mask_patterns: Vec::new(),
            mask_reliance_score: 0.0,
            semantic_mask_usage_pct: 0.0,
            mask_editing_behavior: MaskEditingBehavior::GlobalFirst,
            shooting_signature: ShootingPreferenceSignature::default(),
            tags: Vec::new(),
            source_catalog_path: None,
            photographer_edit: None,
            learning_locked: false,
            smart_auto_off: false,
        }
    }

    /// Create a built-in preset style
    pub fn builtin(name: &str, genre: PhotoGenre, model_path: PathBuf) -> Self {
        let mut profile = Self::new(name.to_string(), genre, model_path);
        profile.is_builtin = true;
        profile.creator = Some("RedLnx".to_string());
        profile.confidence = 80.0;
        profile
    }

    /// Whether this style is a photographic preset layered over Auto
    /// normalization (built-in RedLnx Essentials and variants derived from
    /// them), rather than a trained adaptive model.
    pub fn uses_auto_preset(&self) -> bool {
        self.is_builtin
            || (self.adaptive_model.is_none()
                && matches!(
                    self.training_info.base_model.as_deref(),
                    Some("builtin-auto" | "heuristic-baseline")
                ))
    }
}

/// Training metadata for a style profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrainingMetadata {
    /// Number of photos used for training
    pub photo_count: usize,

    /// Training date (ISO 8601)
    pub training_date: String,

    /// Average ISO of training photos
    pub avg_iso: Option<u32>,

    /// Special characteristics learned
    pub specialties: Vec<String>,

    /// Training duration in minutes
    pub training_duration_minutes: Option<u32>,

    /// Final loss value (lower is better)
    pub final_loss: Option<f32>,

    /// Base model used (if any)
    pub base_model: Option<String>,
}

impl Default for TrainingMetadata {
    fn default() -> Self {
        Self {
            photo_count: 0,
            training_date: chrono::Utc::now().to_rfc3339(),
            avg_iso: None,
            specialties: Vec::new(),
            training_duration_minutes: None,
            final_loss: None,
            base_model: None,
        }
    }
}

/// Library of available style profiles.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StyleLibrary {
    /// All available profiles (built-in + user-trained)
    profiles: HashMap<Uuid, StyleProfile>,

    /// Currently active/default profile
    active_profile_id: Option<Uuid>,

    /// Enable automatic genre detection
    auto_detect_genre: bool,

    /// Path to library storage
    storage_path: Option<PathBuf>,

    /// Why the file this library stands in for could not be read: [`Self::save`]
    /// refuses to write over it.
    #[serde(skip)]
    unreadable: Option<String>,
}

impl StyleLibrary {
    /// Create a new empty library
    pub fn new() -> Self {
        Self {
            profiles: HashMap::new(),
            active_profile_id: None,
            auto_detect_genre: true,
            storage_path: None,
            unreadable: None,
        }
    }

    /// Stand in for a library file that could not be read (`reason`): every
    /// later [`Self::save`] fails instead of replacing it.
    pub fn refuse_saves(&mut self, reason: String) {
        self.unreadable = Some(reason);
    }

    /// Ensure built-in presets exist and are updated. Returns whether it
    /// inserted a preset or changed one.
    pub fn upsert_built_in_presets(&mut self) -> bool {
        let mut changed = false;
        for (name, genre) in BUILT_IN_PROFILES.iter() {
            let existing_id = self
                .profiles
                .iter()
                .find(|(_, profile)| profile.is_builtin && profile.name == *name)
                .map(|(id, _)| *id);

            if let Some(profile_id) = existing_id {
                if let Some(profile) = self.profiles.get_mut(&profile_id) {
                    let before = profile.clone();
                    profile.genre = *genre;
                    profile.model_path = PathBuf::new();
                    profile.sample_adjustments = builtin_adjustments(name, *genre);
                    profile.confidence = profile.confidence.max(80.0);
                    profile.description =
                        Some(default_builtin_description(name, *genre).to_string());
                    profile.training_info.photo_count = 0;
                    profile.training_info.base_model = Some("builtin-auto".to_string());
                    changed |= *profile != before;
                }
            } else {
                let mut profile = StyleProfile::builtin(name, *genre, PathBuf::new());
                profile.sample_adjustments = builtin_adjustments(name, *genre);
                profile.description = Some(default_builtin_description(name, *genre).to_string());
                profile.training_info.photo_count = 0;
                profile.training_info.base_model = Some("builtin-auto".to_string());
                self.add_profile(profile);
                changed = true;
            }
        }
        changed
    }

    /// Add a profile to the library
    pub fn add_profile(&mut self, profile: StyleProfile) {
        self.profiles.insert(profile.id, profile);
    }

    /// Remove a profile
    pub fn remove_profile(&mut self, id: Uuid) -> Option<StyleProfile> {
        self.profiles.remove(&id)
    }

    /// Get a profile by ID
    pub fn get_profile(&self, id: Uuid) -> Option<&StyleProfile> {
        self.profiles.get(&id)
    }

    /// Get mutable reference to profile
    pub fn get_profile_mut(&mut self, id: Uuid) -> Option<&mut StyleProfile> {
        self.profiles.get_mut(&id)
    }

    /// Deterministic flat family for a profile. Membership already lives in
    /// `pack_id`; no parent/subpack schema is introduced. The default profile
    /// sorts first, then UUID order makes export and routing stable.
    pub fn profile_family(&self, id: Uuid) -> Vec<&StyleProfile> {
        let Some(selected) = self.profiles.get(&id) else {
            return Vec::new();
        };
        let Some(pack_id) = selected.pack_id.as_deref() else {
            return vec![selected];
        };
        let mut family: Vec<&StyleProfile> = self
            .profiles
            .values()
            .filter(|profile| profile.pack_id.as_deref() == Some(pack_id))
            .collect();
        family.sort_by(|left, right| {
            right
                .is_pack_default
                .cmp(&left.is_pack_default)
                .then_with(|| left.id.cmp(&right.id))
        });
        family
    }

    /// Get all profiles
    pub fn all_profiles(&self) -> Vec<&StyleProfile> {
        self.profiles.values().collect()
    }

    /// Set active profile
    pub fn set_active(&mut self, id: Uuid) -> Result<(), String> {
        if self.profiles.contains_key(&id) {
            self.active_profile_id = Some(id);
            if let Some(profile) = self.profiles.get_mut(&id) {
                profile.last_used = Some(chrono::Utc::now().to_rfc3339());
            }
            Ok(())
        } else {
            Err("Profile not found".to_string())
        }
    }

    /// Export library to file
    pub fn save(&self, path: &Path) -> crate::Result<()> {
        if let Some(reason) = &self.unreadable {
            return Err(crate::PhotoStyleError::Config(format!(
                "The style library could not be read ({reason}): nothing is saved over it"
            )));
        }
        // Compact JSON: trained profiles carry megabytes of samples and every
        // style edit rewrites the whole file; pretty printing doubles it.
        let json = serde_json::to_vec(self).map_err(|e| {
            crate::PhotoStyleError::Config(format!("Failed to serialize library: {}", e))
        })?;
        crate::canonical_io::atomic_write_canonical(path, &json)
            .map_err(crate::PhotoStyleError::Io)?;
        Ok(())
    }

    /// Import library from file
    pub fn load(path: &PathBuf) -> crate::Result<Self> {
        let json = std::fs::read_to_string(path).map_err(crate::PhotoStyleError::Io)?;
        let library: Self = serde_json::from_str(&json).map_err(|e| {
            crate::PhotoStyleError::Config(format!("Failed to deserialize library: {}", e))
        })?;
        Ok(library)
    }

    /// The profiles of a library file that [`Self::load`] could not read
    /// whole, each read on its own, with the number that did not read. `None`
    /// when the file is not JSON.
    pub fn salvage(path: &Path) -> Option<(Self, usize)> {
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let mut library = Self::new();
        let mut unread = 0;
        if let Some(serde_json::Value::Object(profiles)) =
            value.get_mut("profiles").map(serde_json::Value::take)
        {
            for (_, profile) in profiles {
                match serde_json::from_value::<StyleProfile>(profile) {
                    Ok(profile) => library.add_profile(profile),
                    Err(_) => unread += 1,
                }
            }
        }
        library.active_profile_id = value
            .get("active_profile_id")
            .and_then(|id| serde_json::from_value::<Uuid>(id.clone()).ok())
            .filter(|id| library.profiles.contains_key(id));
        if let Some(auto_detect_genre) = value.get("auto_detect_genre").and_then(|v| v.as_bool()) {
            library.auto_detect_genre = auto_detect_genre;
        }
        Some((library, unread))
    }

    /// Count total profiles
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Check if library is empty
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

/// Built-in preset profiles that ship with the application
pub const BUILT_IN_PROFILES: &[(&str, PhotoGenre)] = &[
    ("Concert Pro", PhotoGenre::Concert),
    ("Wedding Classic", PhotoGenre::Wedding),
    ("Event Standard", PhotoGenre::Event),
    ("Landscape Natural", PhotoGenre::Landscape),
    ("Portrait Soft", PhotoGenre::Portrait),
    ("Street Documentary", PhotoGenre::Street),
    ("Travel", PhotoGenre::Landscape),
    ("Nostalgic", PhotoGenre::General),
    ("Food", PhotoGenre::Food),
];

fn default_builtin_description(name: &str, genre: PhotoGenre) -> &'static str {
    match name {
        "Travel" => return "Sunlit golden highlights, deep skies and subtle film grain",
        "Nostalgic" => return "Warm analog matte blacks, muted foliage and soft halation",
        "Food" => return "Rich natural color, crisp ingredient texture and clean whites",
        _ => {}
    }
    match genre {
        PhotoGenre::Concert => "Deep blacks, protected stage colour and subtle spotlight glow",
        PhotoGenre::Wedding => "Luminous skin, airy highlight roll-off and calm editorial greens",
        PhotoGenre::Event => "Faithful documentary contrast and clean colour under mixed light",
        PhotoGenre::Landscape => "Clear outdoor micro-contrast, deep skies and authentic foliage",
        PhotoGenre::Portrait => "Velvety skin transitions, gentle tonal roll-off and soft glow",
        PhotoGenre::Street => "Crisp silver-gelatin monochrome with deep shadows and fine grain",
        _ => "Balanced photographic look over automatic light and white balance",
    }
}

fn builtin_curve5(y0: f32, y1: f32, y2: f32, y3: f32, y4: f32) -> crate::ToneCurveSettings {
    crate::ToneCurveSettings {
        use_point_curve: true,
        point_curve: crate::PointCurve {
            points: vec![
                crate::ToneCurvePoint::new(0.0, y0),
                crate::ToneCurvePoint::new(0.25, y1),
                crate::ToneCurvePoint::new(0.50, y2),
                crate::ToneCurvePoint::new(0.75, y3),
                crate::ToneCurvePoint::new(1.0, y4),
            ],
            ..Default::default()
        },
        ..Default::default()
    }
}

fn builtin_cg(hue: i32, saturation: i32, luminance: i32) -> crate::ColorGrading {
    crate::ColorGrading {
        hue,
        saturation,
        luminance,
    }
}

fn builtin_hsl(hue: i32, saturation: i32, luminance: i32) -> crate::HSLChannel {
    crate::HSLChannel {
        hue,
        saturation,
        luminance,
    }
}

/// Curated photographic look presets for RedLnx Essentials.
///
/// Exposure, highlights, shadows and white balance stay neutral here because
/// the pipeline solves them per photo through Auto before applying the look's
/// creative grade and tonal intent.
fn builtin_adjustments(name: &str, genre: PhotoGenre) -> DevelopSettings {
    let mut adj = DevelopSettings::user_defaults();

    match name {
        "Travel" => {
            adj.contrast = 10;
            adj.whites = 6;
            adj.blacks = -6;
            adj.texture = 6;
            adj.clarity = 6;
            adj.dehaze = 4;
            adj.vibrance = 14;
            adj.saturation = -2;
            adj.tone_curve_settings = builtin_curve5(0.01, 0.24, 0.515, 0.775, 0.995);
            adj.shadows_tint = builtin_cg(205, 10, 0);
            adj.highlights_tint = builtin_cg(40, 12, 3);
            adj.color_grading_blending = 60;
            adj.hsl.orange = builtin_hsl(-4, 8, 4);
            adj.hsl.yellow = builtin_hsl(-8, 4, 0);
            adj.hsl.green = builtin_hsl(-8, -10, -4);
            adj.hsl.aqua = builtin_hsl(-8, 10, -4);
            adj.hsl.blue = builtin_hsl(-10, 8, -10);
            adj.grain.enabled = true;
            adj.grain.amount = 8.0;
            adj.grain.size = 20.0;
            adj.grain.roughness = 40.0;
            adj.grain.film_type = crate::FilmGrainType::KodakPortra;
            return adj;
        }
        "Nostalgic" => {
            adj.contrast = -4;
            adj.whites = -6;
            adj.blacks = 8;
            adj.texture = -4;
            adj.vibrance = -6;
            adj.saturation = -8;
            adj.tone_curve_settings = builtin_curve5(0.055, 0.25, 0.505, 0.74, 0.955);
            adj.shadows_tint = builtin_cg(195, 10, 3);
            adj.midtones_tint = builtin_cg(38, 7, 0);
            adj.highlights_tint = builtin_cg(44, 14, 2);
            adj.color_grading_blending = 70;
            adj.hsl.red = builtin_hsl(6, -10, 0);
            adj.hsl.yellow = builtin_hsl(-12, -14, 4);
            adj.hsl.green = builtin_hsl(-16, -24, -6);
            adj.hsl.blue = builtin_hsl(-12, -20, 6);
            adj.halation.enabled = true;
            adj.halation.size = 16.0;
            adj.halation.threshold = 88.0;
            adj.halation.strength = 16.0;
            adj.halation.warmth = 85.0;
            adj.grain.enabled = true;
            adj.grain.amount = 18.0;
            adj.grain.size = 28.0;
            adj.grain.roughness = 50.0;
            adj.grain.film_type = crate::FilmGrainType::KodakPortra;
            return adj;
        }
        "Food" => {
            adj.contrast = 8;
            adj.whites = 6;
            adj.blacks = -6;
            adj.texture = 12;
            adj.clarity = 5;
            adj.vibrance = 12;
            adj.tone_curve_settings = builtin_curve5(0.0, 0.24, 0.515, 0.765, 0.99);
            adj.shadows_tint = builtin_cg(215, 4, -2);
            adj.highlights_tint = builtin_cg(38, 8, 2);
            adj.hsl.red = builtin_hsl(2, 8, -2);
            adj.hsl.orange = builtin_hsl(-2, 10, 4);
            adj.hsl.yellow = builtin_hsl(0, 6, 4);
            adj.hsl.green = builtin_hsl(6, 8, -4);
            adj.hsl.blue = builtin_hsl(0, -14, 0);
            adj.post_crop_vignette.enabled = true;
            adj.post_crop_vignette.amount = -8.0;
            adj.post_crop_vignette.midpoint = 60.0;
            adj.post_crop_vignette.feather = 70.0;
            return adj;
        }
        _ => {}
    }

    match genre {
        PhotoGenre::Concert => {
            adj.contrast = 12;
            adj.whites = 6;
            adj.blacks = -8;
            adj.texture = 6;
            adj.clarity = 8;
            adj.dehaze = 4;
            adj.vibrance = 8;
            adj.saturation = -2;
            adj.tone_curve_settings = builtin_curve5(0.0, 0.22, 0.50, 0.78, 0.99);
            adj.shadows_tint = builtin_cg(225, 10, -4);
            adj.highlights_tint = builtin_cg(38, 8, 2);
            adj.color_grading_blending = 60;
            adj.hsl.orange = builtin_hsl(0, 0, 4);
            adj.hsl.blue = builtin_hsl(0, 0, -6);
            adj.hsl.magenta = builtin_hsl(0, -6, 0);
            adj.bloom.enabled = true;
            adj.bloom.size = 14.0;
            adj.bloom.threshold = 84.0;
            adj.bloom.strength = 14.0;
            adj.post_crop_vignette.enabled = true;
            adj.post_crop_vignette.amount = -10.0;
            adj.post_crop_vignette.midpoint = 55.0;
            adj.post_crop_vignette.feather = 65.0;
        }
        PhotoGenre::Wedding => {
            adj.contrast = 4;
            adj.whites = 4;
            adj.blacks = -4;
            adj.texture = -4;
            adj.vibrance = 6;
            adj.saturation = -4;
            adj.tone_curve_settings = builtin_curve5(0.015, 0.255, 0.52, 0.76, 0.985);
            adj.midtones_tint = builtin_cg(36, 4, 2);
            adj.highlights_tint = builtin_cg(42, 7, 3);
            adj.color_grading_blending = 65;
            adj.hsl.orange = builtin_hsl(0, -4, 8);
            adj.hsl.yellow = builtin_hsl(-10, -16, 4);
            adj.hsl.green = builtin_hsl(-14, -22, -6);
            adj.hsl.blue = builtin_hsl(0, -8, 4);
            adj.pro_mist.enabled = true;
            adj.pro_mist.strength = 12.0;
            adj.pro_mist.size = 50.0;
            adj.pro_mist.threshold = 72.0;
            adj.pro_mist.veil = 35.0;
            adj.pro_mist.blacks = 60.0;
            adj.pro_mist.softness = 25.0;
            adj.pro_mist.color = 15.0;
        }
        PhotoGenre::Event => {
            adj.contrast = 8;
            adj.whites = 6;
            adj.blacks = -6;
            adj.texture = 4;
            adj.clarity = 5;
            adj.vibrance = 6;
            adj.tone_curve_settings = builtin_curve5(0.0, 0.24, 0.51, 0.76, 1.0);
            adj.shadows_tint = builtin_cg(215, 4, 0);
            adj.highlights_tint = builtin_cg(40, 4, 0);
            adj.hsl.orange = builtin_hsl(0, 0, 4);
            adj.hsl.yellow = builtin_hsl(0, -6, 0);
        }
        PhotoGenre::Landscape => {
            adj.contrast = 10;
            adj.whites = 8;
            adj.blacks = -8;
            adj.texture = 8;
            adj.clarity = 8;
            adj.dehaze = 6;
            adj.vibrance = 10;
            adj.tone_curve_settings = builtin_curve5(0.0, 0.235, 0.505, 0.77, 1.0);
            adj.shadows_tint = builtin_cg(215, 6, -2);
            adj.highlights_tint = builtin_cg(42, 8, 2);
            adj.hsl.yellow = builtin_hsl(-6, 4, 0);
            adj.hsl.green = builtin_hsl(6, -6, -4);
            adj.hsl.aqua = builtin_hsl(0, 6, -6);
            adj.hsl.blue = builtin_hsl(-4, 6, -12);
        }
        PhotoGenre::Portrait => {
            adj.contrast = 4;
            adj.whites = 2;
            adj.blacks = -2;
            adj.texture = -6;
            adj.vibrance = 5;
            adj.saturation = -3;
            adj.tone_curve_settings = builtin_curve5(0.015, 0.25, 0.515, 0.755, 0.98);
            adj.shadows_tint = builtin_cg(215, 5, 0);
            adj.midtones_tint = builtin_cg(32, 6, 2);
            adj.hsl.red = builtin_hsl(4, -6, 4);
            adj.hsl.orange = builtin_hsl(2, -5, 8);
            adj.hsl.yellow = builtin_hsl(0, -12, 0);
            adj.soften.enabled = true;
            adj.soften.size = 35.0;
            adj.soften.saturation = 92.0;
            adj.soften.brightness = 0.12;
            adj.soften.mix = 12.0;
            adj.post_crop_vignette.enabled = true;
            adj.post_crop_vignette.amount = -8.0;
            adj.post_crop_vignette.midpoint = 60.0;
            adj.post_crop_vignette.feather = 75.0;
        }
        PhotoGenre::Street => {
            adj.convert_to_grayscale = true;
            adj.contrast = 16;
            adj.whites = 8;
            adj.blacks = -10;
            adj.texture = 8;
            adj.clarity = 10;
            adj.dehaze = 4;
            adj.tone_curve_settings = builtin_curve5(0.01, 0.205, 0.49, 0.785, 0.99);
            // Yellow-orange B&W channel separation before grayscale conversion.
            adj.hsl.red = builtin_hsl(0, 0, 6);
            adj.hsl.orange = builtin_hsl(0, 0, 10);
            adj.hsl.aqua = builtin_hsl(0, 0, -10);
            adj.hsl.blue = builtin_hsl(0, 0, -18);
            adj.grain.enabled = true;
            adj.grain.amount = 16.0;
            adj.grain.size = 24.0;
            adj.grain.roughness = 52.0;
            adj.grain.film_type = crate::FilmGrainType::KodakTriX;
            adj.post_crop_vignette.enabled = true;
            adj.post_crop_vignette.amount = -10.0;
            adj.post_crop_vignette.midpoint = 55.0;
            adj.post_crop_vignette.feather = 70.0;
        }
        _ => {}
    }

    adj
}

/// How the style path sets a photo's white balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, Default)]
pub enum WhiteBalancePolicy {
    /// Apply the WB offset learned from the style profile around this photo's
    /// automatic white point; without that fit or point, `Neutral`.
    #[default]
    StyleLearned,
    /// Force a neutral white point: scene-aware multi-signal estimation when
    /// available, fallback to daylight 5500K.
    Neutral,
}

fn default_mask_strength() -> f32 {
    100.0
}

fn default_mask_enabled() -> bool {
    true
}

pub const DEFAULT_EXPORT_RESOLUTION_DPI: u16 = 300;

/// Configuration for the processing pipeline
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineConfig {
    /// Number of parallel workers
    pub workers: usize,

    /// Enable GPU acceleration for feature extraction
    pub use_gpu: bool,

    /// White balance handling policy for processing.
    #[serde(default)]
    pub wb_policy: WhiteBalancePolicy,

    /// Learned semantic mask strength (0-100).
    #[serde(default = "default_mask_strength")]
    pub mask_strength: f32,

    /// Apply learned sky mask patterns when available.
    #[serde(default = "default_mask_enabled")]
    pub enable_sky_masks: bool,

    /// Apply learned subject mask patterns when available.
    #[serde(default = "default_mask_enabled")]
    pub enable_subject_masks: bool,

    /// Apply learned background mask patterns when available.
    #[serde(default = "default_mask_enabled")]
    pub enable_background_masks: bool,

    /// How much of the photographer’s trained style is blended in (0.0 = equalizing only,
    /// 1.0 = full alter ego).  Creative sliders (clarity, dehaze, vibrance, film sim, etc.)
    /// are attenuated; base corrections (exposure, shadows, NR, sharpening, WB) stay at
    /// 100 % so the image never looks unprocessed.
    #[serde(default = "default_style_strength")]
    pub style_strength: f32,

    /// crs:→RedLnx translation seam v1 (engine `lr_seam`). When `true` the
    /// native render sees the translated view of imported values; the XMP
    /// write path never does, the sidecar keeps crs: grammar. Off by default:
    /// the tone levers follow the crs response themselves, and the v1 table
    /// fitted before they did renders an imported develop brighter. A `bool`
    /// keeps `redlnx-common` engine-free.
    #[serde(default)]
    pub lr_seam_v1: bool,

    /// The style's learned correction in force for this run, set per plan as
    /// the strength is; never stored.
    #[serde(skip)]
    pub learned: LearnedCorrection,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            workers: 4,
            use_gpu: true,
            wb_policy: WhiteBalancePolicy::StyleLearned,
            mask_strength: 100.0,
            enable_sky_masks: true,
            enable_subject_masks: true,
            enable_background_masks: true,
            style_strength: 1.0,
            lr_seam_v1: false,
            learned: LearnedCorrection::default(),
        }
    }
}

fn default_style_strength() -> f32 {
    1.0
}

/// Training configuration for creating new styles
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyleTrainingConfig {
    /// Name for the new style
    pub style_name: String,

    /// Genre being trained
    pub genre: PhotoGenre,

    /// Photos to train on (RAW + XMP pairs)
    pub photo_count: usize,

    /// Base model to start from (optional)
    pub base_model: Option<Uuid>,

    /// Number of training epochs
    pub epochs: u32,

    /// Batch size for training
    pub batch_size: usize,

    /// Use GPU acceleration
    pub use_gpu: bool,
}

impl Default for StyleTrainingConfig {
    fn default() -> Self {
        Self {
            style_name: "My Style".to_string(),
            genre: PhotoGenre::General,
            photo_count: 0,
            base_model: None,
            epochs: 50,
            batch_size: 32,
            use_gpu: true,
        }
    }
}

#[cfg(test)]
#[path = "styles_tests.rs"]
mod tests;
