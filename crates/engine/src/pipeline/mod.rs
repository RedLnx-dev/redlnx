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

//! Style application: extract a photo's features and generate its develop
//! from the style, its models and those features.

mod adaptation;
mod blend;
mod config;
mod generate;
mod io;
mod merge;
mod scene;
mod scene_guidance;
mod style_strength;
pub use style_strength::preset_at_strength;
pub mod white_balance;

use config::scene_classifier_session_count;
use generate::{blend_i32_value, clamp_adjustments, clamp_range};
pub(crate) use io::resolve_model_path;
// Re-exported for the `#[path]` test module's `use super::*`.
pub(crate) use merge::merge_adjustments;
#[cfg(test)]
pub(crate) use redlnx_common::masking::MaskAdjustments;

use image::DynamicImage;
use redlnx_common::{
    DevelopSettings, ImageFeatures, PhotoStyleError, PipelineConfig, Result, StyleProfile,
};
use redlnx_core::RawProcessor;
use redlnx_ml::SceneClassifier;
use redlnx_render::operators::basic::film_negative;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};

use crate::adaptive_model::apply_style_prediction;
use scene::scene_classifier_recovery_message;

#[derive(Debug)]
enum PredictionOutcome {
    Applied,
    /// The style carries no adaptive model.
    NotApplied,
}

impl PredictionOutcome {
    fn is_applied(&self) -> bool {
        matches!(self, Self::Applied)
    }
}

/// The develop a style starts from on a photo with none: the cold start, with
/// the style's grading blending and balance rather than the struct's 0 (crs
/// defaults are 50).
pub(crate) fn style_cold_start(style: &StyleProfile) -> DevelopSettings {
    let mut fresh = DevelopSettings::user_defaults();
    fresh.color_grading_blending = style.sample_adjustments.color_grading_blending;
    fresh.split_toning_balance = style.sample_adjustments.split_toning_balance;
    fresh
}

pub trait ImageFeatureCache: Send + Sync {
    fn load_features(&self, raw_path: &Path, max_dimension: u32) -> Option<ImageFeatures>;
    fn store_features(&self, raw_path: &Path, max_dimension: u32, features: &ImageFeatures);
}

/// Processing pipeline for applying styles to photos.
pub struct ProcessingPipeline {
    config: PipelineConfig,
    raw_processor: RawProcessor,
    scene_classifier: Option<Arc<SceneClassifier>>,
    feature_cache: Option<Arc<dyn ImageFeatureCache>>,
    /// The photo open in the Develop and its frame decoded without a DCP.
    open_frame: Option<(PathBuf, Arc<redlnx_core::RawLinearFrame>)>,
}

impl ProcessingPipeline {
    /// Create a new processing pipeline with the given configuration.
    pub fn new(config: PipelineConfig) -> Self {
        let scene_classifier = Self::load_scene_classifier_optional(config.workers);
        Self::with_scene_classifier(config, scene_classifier)
    }

    /// A pipeline that never loads the ONNX scene classifier, for
    /// scene-independent contexts (`synthesize_style_adjustments`, the
    /// mask-chain diagnostic): skips the slow model load, and a half-rebuilt
    /// scene model cannot block or pollute the result.
    pub fn new_without_scene_classifier(config: PipelineConfig) -> Self {
        Self::with_scene_classifier(config, None)
    }

    /// Create a processing pipeline and fail fast if the bundled scene model is unavailable.
    pub fn new_required_scene_classifier(config: PipelineConfig) -> Result<Self> {
        let scene_classifier = Some(Self::load_scene_classifier_required(config.workers)?);
        Ok(Self::with_scene_classifier(config, scene_classifier))
    }

    /// A pipeline around an already initialized scene classifier, so
    /// diagnostics share one inference session instead of warming a second.
    pub fn new_with_scene_classifier(
        config: PipelineConfig,
        scene_classifier: Arc<SceneClassifier>,
    ) -> Self {
        Self::with_scene_classifier(config, Some(scene_classifier))
    }

    fn with_scene_classifier(
        config: PipelineConfig,
        scene_classifier: Option<Arc<SceneClassifier>>,
    ) -> Self {
        let use_gpu = config.use_gpu;
        Self {
            config,
            raw_processor: RawProcessor {
                max_dimension: 2048,
                use_gpu,
            },
            scene_classifier,
            feature_cache: None,
            open_frame: None,
        }
    }

    pub fn with_image_feature_cache(
        mut self,
        feature_cache: Option<Arc<dyn ImageFeatureCache>>,
    ) -> Self {
        self.feature_cache = feature_cache;
        self
    }

    /// The frame of the photo open in the Develop, decoded without a DCP: the
    /// photo's automatic white point is read off it instead of a second decode.
    pub fn with_open_frame(
        mut self,
        path: PathBuf,
        frame: Arc<redlnx_core::RawLinearFrame>,
    ) -> Self {
        self.open_frame = Some((path, frame));
        self
    }

    /// The `lr_seam` version renders and plans run under; off (default) is the
    /// v0 identity.
    pub(crate) fn lr_seam_version(&self) -> crate::lr_seam::SeamVersion {
        crate::lr_seam::SeamVersion::from_v1_toggle(self.config.lr_seam_v1)
    }

    /// Load the scene classifier from the default model path, or fail. Caches
    /// the classifier and load failures so repeated construction never starts
    /// concurrent ONNX session initialization.
    fn load_scene_classifier_required(workers: usize) -> Result<Arc<SceneClassifier>> {
        let model_path = resolve_model_path(std::path::Path::new("models/scene_classifier.onnx"));
        let display_path = model_path.display().to_string();
        let sessions = scene_classifier_session_count(workers);
        match SceneClassifier::load_preferred_cached_with_sessions(&model_path, sessions) {
            Ok(loaded) => {
                if !loaded.cached {
                    info!(
                        "Scene classifier loaded from {} with provider {} sessions {}",
                        display_path,
                        loaded.model.execution_provider(),
                        loaded.model.session_count()
                    );
                }
                Ok(loaded.model)
            }
            Err(e) => Err(PhotoStyleError::NotFound(
                scene_classifier_recovery_message(&display_path, &e),
            )),
        }
    }

    fn load_scene_classifier_optional(workers: usize) -> Option<Arc<SceneClassifier>> {
        match Self::load_scene_classifier_required(workers) {
            Ok(classifier) => Some(classifier),
            Err(error) => {
                warn!("{}", error);
                None
            }
        }
    }

    /// Run scene classification on a loaded image and inject the results into features.
    fn classify_and_inject_scene(&self, img: &DynamicImage, features: &mut ImageFeatures) {
        let Some(classifier) = self.scene_classifier.as_ref() else {
            return;
        };

        if let Err(error) = crate::photo_features::classify_scene(classifier, img, features) {
            warn!("Scene classification failed: {}", error);
        }
    }

    /// Load the image once for feature extraction and scene classification.
    #[cfg(test)]
    pub(crate) fn load_and_extract_features(&self, raw_path: &Path) -> Result<ImageFeatures> {
        self.load_and_extract_features_at_dimension(raw_path, self.raw_processor.max_dimension)
    }

    /// Extract the exact feature payload used by apply for this pack, honoring
    /// its persisted training decode dimension and configured inference blocks.
    /// Without the automatic white point: [`Self::record_white_points`].
    pub fn extract_features_for_style(
        &self,
        raw_path: &Path,
        style: &StyleProfile,
    ) -> Result<ImageFeatures> {
        self.load_and_extract_features_at_dimension(
            raw_path,
            self.feature_dimension_for_style(style),
        )
    }

    /// The decode long edge [`Self::extract_features_for_style`] reads
    /// `style`'s features at.
    pub fn feature_dimension_for_style(&self, style: &StyleProfile) -> u32 {
        style
            .adaptive_model
            .as_ref()
            .map(|model| model.feature_max_dimension)
            .filter(|dimension| *dimension > 0)
            .unwrap_or(self.raw_processor.max_dimension)
    }

    fn load_and_extract_features_at_dimension(
        &self,
        raw_path: &Path,
        max_dimension: u32,
    ) -> Result<ImageFeatures> {
        if let Some(features) = self
            .feature_cache
            .as_ref()
            .and_then(|cache| cache.load_features(raw_path, max_dimension))
        {
            return Ok(features);
        }
        let alternate_processor;
        let raw_processor = if max_dimension == self.raw_processor.max_dimension {
            &self.raw_processor
        } else {
            alternate_processor = RawProcessor {
                max_dimension,
                use_gpu: self.config.use_gpu,
            };
            &alternate_processor
        };
        let source = crate::photo_features::read_feature_source(raw_processor, raw_path)
            .map_err(|e| PhotoStyleError::Config(format!("Failed to load image: {}", e)))?;
        let mut features = crate::photo_features::source_features(raw_processor, &source, raw_path);
        features.extracted_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        self.classify_and_inject_scene(&source.image, &mut features);

        if let Some(cache) = &self.feature_cache {
            cache.store_features(raw_path, max_dimension, &features);
        }

        Ok(features)
    }

    /// Writes the Develop's automatic white point into these photos' features,
    /// per light sequence ([`crate::auto_white_sequences`]), the open photo's
    /// off its frame; for a `style` that answers the light, the photo's light
    /// measures too, read on the same base. `proceed` skips a sequence's
    /// probe on `false`.
    pub fn record_white_points(
        &self,
        photos: &mut [(&Path, &mut ImageFeatures)],
        style: &StyleProfile,
        proceed: &(dyn Fn(&Path) -> bool + Sync),
    ) {
        let frame = self
            .open_frame
            .as_ref()
            .map(|(path, frame)| (path.as_path(), frame.as_ref()));
        crate::auto_white_sequences::record_sequence_points(
            photos,
            rayon::current_num_threads(),
            frame,
            style
                .adaptive_model
                .as_ref()
                .is_some_and(crate::adaptive_model::blend::answers_light),
            proceed,
            None,
        );
    }

    /// A style's adjustment recipe (including semantic mask patterns) through
    /// `generate_adjustments_with_shoot`, without decoding a RAW or running the scene
    /// classifier. For the mask-chain diagnostic.
    pub fn synthesize_style_adjustments(&self, style: &StyleProfile) -> DevelopSettings {
        self.generate_adjustments_with_shoot(style, &None, None, None)
            .0
    }

    /// Neutral Auto normalization followed by a curated photographic preset
    /// (RedLnx Essentials and variants derived from them).
    ///
    /// Returns the adjustments and whether Auto solved on the photo's real
    /// pixels (`false` when no `raw_path` was given or the file could not be
    /// decoded). Never runs the legacy JPEG heuristics or scene illuminant
    /// estimate.
    pub(crate) fn generate_builtin_adjustments(
        &self,
        style: &StyleProfile,
        raw_path: Option<&Path>,
        base: Option<&DevelopSettings>,
    ) -> (DevelopSettings, bool) {
        let preset = match base {
            Some(base) => crate::settings_paste::reset_develop(base, &style.sample_adjustments)
                .unwrap_or_else(|_| style.sample_adjustments.clone()),
            None => style.sample_adjustments.clone(),
        };
        let mut adjustments = preset;
        let mut auto_applied = false;
        if let Some(path) = raw_path {
            let exif = self.raw_processor.extract_exif_metadata(path);
            let open = self
                .open_frame
                .as_ref()
                .filter(|(open_path, _)| open_path == path)
                .map(|(_, frame)| frame.as_ref());
            let decoded;
            let frame = match open {
                Some(frame) => Some(frame),
                None => {
                    match redlnx_render::nonraw::decode_photo_frame(path, None, Default::default())
                    {
                        Ok(frame) => {
                            decoded = frame;
                            Some(&decoded)
                        }
                        Err(_) => None,
                    }
                }
            };
            if let Some(preview_base) =
                frame.and_then(|frame| crate::manual_white_balance::probe_base(frame, &exif))
            {
                let fresh = DevelopSettings::user_defaults();
                let options = crate::auto_develop::AutoOptions {
                    white: crate::auto_develop::AutoWhite::Compute,
                    taste: builtin_auto_taste(&style.name, style.genre),
                };
                match crate::auto_develop::auto_develop_with_options(
                    &preview_base,
                    &adjustments,
                    &fresh,
                    &exif,
                    self.lr_seam_version(),
                    options,
                ) {
                    Ok(mut auto) => {
                        auto.adjustments.record = None;
                        adjustments = auto.adjustments;
                        auto_applied = true;
                    }
                    Err(error) => {
                        warn!(path = %path.display(), %error, "builtin Auto pass fell back to preset look");
                    }
                }
            }
        }
        if let Some(edit) = &style.photographer_edit {
            edit.apply(&mut adjustments);
        }
        self.apply_style_strength(&mut adjustments, base);
        self.land_style_colour(&mut adjustments, base);
        if let Some(edit) = &style.photographer_edit {
            if edit.temperature != 0 && adjustments.temperature > 0 {
                let mired = (1e6 / adjustments.temperature as f32 - edit.temperature as f32)
                    .clamp(1e6 / 50_000.0, 1e6 / 2_000.0);
                adjustments.temperature = (1e6 / mired).round() as i32;
            }
            adjustments.tint += edit.tint;
        }
        clamp_adjustments(&mut adjustments);
        (adjustments, auto_applied)
    }

    /// Adjustments for one photo from the style, its models, the features and
    /// the shoot it belongs to, over `base`: the develop the style starts
    /// from, the photo's own started over by [`crate::predict_style::predict_style`].
    /// With them, what the style's learned correction and the job added to
    /// the style's own value, per lever ([`crate::learned_correction::shift`]).
    pub(crate) fn generate_adjustments_with_shoot(
        &self,
        style: &StyleProfile,
        features: &Option<ImageFeatures>,
        base: Option<&DevelopSettings>,
        shoot: Option<&crate::predict_style::ShootContext>,
    ) -> (DevelopSettings, std::collections::BTreeMap<String, f32>) {
        if style.uses_auto_preset() {
            let (adjustments, _) = self.generate_builtin_adjustments(style, None, base);
            return (adjustments, std::collections::BTreeMap::new());
        }
        // The features of a film negative read the scan, not the picture: what
        // answers the photo's light, the tone and the white, stays where the
        // photo starts, and the rest of the style lands.
        let negative = base.filter(|base| !film_negative::is_identity(&base.film_negative));
        let style_anchor = style.sample_adjustments.clone();
        let mode_first = style
            .adaptive_model
            .as_ref()
            .is_some_and(crate::adaptive_model::blend::uses_mode_first_estimator);

        let mut adjustments = if mode_first {
            base.cloned().unwrap_or_else(|| style_cold_start(style))
        } else if let Some(base_adjustments) = base {
            merge_adjustments(base_adjustments, &style_anchor)
        } else {
            style_anchor.clone()
        };
        let regression_context = if mode_first {
            base.cloned().unwrap_or_else(|| style_anchor.clone())
        } else {
            adjustments.clone()
        };
        // The brand guards (the discrete layer, the photographer's edit) read
        // the photo's own make. A photo with no develop under it carries none:
        // the file's EXIF lends it for the generation only, so the develop
        // gains no capture identity it did not have.
        let lent_make = adjustments.camera_make.is_none();
        if lent_make {
            adjustments.camera_make = features
                .as_ref()
                .and_then(|features| features.exif.make.clone());
        }

        // Adaptive stack order:
        // 1. Per-style regression model (if available)
        // 2. Genre + feature heuristics as safety fallback

        let mut adaptive_contributed = false;
        let mut learned_light = None;
        if let Some(features) = features {
            let skip_wb = true;

            let adaptive_outcome = self.apply_adaptive_prediction(
                &mut adjustments,
                style,
                features,
                &regression_context,
                skip_wb,
                shoot.and_then(|shoot| shoot.job_event.as_deref()),
            );
            adaptive_contributed = adaptive_outcome.is_applied();
            let has_ml_contribution = adaptive_contributed;
            // A pack whose equalizing sliders answer the photo's light with
            // the photographer's own offsets has made the corrections the
            // passes below make by rule: its values are held through them.
            let answers_light = style
                .adaptive_model
                .as_ref()
                .is_some_and(crate::adaptive_model::blend::answers_light);
            if let Some(base) = negative {
                learned_light = Some(crate::adaptive_model::equalizing_values(base));
            } else if adaptive_contributed && answers_light {
                learned_light = Some(crate::adaptive_model::equalizing_values(&adjustments));
            }

            // Trained models already encode genre tendencies; heuristics would
            // double-count, so they apply only when no model contributed.
            if !has_ml_contribution {
                self.apply_genre_heuristics(&mut adjustments, style.genre);
            }
            // With a model, skip the brightness delta it already encodes; keep
            // the clipping corrections.
            self.apply_feature_adaptation(
                &mut adjustments,
                features,
                style,
                has_ml_contribution,
                adaptive_contributed,
                learned_light.is_some(),
            );
        } else {
            self.apply_genre_heuristics(&mut adjustments, style.genre);
        }

        // A pack that answers the light keeps its own look: no blend toward
        // the style anchor, no noise caps; its equalizing sliders are held.
        if let Some(light) = learned_light {
            crate::adaptive_model::set_equalizing_values(&mut adjustments, light);
        } else {
            self.apply_style_post_finish(
                &mut adjustments,
                style,
                features.as_ref(),
                adaptive_contributed,
            );
        }
        // Part of the style, so the style strength scales it with the rest.
        if let Some(edit) = &style.photographer_edit {
            edit.apply(&mut adjustments);
        }

        self.apply_style_strength(&mut adjustments, base);
        self.land_style_colour(&mut adjustments, base);
        match negative {
            Some(base) => {
                adjustments.temperature = base.temperature;
                adjustments.tint = base.tint;
            }
            None => self.apply_white_balance_policy(&mut adjustments, style, features.as_ref()),
        }
        // The white of the photographer's own edit: after the policy, which
        // sets the temperature and the tint whole. A develop with no
        // temperature of its own (as shot) keeps it.
        if let Some(edit) = &style.photographer_edit {
            if edit.temperature != 0 && adjustments.temperature > 0 {
                // Within the temperature's own range, so a large step on a
                // cold light stops at the warm end instead of wrapping.
                let mired = (1e6 / adjustments.temperature as f32 - edit.temperature as f32)
                    .clamp(1e6 / 50_000.0, 1e6 / 2_000.0);
                adjustments.temperature = (1e6 / mired).round() as i32;
            }
            adjustments.tint += edit.tint;
        }
        let mut own = adjustments.clone();
        // After the white balance, which sets the temperature and the tint
        // whole; before the job, whose anchors are measured against the pack
        // with it (`batch_plan::pack_develops`), so the job carries only what
        // the hand changed beyond it.
        let light = features
            .as_ref()
            .and_then(crate::adaptive_model::features::light_offset_row);
        crate::learned_correction::apply(
            &mut adjustments,
            &self.config.learned,
            light.as_ref().map(|(row, _)| row.as_slice()),
        );
        // The photographer's own hand in this job moves everything the pack and
        // the heuristics added, by how far the hand sits from the pack.
        if let Some(binding) = shoot.and_then(|shoot| shoot.work_anchor.as_ref()) {
            crate::adaptive_model::work_anchors::sync_job_recipe(&mut adjustments, binding);
        }
        if negative.is_some() {
            // Both also correct the answer to the light, which is not there.
            crate::adaptive_model::set_equalizing_values(
                &mut adjustments,
                crate::adaptive_model::equalizing_values(&own),
            );
            adjustments.temperature = own.temperature;
            adjustments.tint = own.tint;
        }
        if lent_make {
            adjustments.camera_make = None;
        }
        clamp_adjustments(&mut adjustments);
        clamp_adjustments(&mut own);
        let shift = crate::learned_correction::shift(&own, &adjustments);
        // Last, once every writer of the curve's levers has run on the grid.
        crate::adaptive_model::thin_point_curve_grid(
            &mut adjustments.tone_curve_settings.point_curve.points,
        );

        (adjustments, shift)
    }

    /// Resolve the final Temperature/Tint: the learned offset on the photo's
    /// automatic white point, else the multi-signal scene-aware estimate.
    fn apply_white_balance_policy(
        &self,
        adjustments: &mut DevelopSettings,
        style: &StyleProfile,
        features: Option<&ImageFeatures>,
    ) {
        if self.config.wb_policy == redlnx_common::WhiteBalancePolicy::StyleLearned
            && let Some(resolved) =
                style
                    .adaptive_model
                    .as_ref()
                    .zip(features)
                    .and_then(|(model, features)| {
                        crate::adaptive_model::white_balance_offsets::resolve(model, features)
                    })
        {
            adjustments.temperature = resolved.kelvin;
            adjustments.tint = resolved.tint;
            tracing::info!(
                auto_kelvin = resolved.auto_kelvin,
                auto_tint = resolved.auto_tint,
                mired_offset = resolved.mired_offset,
                tint_offset = resolved.tint_offset,
                final_kelvin = adjustments.temperature,
                final_tint = adjustments.tint,
                "learned white-balance offset applied"
            );
            return;
        }
        // The policy is the family's, the fit is per member: a member without
        // a relative fit, or a photo without an automatic white point, starts
        // from the scene-aware estimate, as a pack that learned none does
        // (`style_wb_policy`), not from the camera's point.
        let estimate = features
            .map(|f| {
                white_balance::estimate_scene_illuminant(
                    f,
                    f.scene_type
                        .as_ref()
                        .and_then(|l| l.as_scene_type())
                        .map(|s| s.name()),
                )
            })
            .unwrap_or_default();
        white_balance::apply_neutral_white_balance(adjustments, estimate);
    }

    /// Apply genre-specific heuristics to adjustments.
    fn apply_genre_heuristics(
        &self,
        adjustments: &mut DevelopSettings,
        genre: redlnx_common::PhotoGenre,
    ) {
        use redlnx_common::PhotoGenre;

        match genre {
            PhotoGenre::Concert => {
                adjustments.clarity = clamp_range(adjustments.clarity + 10, -100, 100);
                adjustments.dehaze = clamp_range(adjustments.dehaze + 5, -100, 100);
            }
            PhotoGenre::Wedding => {
                adjustments.vibrance = clamp_range(adjustments.vibrance + 5, -100, 100);
                adjustments.clarity = clamp_range(adjustments.clarity - 5, -100, 100);
            }
            PhotoGenre::Landscape => {
                adjustments.clarity = clamp_range(adjustments.clarity + 15, -100, 100);
                adjustments.dehaze = clamp_range(adjustments.dehaze + 10, -100, 100);
                adjustments.vibrance = clamp_range(adjustments.vibrance + 10, -100, 100);
            }
            PhotoGenre::Portrait => {
                adjustments.clarity = clamp_range(adjustments.clarity - 10, -100, 100);
                adjustments.texture = clamp_range(adjustments.texture - 5, -100, 100);
            }
            _ => {
                // Default/generic - no special adjustments
            }
        }
    }

    fn apply_adaptive_prediction(
        &self,
        adjustments: &mut DevelopSettings,
        style: &StyleProfile,
        features: &ImageFeatures,
        regression_context: &DevelopSettings,
        skip_wb: bool,
        job_event: Option<&str>,
    ) -> PredictionOutcome {
        let Some(model) = &style.adaptive_model else {
            return PredictionOutcome::NotApplied;
        };
        let mut prediction = crate::predict_style::compose_style_prediction(
            adjustments,
            model,
            features,
            Some(regression_context),
            1.0,
            skip_wb,
        );
        if let Some(event) = job_event {
            prediction.discrete = crate::adaptive_model::blend::decide_discrete_in(
                model,
                Some(event),
                Some(regression_context),
                adjustments,
            );
        }
        apply_style_prediction(adjustments, &prediction);
        PredictionOutcome::Applied
    }

    fn apply_style_post_finish(
        &self,
        adjustments: &mut DevelopSettings,
        style: &StyleProfile,
        features: Option<&ImageFeatures>,
        adaptive_contributed: bool,
    ) {
        let mut strength = if style.is_builtin {
            0.16
        } else {
            (style.confidence / 100.0 * 0.18).clamp(0.08, 0.22)
        };

        if adaptive_contributed {
            strength *= 0.72;
        }

        let tonal_weight = (strength * 0.35).clamp(0.04, 0.14);
        let color_weight = (strength * 0.42).clamp(0.05, 0.18);
        let structure_weight = (strength * 0.38).clamp(0.04, 0.16);
        let exposure_weight = (strength * 0.20).clamp(0.02, 0.08);

        adjustments.exposure = adjustments.exposure * (1.0 - exposure_weight)
            + style.sample_adjustments.exposure * exposure_weight;
        adjustments.contrast = blend_i32_value(
            adjustments.contrast,
            style.sample_adjustments.contrast,
            tonal_weight,
        );
        adjustments.vibrance = blend_i32_value(
            adjustments.vibrance,
            style.sample_adjustments.vibrance,
            color_weight,
        );
        adjustments.saturation = blend_i32_value(
            adjustments.saturation,
            style.sample_adjustments.saturation,
            color_weight,
        );
        adjustments.clarity = blend_i32_value(
            adjustments.clarity,
            style.sample_adjustments.clarity,
            structure_weight,
        );
        adjustments.dehaze = blend_i32_value(
            adjustments.dehaze,
            style.sample_adjustments.dehaze,
            structure_weight,
        );

        if adjustments.highlights > 72 && adjustments.whites > 58 {
            adjustments.whites = clamp_range(adjustments.whites - 8, -100, 100);
        }
        if adjustments.shadows < -72 && adjustments.blacks < -62 {
            adjustments.blacks = clamp_range(adjustments.blacks + 8, -100, 100);
        }

        if let Some(features) = features {
            if features.noise_level > 22.0 {
                adjustments.clarity = clamp_range(adjustments.clarity.min(22), -100, 100);
                adjustments.dehaze = clamp_range(adjustments.dehaze.min(26), -100, 100);
            }
            if features.exposure_metrics.highlight_clipping > 1.55 {
                adjustments.highlights = clamp_range(adjustments.highlights - 6, -100, 100);
            }
        }
    }
}

/// Tonal and white-balance intent paired with each built-in RedLnx Essential.
/// Creative look levers stay zero here because `sample_adjustments` carries
/// them directly before Auto meters exposure, highlights and shadows.
fn builtin_auto_taste(
    name: &str,
    genre: redlnx_common::PhotoGenre,
) -> crate::auto_develop::AutoTaste {
    use crate::auto_develop::AutoTaste;
    use redlnx_common::PhotoGenre;

    match name {
        "Travel" => AutoTaste {
            white_mired: 6.0,
            band_ev: 0.04,
            highlight_bias: 1,
            shadow_bias: 1,
            ..AutoTaste::default()
        },
        "Nostalgic" => AutoTaste {
            white_mired: 9.0,
            band_ev: 0.04,
            highlight_bias: 1,
            shadow_bias: 1,
            ..AutoTaste::default()
        },
        "Food" => AutoTaste {
            white_mired: 5.0,
            band_ev: 0.05,
            highlight_bias: 1,
            shadow_bias: 1,
            ..AutoTaste::default()
        },
        _ => match genre {
            PhotoGenre::Concert => AutoTaste {
                band_ev: -0.06,
                highlight_bias: 1,
                shadow_bias: -1,
                ..AutoTaste::default()
            },
            PhotoGenre::Wedding => AutoTaste {
                white_mired: 4.0,
                band_ev: 0.08,
                highlight_bias: 2,
                shadow_bias: 1,
                ..AutoTaste::default()
            },
            PhotoGenre::Event => AutoTaste {
                highlight_bias: 1,
                shadow_bias: 1,
                ..AutoTaste::default()
            },
            PhotoGenre::Landscape => AutoTaste {
                white_mired: 2.0,
                highlight_bias: 2,
                shadow_bias: 1,
                ..AutoTaste::default()
            },
            PhotoGenre::Portrait => AutoTaste {
                white_mired: 5.0,
                band_ev: 0.06,
                highlight_bias: 1,
                shadow_bias: 1,
                ..AutoTaste::default()
            },
            PhotoGenre::Street => AutoTaste {
                band_ev: -0.04,
                highlight_bias: 1,
                shadow_bias: -1,
                ..AutoTaste::default()
            },
            _ => AutoTaste::default(),
        },
    }
}

#[cfg(test)]
#[path = "../pipeline_tests.rs"]
mod tests;
