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

// SPDX-License-Identifier: AGPL-3.0-only

use redlnx_common::resource_budget::{Part, ram};
use redlnx_engine::face_parts::FaceParseCache;

use redlnx_ml::{CullFaceDetector, FaceParser, KeyedModelLoadCache, ModelLoadStatus};
use std::{path::PathBuf, sync::OnceLock};

pub(super) static PARSER: OnceLock<KeyedModelLoadCache<(PathBuf, String), FaceParser>> =
    OnceLock::new();
/// The class maps of the last frame parsed: one parse per face, not per part.
pub(super) static PARSED_FACES: std::sync::Mutex<Option<FaceParseCache>> =
    std::sync::Mutex::new(None);
static DETECTOR: OnceLock<KeyedModelLoadCache<PathBuf, CullFaceDetector>> = OnceLock::new();

pub(crate) fn feature_model_status(asset_id: &str) -> ModelLoadStatus {
    if asset_id != "face-parts-resnet18" {
        return ModelLoadStatus::NotStarted;
    }
    let Some(path) = redlnx_app::runtime_setup::resolve_face_parser_model_path() else {
        return ModelLoadStatus::NotStarted;
    };
    let key = (
        path,
        redlnx_ml::requested_device().trim().to_ascii_lowercase(),
    );
    PARSER
        .get()
        .map_or(ModelLoadStatus::NotStarted, |cache| cache.status_for(&key))
}

pub(super) fn face_parts_cache<K: Eq, T>() -> KeyedModelLoadCache<K, T> {
    KeyedModelLoadCache::in_family(
        super::super::mask_producer::MaskModelFamily::FaceParts.name(),
        None,
    )
}

/// Loaded ahead of the parser by every face-part path: the parser's
/// TensorRT-RTX graph is chosen only once its engine exists.
pub(super) fn detector() -> Result<redlnx_ml::CachedModel<CullFaceDetector>, String> {
    redlnx_app::engine_compile::compile_for_mask(
        redlnx_app::engine_compile::MaskEngines::Faces,
        || false,
    );
    let path = redlnx_app::runtime_setup::resolve_cull_face_detector_model_path()
        .ok_or("face detector model is missing; install the face-parts models in Settings")?;
    DETECTOR
        .get_or_init(face_parts_cache)
        .get_or_load(path.clone(), || {
            let bytes = super::super::mask_producer::face_detector_load_bytes(&path)?;
            let _memory = ram(Part::Onnx).acquire(bytes, || false);
            CullFaceDetector::load_for_masks(&path).map_err(|error| error.to_string())
        })
}
