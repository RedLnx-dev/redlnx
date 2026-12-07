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

//! Per-photo profiling feature cache.
//!
//! The deep pass's `ImageFeatures` (decode, features, EXIF, scene) depend
//! only on the photo's bytes and the model versions, not on the style trained.
//! Stored on disk keyed by content identity and active model versions:
//! - same photo + same models → hit, skipping decode, features and inference;
//! - a changed `.onnx` → different key → miss;
//! - [`disable`] → disabled.
//!
//! `serde_json` round-trips the `f32`s losslessly, so a hit feeds the fit
//! bit-identically to a fresh compute. The training target
//! (`DevelopSettings`) is never cached: it changes between runs.

use redlnx_common::ImageFeatures;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::logging::log_info;

/// Bump when the cached payload's meaning changes (a new `ImageFeatures` field
/// the fit consumes, a different normalization) so every old entry misses.
/// Folded into the model-version token.
pub const CACHE_SCHEMA_VERSION: u32 = 4;
// Payloads without the face light miss and are recomputed.
pub const EXTRACTOR_VERSION: &str = "profiling-image-features-v8-face-light";

#[derive(Debug, Clone, PartialEq)]
pub struct CachedPhotoFeatures {
    pub content_fingerprint: String,
    pub features: ImageFeatures,
}

#[derive(Serialize, Deserialize)]
struct FeatureCacheEntry {
    extractor_version: String,
    content_fingerprint: String,
    /// Decode long edge used for this payload. Zero is the legacy encoding.
    #[serde(default)]
    max_dimension: u32,
    features: ImageFeatures,
}

/// On-disk cache of per-photo `ImageFeatures`, keyed by content identity +
/// model versions. Cheap to clone-share by reference across rayon workers
/// (all interior state is atomic / immutable).
pub struct ProfilingFeatureCache {
    dir: PathBuf,
    /// Folds the schema version + the active scene model version; part of
    /// every entry key so a model change invalidates the whole store.
    model_token: u64,
    hits: AtomicUsize,
    misses: AtomicUsize,
}

impl ProfilingFeatureCache {
    /// Build the cache, or `None` when disabled ([`disable`])
    /// or when the cache directory cannot be created.
    ///
    /// `scene_model` is the `.onnx` path of the scene model active this run;
    /// `None` when it did not load, so runs with and without it never share
    /// keys.
    pub fn new(scene_model: Option<&Path>) -> Option<Self> {
        if cache_disabled() {
            log_info("profiling feature cache: OFF — deep pass recomputes every photo");
            return None;
        }
        let dir = cache_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            log_info(format!(
                "profiling feature cache: disabled (cannot create '{}': {error})",
                dir.display()
            ));
            return None;
        }
        let model_token = model_version_token(scene_model);
        log_info(format!(
            "profiling feature cache: ON dir='{}' model_token={:016x}",
            dir.display(),
            model_token,
        ));
        Some(Self {
            dir,
            model_token,
            hits: AtomicUsize::new(0),
            misses: AtomicUsize::new(0),
        })
    }

    fn key_path(&self, raw_path: &Path) -> Option<PathBuf> {
        let content = redlnx_core::cache_identity::content_identity(raw_path)?;
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        self.model_token.hash(&mut hasher);
        Some(self.dir.join(format!("{:016x}.json", hasher.finish())))
    }

    pub fn load(
        &self,
        raw_path: &Path,
        expected_max_dimension: u32,
    ) -> Option<CachedPhotoFeatures> {
        let path = self.key_path(raw_path)?;
        let bytes = std::fs::read(path).ok()?;
        let entry: FeatureCacheEntry = serde_json::from_slice(&bytes).ok()?;
        if entry.extractor_version != EXTRACTOR_VERSION {
            return None;
        }
        if expected_max_dimension > 0
            && entry.max_dimension != expected_max_dimension
            && !(entry.max_dimension == 0
                && entry
                    .features
                    .dimensions
                    .width
                    .max(entry.features.dimensions.height)
                    == expected_max_dimension)
        {
            return None;
        }
        self.hits.fetch_add(1, Ordering::Relaxed);
        Some(CachedPhotoFeatures {
            content_fingerprint: entry.content_fingerprint,
            features: entry.features,
        })
    }

    /// Record a miss (called once when [`Self::load`] returned `None`).
    pub fn note_miss(&self) {
        self.misses.fetch_add(1, Ordering::Relaxed);
    }

    /// Persist freshly computed features. Best-effort: a failed write means the
    /// next run recomputes.
    pub fn store(
        &self,
        raw_path: &Path,
        content_fingerprint: &str,
        max_dimension: u32,
        features: &ImageFeatures,
    ) {
        let Some(path) = self.key_path(raw_path) else {
            return;
        };
        let entry = FeatureCacheEntry {
            extractor_version: EXTRACTOR_VERSION.to_string(),
            content_fingerprint: content_fingerprint.to_string(),
            max_dimension,
            features: features.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&entry) {
            let _ = redlnx_common::canonical_io::atomic_write_canonical(&path, &bytes);
        }
    }

    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }

    pub fn misses(&self) -> usize {
        self.misses.load(Ordering::Relaxed)
    }
}

impl redlnx_engine::pipeline::ImageFeatureCache for ProfilingFeatureCache {
    fn load_features(&self, raw_path: &Path, max_dimension: u32) -> Option<ImageFeatures> {
        let cached = self.load(raw_path, max_dimension);
        if cached.is_none() {
            self.note_miss();
        }
        cached.map(|entry| entry.features)
    }

    fn store_features(&self, raw_path: &Path, max_dimension: u32, features: &ImageFeatures) {
        let _io_permit = redlnx_engine::feature_io::feature_io_gate().enter();
        if let Ok(fingerprint) = redlnx_core::content_identity::fingerprint_file_tagged(raw_path) {
            self.store(raw_path, &fingerprint, max_dimension, features);
        }
    }
}

static DISABLED: AtomicBool = AtomicBool::new(false);

/// Keep this process off the feature cache: a run that must extract every
/// photo afresh and never write the user's cache.
pub fn disable() {
    DISABLED.store(true, Ordering::Relaxed);
}

fn cache_disabled() -> bool {
    DISABLED.load(Ordering::Relaxed)
}

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keep this process's feature cache under `dir` instead of the data folder
/// (the alter-ego bench).
pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

/// Cache directory: `<app_data>/dataset_cache/profiling/`, next to the other
/// dataset caches, or the one a bench set ([`set_cache_dir`]).
fn cache_dir() -> PathBuf {
    if let Some(dir) = CACHE_DIR.get() {
        return dir.clone();
    }
    crate::app_paths::default_app_data_dir()
        .join("dataset_cache")
        .join("profiling")
}

/// Version token = schema/extractor version + the active scene model's byte
/// digest. Paths and copy mtimes are deliberately excluded.
fn model_version_token(scene_model: Option<&Path>) -> u64 {
    let mut hasher = DefaultHasher::new();
    CACHE_SCHEMA_VERSION.hash(&mut hasher);
    EXTRACTOR_VERSION.hash(&mut hasher);

    match scene_model {
        Some(path) => {
            "scene".hash(&mut hasher);
            model_content_version(path).hash(&mut hasher);
        }
        None => "scene:none".hash(&mut hasher),
    }
    hasher.finish()
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct ModelDigestCacheKey {
    path: PathBuf,
    len: u64,
    modified_nanos: u128,
}

static MODEL_DIGESTS: OnceLock<Mutex<HashMap<ModelDigestCacheKey, (u64, String)>>> =
    OnceLock::new();

fn model_content_version(path: &Path) -> (u64, String) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return (0, "missing".to_string());
    };
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let key = ModelDigestCacheKey {
        path: path.to_path_buf(),
        len: metadata.len(),
        modified_nanos,
    };
    let digests = MODEL_DIGESTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = digests.lock()
        && let Some(version) = guard.get(&key)
    {
        return version.clone();
    }
    let version = (
        metadata.len(),
        redlnx_core::content_identity::fingerprint_file_tagged(path)
            .unwrap_or_else(|error| format!("unreadable:{error}")),
    );
    if let Ok(mut guard) = digests.lock() {
        guard.insert(key, version.clone());
    }
    version
}
