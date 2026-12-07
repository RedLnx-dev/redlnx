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

//! The people index's models: YOLOv8n-face and a recognizer, ArcFace R50
//! where installed, else the bundled SFace. Each is cached like the other
//! ONNX models, so it goes when the app rests or a waiter needs its memory,
//! and is named by the identity of its file: the scans and vectors it writes
//! carry that name.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use redlnx_ml::{FaceIndexDetector, FaceRecognizer, KeyedModelLoadCache, RecognizerKind};

use crate::runtime_setup::{resolve_face_index_detector_model_path, resolve_face_recognizer_model};

/// Crops a recognizer Run takes: the batch both recognizers' device need
/// was measured at.
pub const RECOGNIZER_BATCH: usize = 32;

/// Part of every id: a change to how a photo is decoded, fitted or aligned
/// bumps it, and the catalog is scanned again.
const INDEX_VERSION: u32 = 1;

const DETECTOR_NAME: &str = "yolov8n-face";

/// A loaded model and the id its rows carry.
pub struct Named<T> {
    pub model: Arc<T>,
    pub id: String,
}

pub fn detector_id() -> Result<String, String> {
    model_id(DETECTOR_NAME, &detector_path()?)
}

pub fn recognizer_id() -> Result<String, String> {
    let (path, kind) = recognizer_model()?;
    model_id(recognizer_name(kind), &path)
}

pub fn load_detector() -> Result<Named<FaceIndexDetector>, String> {
    static CACHE: OnceLock<KeyedModelLoadCache<PathBuf, FaceIndexDetector>> = OnceLock::new();
    let path = detector_path()?;
    let id = model_id(DETECTOR_NAME, &path)?;
    let loaded = CACHE
        .get_or_init(KeyedModelLoadCache::new)
        .get_or_load(path.clone(), || {
            FaceIndexDetector::load(&path).map_err(|error| error.to_string())
        })?;
    if !loaded.cached {
        tracing::info!(
            provider = loaded.model.execution_provider(),
            model = %path.display(),
            "face index detector loaded"
        );
    }
    Ok(Named {
        model: loaded.model,
        id,
    })
}

pub fn load_recognizer() -> Result<Named<FaceRecognizer>, String> {
    static CACHE: OnceLock<KeyedModelLoadCache<PathBuf, FaceRecognizer>> = OnceLock::new();
    let (path, kind) = recognizer_model()?;
    let id = model_id(recognizer_name(kind), &path)?;
    let loaded = CACHE
        .get_or_init(KeyedModelLoadCache::new)
        .get_or_load(path.clone(), || {
            FaceRecognizer::load(&path, kind, RECOGNIZER_BATCH).map_err(|error| error.to_string())
        })?;
    if !loaded.cached {
        tracing::info!(
            provider = loaded.model.execution_provider(),
            model = %path.display(),
            "face recognizer loaded"
        );
    }
    Ok(Named {
        model: loaded.model,
        id,
    })
}

fn detector_path() -> Result<PathBuf, String> {
    resolve_face_index_detector_model_path()
        .ok_or_else(|| "face index detector model not found".to_string())
}

pub fn recognizer_kind() -> Result<RecognizerKind, String> {
    recognizer_model().map(|(_, kind)| kind)
}

fn recognizer_model() -> Result<(PathBuf, RecognizerKind), String> {
    resolve_face_recognizer_model().ok_or_else(|| "face recognizer model not found".to_string())
}

fn recognizer_name(kind: RecognizerKind) -> &'static str {
    match kind {
        RecognizerKind::ArcFaceR50 => "arcface-r50",
        RecognizerKind::SFace => "sface",
    }
}

/// `name`, the index version and the head of the file's BLAKE3 identity.
/// A file is hashed again only when its path, size or modification time
/// changes.
fn model_id(name: &str, path: &Path) -> Result<String, String> {
    type FileIdentity = (PathBuf, u64, Option<SystemTime>);
    static IDS: Mutex<Vec<(FileIdentity, String)>> = Mutex::new(Vec::new());
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let identity = (path.to_path_buf(), metadata.len(), metadata.modified().ok());
    let mut ids = IDS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, id)) = ids.iter().find(|(known, _)| *known == identity) {
        return Ok(id.clone());
    }
    let hash = redlnx_core::content_identity::fingerprint_file(path)
        .map_err(|error| format!("{} hash failed: {error}", path.display()))?;
    let head: String = hash
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let id = format!("{name}-v{INDEX_VERSION}:{head}");
    ids.retain(|((known, ..), _)| known != path);
    ids.push((identity, id.clone()));
    Ok(id)
}
