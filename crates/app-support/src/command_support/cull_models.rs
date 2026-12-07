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

//! Lazy loading of the cull-analysis ONNX models.
//!
//! Loads the cached face detector and eye-state model, each with the
//! fingerprint that stamps the evidence it produces and a status line.

use redlnx_engine::cull::{CullModelIds, CullModels};
use redlnx_ml::{CullEyeStateModel, CullFaceDetector, ModelLoadCache};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::runtime_setup::{resolve_cull_eye_model_path, resolve_cull_face_detector_model_path};

static CULL_FACE_DETECTOR_CACHE: OnceLock<ModelLoadCache<CullFaceDetector>> = OnceLock::new();
static CULL_EYE_MODEL_CACHE: OnceLock<ModelLoadCache<CullEyeStateModel>> = OnceLock::new();

/// A cull model with the fingerprint of its file, which stamps the evidence
/// it produces.
pub struct Fingerprinted<T> {
    pub model: Arc<T>,
    pub fingerprint: String,
}

/// The face detector and the eye-state model of one analysis, each `None`
/// when missing, unloadable or unreadable, with a status line for the UI.
pub struct CullFaceModels {
    pub detector: Option<Fingerprinted<CullFaceDetector>>,
    pub eye: Option<Fingerprinted<CullEyeStateModel>>,
    pub status: String,
}

impl CullFaceModels {
    pub fn load() -> Self {
        let (detector, detector_status) = fingerprinted(
            load_cull_face_detector(),
            resolve_cull_face_detector_model_path(),
        );
        let (eye, eye_status) = fingerprinted(load_cull_eye_model(), resolve_cull_eye_model_path());
        let detector_label = match detector.as_ref() {
            Some(loaded) => format!("{} detector {detector_status}", loaded.model.architecture()),
            None => format!("detector {detector_status}"),
        };
        Self {
            detector,
            eye,
            status: format!("{detector_label}; eyes {eye_status}"),
        }
    }

    pub fn ids(&self) -> CullModelIds {
        CullModelIds {
            face: self
                .detector
                .as_ref()
                .map(|loaded| loaded.fingerprint.clone()),
            // Eye state is measured on detected faces only.
            eye: self
                .detector
                .as_ref()
                .and(self.eye.as_ref())
                .map(|loaded| loaded.fingerprint.clone()),
        }
    }

    pub fn detector(&self) -> Option<&CullFaceDetector> {
        self.detector.as_ref().map(|loaded| loaded.model.as_ref())
    }

    pub fn eye(&self) -> Option<&CullEyeStateModel> {
        self.eye.as_ref().map(|loaded| loaded.model.as_ref())
    }

    pub fn models(&self) -> CullModels<'_> {
        CullModels {
            detector: self.detector(),
            eye: self.eye(),
        }
    }
}

fn fingerprinted<T>(
    (model, status): (Option<Arc<T>>, String),
    path: Option<PathBuf>,
) -> (Option<Fingerprinted<T>>, String) {
    let Some(model) = model else {
        return (None, status);
    };
    let fingerprint = path
        .ok_or_else(|| "model not found".to_string())
        .and_then(|path| {
            redlnx_core::content_identity::fingerprint_file_tagged(&path)
                .map_err(|error| error.to_string())
        });
    match fingerprint {
        Ok(fingerprint) => (Some(Fingerprinted { model, fingerprint }), status),
        Err(error) => (None, format!("fingerprint failed: {error}")),
    }
}

fn load_cull_eye_model() -> (Option<Arc<CullEyeStateModel>>, String) {
    let Some(path) = resolve_cull_eye_model_path() else {
        return (None, "model not found".to_string());
    };
    match CULL_EYE_MODEL_CACHE
        .get_or_init(ModelLoadCache::new)
        .get_or_load(|| CullEyeStateModel::load(&path).map_err(|error| error.to_string()))
    {
        Ok(loaded) => {
            let provider = loaded.model.execution_provider().to_string();
            if !loaded.cached {
                tracing::info!(
                    "cull eye-state model loaded provider={} model='{}'",
                    provider,
                    path.display()
                );
            }
            (Some(loaded.model), provider)
        }
        Err(error) => {
            tracing::warn!(
                "cull eye-state model unavailable model='{}' error='{}'",
                path.display(),
                error
            );
            (None, format!("load failed: {error}"))
        }
    }
}

pub fn load_cull_face_detector() -> (Option<Arc<CullFaceDetector>>, String) {
    let Some(path) = resolve_cull_face_detector_model_path() else {
        return (None, "model not found".to_string());
    };
    match CULL_FACE_DETECTOR_CACHE
        .get_or_init(ModelLoadCache::new)
        .get_or_load(|| CullFaceDetector::load(&path).map_err(|error| error.to_string()))
    {
        Ok(loaded) => {
            let provider = loaded.model.execution_provider().to_string();
            if !loaded.cached {
                let (input_width, input_height) = loaded.model.input_dimensions();
                tracing::info!(
                    "cull face detector loaded architecture={} provider={} input={}x{} model='{}'",
                    loaded.model.architecture(),
                    provider,
                    input_width,
                    input_height,
                    path.display()
                );
            }
            (Some(loaded.model), provider)
        }
        Err(error) => {
            tracing::warn!(
                "cull face detector unavailable model='{}' error='{}'",
                path.display(),
                error
            );
            (None, format!("load failed: {error}"))
        }
    }
}
