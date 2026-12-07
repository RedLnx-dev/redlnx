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

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use image::DynamicImage;
use redlnx_engine::auto_crop::{
    AUTO_CROP_ALGORITHM_VERSION, AutoCropSuggestion, FaceRegion, estimate_horizon_y, suggest_crops,
};
use redlnx_ml::{
    BirefnetSegmenter, CachedModel, CullFaceDetector, KeyedModelLoadCache, ModelLoadCache,
};

use crate::runtime_setup::{resolve_birefnet_model_path, resolve_cull_face_detector_model_path};

static BIREFNET_CACHE: OnceLock<KeyedModelLoadCache<std::path::PathBuf, BirefnetSegmenter>> =
    OnceLock::new();
static FACE_CACHE: OnceLock<ModelLoadCache<CullFaceDetector>> = OnceLock::new();

/// Reclaim family of the subject segmenters, kept together under memory pressure.
pub const SUBJECT_MODEL_FAMILY: &str = "subject";

/// Process-wide BiRefNet cache shared by auto-crop and semantic masks.
/// Keeping this in the library crate prevents the two app surfaces from
/// constructing duplicate multi-gigabyte ONNX sessions for the same model.
pub fn load_birefnet_segmenter_with_cpu_threads(
    model_path: std::path::PathBuf,
    cpu_intra_threads: usize,
) -> Result<CachedModel<BirefnetSegmenter>, String> {
    BIREFNET_CACHE
        .get_or_init(|| KeyedModelLoadCache::in_family(SUBJECT_MODEL_FAMILY, None))
        .get_or_load(model_path.clone(), || {
            BirefnetSegmenter::load_with_cpu_threads(&model_path, cpu_intra_threads)
                .map_err(|error| error.to_string())
        })
}

pub fn release_idle_subject_model() {
    if let Some(cache) = BIREFNET_CACHE.get() {
        cache.clear_if_idle();
    }
}

pub fn subject_model_is_loaded_for(model_path: &Path) -> bool {
    BIREFNET_CACHE
        .get()
        .is_some_and(|cache| cache.is_loaded_for(&model_path.to_path_buf()))
}

pub fn subject_model_status_for(model_path: &Path) -> redlnx_ml::ModelLoadStatus {
    BIREFNET_CACHE
        .get()
        .map_or(redlnx_ml::ModelLoadStatus::NotStarted, |cache| {
            cache.status_for(&model_path.to_path_buf())
        })
}

/// Long side of the frame auto-crop analyses.
const INPUT_LONG_SIDE: u32 = 1440;

pub struct AutoCropModels {
    segmenter: Arc<BirefnetSegmenter>,
    face_detector: Option<Arc<CullFaceDetector>>,
    pub execution_provider: String,
    pub model_hash: String,
    /// The ONNX memory the segmenter and one frame's inference take.
    _memory: Option<redlnx_common::resource_budget::Permit>,
}

impl AutoCropModels {
    pub fn load() -> Result<Self, String> {
        Self::load_with_cpu_threads(redlnx_ml::physical_cpu_threads())
    }

    pub fn load_with_cpu_threads(cpu_intra_threads: usize) -> Result<Self, String> {
        let model_path = resolve_birefnet_model_path().ok_or_else(|| {
            "BiRefNet model is unavailable; install the runtime models".to_string()
        })?;
        let weights = if subject_model_is_loaded_for(&model_path) {
            0
        } else {
            std::fs::metadata(&model_path)
                .map_err(|error| format!("BiRefNet model size: {error}"))?
                .len()
        };
        let frame = u64::from(INPUT_LONG_SIDE).pow(2) * 32;
        // Where the GPU shares the host's memory, this part is also the one
        // each BiRefNet Run waits in for its device peak, weights included.
        // Held across those Runs, this permit would count the weights twice
        // and, where the part is smaller than the permit plus that peak (under
        // 36 GB of RAM at the default share), leave the Run waiting forever.
        let unified = cfg!(target_os = "macos") && redlnx_common::resource_budget::unified();
        let memory = if unified {
            None
        } else {
            redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Onnx)
                .acquire(weights.saturating_add(frame), || false)
        };
        let loaded =
            load_birefnet_segmenter_with_cpu_threads(model_path.clone(), cpu_intra_threads)?;
        let execution_provider = loaded.model.execution_provider().to_string();
        if !loaded.cached {
            tracing::info!(
                target: "redlnx_app::auto_crop",
                provider = %execution_provider,
                model = %model_path.display(),
                "auto-crop BiRefNet loaded"
            );
        }
        if execution_provider == "CPU" {
            tracing::warn!(
                target: "redlnx_app::auto_crop",
                "auto-crop BiRefNet is running on CPU"
            );
        }
        let model_hash = model_provenance(&model_path)?;
        let face_detector = load_face_detector();
        Ok(Self {
            segmenter: loaded.model,
            face_detector,
            execution_provider,
            model_hash,
            _memory: memory,
        })
    }

    /// The crops of `image`, the decode of the photo at `path`: framed on
    /// the people index's faces when it scanned the photo, else on the
    /// detector's.
    pub fn suggest(&self, image: &DynamicImage, path: &Path) -> Result<AutoCropSuggestion, String> {
        let rgb = image.to_rgb8();
        let foreground = self
            .segmenter
            .predict_foreground(rgb.as_raw(), rgb.width(), rgb.height())
            .map_err(|error| format!("BiRefNet auto-crop inference failed: {error}"))?;
        let detections =
            match redlnx_engine::stored_faces::for_frame(path, image.width(), image.height()) {
                Some(stored) => stored.detections(),
                None => match &self.face_detector {
                    Some(detector) => detector
                        .detect(image)
                        .map_err(|error| format!("auto-crop face detection failed: {error}"))?,
                    None => Vec::new(),
                },
            };
        let faces: Vec<FaceRegion> = detections
            .into_iter()
            .map(|face| FaceRegion {
                bbox: face.bbox,
                confidence: face.score,
            })
            .collect();
        suggest_crops(
            image.width(),
            image.height(),
            foreground.width,
            foreground.height,
            &foreground.weights,
            &faces,
            estimate_horizon_y(image),
        )
    }
}

fn load_face_detector() -> Option<Arc<CullFaceDetector>> {
    let path = resolve_cull_face_detector_model_path()?;
    match FACE_CACHE
        .get_or_init(ModelLoadCache::new)
        .get_or_load(|| CullFaceDetector::load(&path).map_err(|error| error.to_string()))
    {
        Ok(loaded) => {
            if !loaded.cached {
                tracing::info!(
                    target: "redlnx_app::auto_crop",
                    provider = %loaded.model.execution_provider(),
                    model = %path.display(),
                    "auto-crop face detector loaded"
                );
            }
            Some(loaded.model)
        }
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::auto_crop",
                %error,
                "auto-crop face detector unavailable; subject-only scoring remains active"
            );
            None
        }
    }
}

/// The model file is about 490 MB: it is hashed again only when its path, size
/// or modification time changes.
fn model_provenance(path: &Path) -> Result<String, String> {
    type FileIdentity = (PathBuf, u64, Option<SystemTime>);
    static PROVENANCE: Mutex<Option<(FileIdentity, String)>> = Mutex::new(None);
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("BiRefNet model hash failed: {error}"))?;
    let identity = (path.to_path_buf(), metadata.len(), metadata.modified().ok());
    if let Some((known, provenance)) =
        &*PROVENANCE.lock().unwrap_or_else(|error| error.into_inner())
        && *known == identity
    {
        return Ok(provenance.clone());
    }
    let hash = redlnx_core::content_identity::fingerprint_file_tagged(path)
        .map_err(|error| format!("BiRefNet model hash failed: {error}"))?;
    let provenance = format!("{AUTO_CROP_ALGORITHM_VERSION}:{hash}");
    *PROVENANCE.lock().unwrap_or_else(|error| error.into_inner()) =
        Some((identity, provenance.clone()));
    Ok(provenance)
}

pub fn decode_auto_crop_input(path: &Path) -> Result<DynamicImage, String> {
    redlnx_core::RawProcessor::with_max_dimension(INPUT_LONG_SIDE)
        .load_raw_oriented(path)
        .map_err(|error| format!("auto-crop preview decode failed: {error}"))
}
