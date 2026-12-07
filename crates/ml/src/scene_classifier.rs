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

//! Multi-axis scene classifier; a flat 20-class model is a load error.

use crate::cpu_session::load_cpu_session_pooled;
use crate::model_cache::{CachedModel, KeyedModelLoadCache};
use crate::runtime::{InferenceSession, load_session_with_cpu_pool};
use crate::scene_labels::scene_label_for_type;
use crate::scene_multiaxis::{self, MultiAxisClassification, MultiAxisSpec};
use image::DynamicImage;
use redlnx_common::{ExifMetadata, PhotoStyleError, Result, SceneAttribute, SceneType};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const CONFIDENCE_THRESHOLD: f32 = 0.42;
const CONFIDENCE_MARGIN_THRESHOLD: f32 = 0.07;
const DEFAULT_GPU_SESSION_COUNT: usize = 1;
const MONOCHROME_CHANNEL_STD_THRESHOLD: f32 = 2.5;
const PANORAMA_ASPECT_RATIO_THRESHOLD: f32 = 2.3;
const AERIAL_GPS_ALTITUDE_THRESHOLD_METERS: f64 = 50.0;

#[derive(Debug, Clone)]
pub struct SceneClassification {
    pub scene: SceneType,
    pub attributes: Vec<SceneAttribute>,
    pub confidence: f32,
    pub scores: Vec<(SceneType, f32)>,
}

pub struct SceneClassifier {
    sessions: Vec<Mutex<InferenceSession>>,
    model_path: PathBuf,
    /// The multi-axis contract (`redlnx.model_kind = "multi_axis_scene"`);
    /// any other model fails to load.
    multiaxis: MultiAxisSpec,
}

impl SceneClassifier {
    pub fn load(model_path: &Path) -> Result<Self> {
        Self::load_with(
            model_path,
            None,
            load_session_with_cpu_pool::<InferenceSession>,
        )
    }

    /// Load with GPU-preferred fallback and an explicit session count, so a
    /// one-session caller (cull) does not warm N sessions.
    pub fn load_preferred(model_path: &Path, session_count: usize) -> Result<Self> {
        Self::load_with(
            model_path,
            Some(session_count),
            load_session_with_cpu_pool::<InferenceSession>,
        )
    }

    pub fn load_cpu(model_path: &Path, session_count: usize) -> Result<Self> {
        Self::load_with(model_path, Some(session_count), load_cpu_session_pooled)
    }

    pub fn load_preferred_cached(
        model_path: &Path,
    ) -> std::result::Result<CachedModel<Self>, String> {
        Self::load_preferred_cached_with_sessions(model_path, 1)
    }

    /// Alias of [`Self::load_preferred_cached`] (same cache) named for the
    /// alter-ego call sites; every loader enforces the multi-axis contract.
    pub fn load_preferred_cached_multiaxis(
        model_path: &Path,
    ) -> std::result::Result<CachedModel<Self>, String> {
        Self::load_preferred_cached(model_path)
    }

    /// Alias of [`Self::load_preferred_cached_with_sessions`] for the alter-ego
    /// deep pass, which holds one session per worker (up to the provider cap)
    /// rather than serialising rayon workers on one `Mutex<Session>`.
    pub fn load_preferred_cached_multiaxis_with_sessions(
        model_path: &Path,
        session_count: usize,
    ) -> std::result::Result<CachedModel<Self>, String> {
        Self::load_preferred_cached_with_sessions(model_path, session_count)
    }

    pub fn load_preferred_cached_with_sessions(
        model_path: &Path,
        session_count: usize,
    ) -> std::result::Result<CachedModel<Self>, String> {
        type PreferredCacheKey = (PathBuf, usize, Vec<String>);
        static CACHE: OnceLock<KeyedModelLoadCache<PreferredCacheKey, SceneClassifier>> =
            OnceLock::new();
        let model_path = model_path.to_path_buf();
        let session_count = session_count.max(1);
        let chain = crate::runtime::provider_fallback_chain();
        // Keyed by the count the load keeps when the first provider answers:
        // on an accelerated provider a one-session caller and an N-worker run
        // share one entry instead of replacing each other.
        let kept_sessions = chain.first().map_or(session_count, |provider| {
            scene_classifier_session_count_for_provider(provider, session_count)
        });
        let key = (model_path.clone(), kept_sessions, chain);
        let cache = CACHE.get_or_init(KeyedModelLoadCache::new);

        cache.get_or_load(key, || {
            Self::load_preferred(&model_path, session_count).map_err(|error| error.to_string())
        })
    }

    fn load_with(
        model_path: &Path,
        session_count: Option<usize>,
        load_session: fn(&Path, &'static str, usize) -> Result<(InferenceSession, String)>,
    ) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Scene classifier model not found: {}",
                model_path.display()
            )));
        }

        let cpu_count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8);

        let session_count = session_count
            .unwrap_or_else(|| cpu_count.clamp(4, 16))
            .max(1);
        let mut sessions = Vec::with_capacity(session_count);
        let mut execution_provider = None;
        let mut effective_session_count = session_count;

        for _ in 0..session_count {
            // The requested count, not the provider-adjusted one: the CPU
            // budget of the first session has to be decided before the first
            // load tells us which provider answered.
            let (session, provider) = load_session(model_path, "scene_classifier", session_count)?;
            if execution_provider.is_none() {
                effective_session_count =
                    scene_classifier_session_count_for_provider(&provider, session_count);
                if effective_session_count < session_count {
                    tracing::info!(
                        provider = provider.as_str(),
                        requested_sessions = session_count,
                        effective_sessions = effective_session_count,
                        "scene classifier session count adjusted for provider"
                    );
                }
                execution_provider = Some(provider);
            }

            sessions.push(Mutex::new(session));
            if sessions.len() >= effective_session_count {
                break;
            }
        }

        // A flat model is an error here, with no fallback; broken multi-axis
        // metadata fails in `parse_spec_from_session`.
        let multiaxis = {
            let session = sessions
                .first()
                .ok_or_else(|| {
                    PhotoStyleError::Inference("scene model loaded zero sessions".to_string())
                })?
                .lock()
                .map_err(|error| {
                    PhotoStyleError::Inference(format!(
                        "Failed to lock session for metadata read: {error}"
                    ))
                })?;
            scene_multiaxis::parse_spec_from_session(session.session()?, model_path)?
        };
        let Some(multiaxis) = multiaxis else {
            return Err(PhotoStyleError::Inference(
                require_multiaxis(false, model_path).unwrap_err(),
            ));
        };
        tracing::info!(
            axes = multiaxis.axes.len(),
            image_size = multiaxis.image_size,
            "scene model is multi-axis; using decoder + axes->SceneType projection"
        );

        Ok(Self {
            sessions,
            model_path: model_path.to_path_buf(),
            multiaxis,
        })
    }

    pub fn classify(&self, img: &DynamicImage) -> Result<SceneClassification> {
        self.classify_with_attributes(img, detect_meta_attributes(img, &ExifMetadata::default()))
    }

    pub fn classify_with_attributes(
        &self,
        img: &DynamicImage,
        attributes: Vec<SceneAttribute>,
    ) -> Result<SceneClassification> {
        Ok(self.classify_with_axes_and_attributes(img, attributes)?.0)
    }

    /// [`Self::classify`] plus the per-axis result of the same forward pass,
    /// for the Scene Inspector.
    pub fn classify_with_axes(
        &self,
        img: &DynamicImage,
    ) -> Result<(SceneClassification, Option<MultiAxisClassification>)> {
        self.classify_with_axes_and_attributes(
            img,
            detect_meta_attributes(img, &ExifMetadata::default()),
        )
    }

    /// [`Self::classify_with_attributes`] plus the per-axis result of the same
    /// forward pass.
    pub fn classify_with_axes_and_attributes(
        &self,
        img: &DynamicImage,
        mut attributes: Vec<SceneAttribute>,
    ) -> Result<(SceneClassification, Option<MultiAxisClassification>)> {
        let session_idx = current_thread_index() % self.sessions.len();

        // Decode every head once; the projection feeds the legacy
        // SceneClassification, the full decode the inspectors.
        let decoded = {
            let mut session = self.sessions[session_idx].lock().map_err(|e| {
                PhotoStyleError::Inference(format!("Failed to lock session: {}", e))
            })?;
            scene_multiaxis::decode(&self.multiaxis, &mut session, img)?
        };
        let (scene, confidence, scores) = scene_multiaxis::project(&decoded);
        add_aerial_fallback_attribute(&mut attributes, img, scene, confidence);
        Ok((
            SceneClassification {
                scene,
                attributes,
                confidence,
                scores,
            },
            Some(decoded),
        ))
    }

    pub fn classify_batch_with_axes_and_attributes(
        &self,
        images: &[&DynamicImage],
        mut attributes: Vec<Vec<SceneAttribute>>,
    ) -> Result<Vec<(SceneClassification, Option<MultiAxisClassification>)>> {
        if images.len() != attributes.len() {
            return Err(PhotoStyleError::Inference(format!(
                "scene batch image/attribute length mismatch: {} != {}",
                images.len(),
                attributes.len()
            )));
        }
        if images.is_empty() {
            return Ok(Vec::new());
        }
        let session_idx = current_thread_index() % self.sessions.len();
        let decoded = {
            let mut session = self.sessions[session_idx].lock().map_err(|error| {
                PhotoStyleError::Inference(format!("Failed to lock batched scene session: {error}"))
            })?;
            scene_multiaxis::decode_batch(&self.multiaxis, &mut session, images)?
        };
        decoded
            .into_iter()
            .zip(images.iter().copied())
            .zip(attributes.iter_mut())
            .map(|((decoded, image), attributes)| {
                let (scene, confidence, scores) = scene_multiaxis::project(&decoded);
                add_aerial_fallback_attribute(attributes, image, scene, confidence);
                Ok((
                    SceneClassification {
                        scene,
                        attributes: std::mem::take(attributes),
                        confidence,
                        scores,
                    },
                    Some(decoded),
                ))
            })
            .collect()
    }

    pub fn is_confident(classification: &SceneClassification) -> bool {
        let runner_up = classification
            .scores
            .get(1)
            .map(|(_, score)| *score)
            .unwrap_or(0.0);
        classification.confidence >= CONFIDENCE_THRESHOLD
            && (classification.confidence - runner_up) >= CONFIDENCE_MARGIN_THRESHOLD
    }

    /// Always `true`: only a multi-axis model loads. Kept for the diagnostic
    /// banners.
    pub fn is_multiaxis(&self) -> bool {
        true
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn execution_provider(&self) -> String {
        crate::inference_session::pool_provider(self.sessions.iter())
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Multi-axis axis names in decode order. Read-only, for diagnostics.
    pub fn axis_names(&self) -> Vec<String> {
        self.multiaxis
            .axes
            .iter()
            .map(|axis| axis.name.clone())
            .collect()
    }

    /// Active logit-adjustment τ. Read-only diagnostic.
    pub fn logit_adjust_tau(&self) -> Option<f32> {
        Some(self.multiaxis.logit_adjust_tau)
    }

    /// Best-effort read of custom metadata keys from the live session, for
    /// diagnostics that name the loaded model. Missing or unreadable: `None`.
    pub fn metadata_values(&self, keys: &[&str]) -> Vec<(String, Option<String>)> {
        let fallback = || keys.iter().map(|k| (k.to_string(), None)).collect();
        let Some(session) = self.sessions.first() else {
            return fallback();
        };
        let guard = session.lock().unwrap_or_else(|error| error.into_inner());
        match guard.session().and_then(|session| {
            session
                .metadata()
                .map_err(|error| PhotoStyleError::Inference(error.to_string()))
        }) {
            Ok(meta) => keys
                .iter()
                .map(|k| (k.to_string(), meta.custom(k)))
                .collect(),
            Err(_) => fallback(),
        }
    }
}

/// The multi-axis load requirement, testable without an ONNX fixture. A flat
/// model gets an `Err` naming the path, the env override and the missing
/// `model_kind`.
fn require_multiaxis(is_multiaxis: bool, model_path: &Path) -> std::result::Result<(), String> {
    if is_multiaxis {
        return Ok(());
    }
    Err(format!(
        "scene model at '{}' must be the multi-axis golden (missing `redlnx.model_kind = \"{}\"` \
         metadata); flat 20-class scene models are retired — there is no fallback. Reinstall the \
         build to restore the bundled multi-axis scene_classifier.onnx, or point \
         REDLNX_SCENE_MODEL_PATH at it.",
        model_path.display(),
        scene_multiaxis::MULTI_AXIS_MODEL_KIND,
    ))
}

pub fn legacy_scene_scores(scores: &[(SceneType, f32)]) -> Vec<(String, f32)> {
    scores
        .iter()
        .map(|(scene, score)| (scene_label_for_type(*scene).to_string(), *score))
        .collect()
}

pub fn detect_meta_attributes(img: &DynamicImage, exif: &ExifMetadata) -> Vec<SceneAttribute> {
    detect_meta_attributes_impl(img, exif, None)
}

pub fn detect_meta_attributes_with_path(
    img: &DynamicImage,
    exif: &ExifMetadata,
    image_path: &Path,
) -> Vec<SceneAttribute> {
    detect_meta_attributes_impl(img, exif, Some(image_path))
}

fn detect_meta_attributes_impl(
    img: &DynamicImage,
    exif: &ExifMetadata,
    image_path: Option<&Path>,
) -> Vec<SceneAttribute> {
    let mut attributes = Vec::new();

    if is_monochrome_pixel_level(img) {
        push_attribute(&mut attributes, SceneAttribute::Monochrome);
    }

    let aspect_ratio = image_aspect_ratio(img);
    if aspect_ratio > PANORAMA_ASPECT_RATIO_THRESHOLD {
        push_attribute(&mut attributes, SceneAttribute::Panorama);
    }

    if has_hdr_metadata(exif)
        || image_path
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(|name| name.to_ascii_lowercase().contains("_hdr"))
            .unwrap_or(false)
    {
        push_attribute(&mut attributes, SceneAttribute::HDR);
    }

    if exif
        .focal_length
        .is_some_and(|focal| focal > 0.0 && focal < 60.0)
        && raw_tag_bool(exif, &["macromode", "macro mode"])
    {
        push_attribute(&mut attributes, SceneAttribute::Macro);
    }

    if gps_altitude_meters(exif)
        .is_some_and(|altitude| altitude > AERIAL_GPS_ALTITUDE_THRESHOLD_METERS)
    {
        push_attribute(&mut attributes, SceneAttribute::Aerial);
    }

    attributes
}

fn add_aerial_fallback_attribute(
    attributes: &mut Vec<SceneAttribute>,
    img: &DynamicImage,
    scene: SceneType,
    confidence: f32,
) {
    if image_aspect_ratio(img) > PANORAMA_ASPECT_RATIO_THRESHOLD
        && confidence >= CONFIDENCE_THRESHOLD
        && matches!(scene, SceneType::Landscape | SceneType::Desert)
    {
        push_attribute(attributes, SceneAttribute::Aerial);
    }
}

fn push_attribute(attributes: &mut Vec<SceneAttribute>, attribute: SceneAttribute) {
    if !attributes.contains(&attribute) {
        attributes.push(attribute);
    }
}

fn image_aspect_ratio(img: &DynamicImage) -> f32 {
    let height = img.height().max(1) as f32;
    img.width() as f32 / height
}

fn is_monochrome_pixel_level(img: &DynamicImage) -> bool {
    let rgb = img.thumbnail(256, 256).to_rgb8();
    let mut rg = Vec::with_capacity((rgb.width() as usize).saturating_mul(rgb.height() as usize));
    let mut gb = Vec::with_capacity(rg.capacity());

    for pixel in rgb.pixels() {
        rg.push(pixel[0] as f32 - pixel[1] as f32);
        gb.push(pixel[1] as f32 - pixel[2] as f32);
    }

    channel_std(&rg) < MONOCHROME_CHANNEL_STD_THRESHOLD
        && channel_std(&gb) < MONOCHROME_CHANNEL_STD_THRESHOLD
}

fn channel_std(values: &[f32]) -> f32 {
    if values.is_empty() {
        return f32::MAX;
    }
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let variance = values
        .iter()
        .map(|value| {
            let delta = value - mean;
            delta * delta
        })
        .sum::<f32>()
        / values.len() as f32;
    variance.sqrt()
}

fn has_hdr_metadata(exif: &ExifMetadata) -> bool {
    exif.raw_tags.iter().any(|(key, value)| {
        key.to_ascii_lowercase().contains("hdrimagetype") && !value.trim().is_empty()
    })
}

fn raw_tag_bool(exif: &ExifMetadata, key_fragments: &[&str]) -> bool {
    exif.raw_tags.iter().any(|(key, value)| {
        let key = key.to_ascii_lowercase();
        if !key_fragments.iter().any(|fragment| key.contains(fragment)) {
            return false;
        }
        let value = value.trim().to_ascii_lowercase();
        matches!(value.as_str(), "1" | "true" | "yes" | "on" | "macro")
            || value.contains("enabled")
            || value.contains("macro")
    })
}

fn gps_altitude_meters(exif: &ExifMetadata) -> Option<f64> {
    exif.gps_altitude_meters.or_else(|| {
        exif.raw_tags.iter().find_map(|(key, value)| {
            let key = key.to_ascii_lowercase();
            if key.contains("gpsaltitude") || key.contains("gps altitude") {
                parse_first_number_f64(value)
            } else {
                None
            }
        })
    })
}

fn parse_first_number_f64(value: &str) -> Option<f64> {
    let mut token = String::new();
    let mut started = false;
    for ch in value.chars() {
        if ch.is_ascii_digit() || ch == '.' || (!started && ch == '-') {
            token.push(ch);
            started = true;
        } else if started {
            break;
        }
    }
    token.parse().ok()
}

fn scene_classifier_session_count_for_provider(provider: &str, requested: usize) -> usize {
    if !provider.eq_ignore_ascii_case("CPU") {
        // One device serialises kernels: extra sessions of this ~81 MB model
        // buy no throughput and cost ~150 ms warm-up and memory each.
        return DEFAULT_GPU_SESSION_COUNT.clamp(1, requested.max(1));
    }

    // On the CPU each session is an independent copy, so N sessions unblock
    // the per-session `Mutex` at the cost of RAM only: follow the caller.
    requested.max(1)
}

/// Stable per-worker index for round-robin session selection.
fn current_thread_index() -> usize {
    thread_local! {
        static IDX: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
    }
    let idx = IDX.get();
    if idx == usize::MAX {
        let new_idx = THREAD_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        IDX.set(new_idx);
        new_idx
    } else {
        idx
    }
}

use std::sync::atomic::AtomicUsize;
static THREAD_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
#[path = "scene_classifier_tests.rs"]
mod tests;
