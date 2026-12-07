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

//! Faces on the feature image, measured for the light the photographer
//! exposes a portrait for.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use image::DynamicImage;
use redlnx_common::ImageFeatures;
use redlnx_ml::{CullFaceDetector, ModelLoadCache};

const FACE_DETECTOR_MODEL: &str = "models/face_detection_yunet_n_2024.onnx";

static DETECTOR: OnceLock<ModelLoadCache<CullFaceDetector>> = OnceLock::new();
static LOAD_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);

fn cache() -> &'static ModelLoadCache<CullFaceDetector> {
    DETECTOR.get_or_init(ModelLoadCache::new)
}

fn detector() -> Option<Arc<CullFaceDetector>> {
    let path = crate::pipeline::resolve_model_path(Path::new(FACE_DETECTOR_MODEL));
    // Apple unified memory: the provider returns its device memory only with
    // its last session, so the detector the Develop keeps runs on the CPU.
    let load = if cfg!(target_os = "macos") && redlnx_common::resource_budget::unified() {
        CullFaceDetector::load
    } else {
        CullFaceDetector::load_for_masks
    };
    match cache().get_or_load(|| load(&path).map_err(|error| error.to_string())) {
        Ok(loaded) => {
            if !loaded.cached {
                tracing::info!(
                    provider = %loaded.model.execution_provider(),
                    model = %path.display(),
                    "feature face detector loaded"
                );
            }
            Some(loaded.model)
        }
        Err(error) => {
            if !LOAD_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    model = %path.display(),
                    %error,
                    "feature face detector unavailable; face light stays unset"
                );
            }
            None
        }
    }
}

/// Whether the detector is loaded: a caller preparing it ahead of its use
/// skips the work then.
pub fn detector_resident() -> bool {
    DETECTOR.get().is_some_and(ModelLoadCache::is_loaded)
}

/// Keep the detector through the idle and memory-pressure releases, or let
/// it go once no caller holds it: the Develop keeps it from its first open
/// until the app exits, so each photo's Auto finds it loaded.
pub fn keep_detector(kept: bool) {
    cache().keep_resident(kept);
    if !kept {
        cache().clear_if_idle();
    }
}

/// Load the detector and run it once on a blank frame of its input size,
/// ahead of its first use: the provider's first Run sets up its kernels, so
/// the Develop's Auto finds it ready. `false` when it cannot load or run.
pub fn prepare_detector() -> bool {
    let Some(detector) = detector() else {
        return false;
    };
    let (width, height) = detector.input_dimensions();
    detector
        .detect(&DynamicImage::new_rgb8(width as u32, height as u32))
        .is_ok()
}

/// Normalized `[x, y, width, height]` boxes of the faces on `image`; `None`
/// when the detector cannot load or run.
pub fn detect_face_boxes(image: &DynamicImage) -> Option<Vec<[f32; 4]>> {
    match detector()?.detect(image) {
        Ok(detections) => Some(detections.iter().map(|face| face.bbox).collect()),
        Err(error) => {
            tracing::debug!(%error, "face detection failed");
            None
        }
    }
}

/// Detect the faces on `image`, the one the features were extracted from, and
/// record their light in `features.faces`. Left `None` when the detector
/// cannot load or run.
pub fn record_face_light(image: &DynamicImage, features: &mut ImageFeatures) {
    if let Some(boxes) = detect_face_boxes(image) {
        features.faces = Some(redlnx_core::raw_processor::measure_face_light(
            image, &boxes,
        ));
    }
}
