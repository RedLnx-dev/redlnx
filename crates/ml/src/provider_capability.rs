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

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const CACHE_VERSION: u32 = 1;
const CACHE_FILE: &str = "onnx-provider-capabilities-v1.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilityKey {
    pub model_sha256: String,
    pub ort_build: String,
    pub provider: String,
    pub device: String,
    pub tile_height: usize,
    pub tile_width: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UnsupportedEntry {
    key: ProviderCapabilityKey,
    reason: String,
    /// The provider also failed in a later session. One failure keeps the
    /// model off the provider for its own session only: a driver reset, a
    /// device lost under another process or a passing fault says nothing
    /// lasting, on any vendor or backend.
    #[serde(default)]
    confirmed: bool,
}

/// A warm run's time: a one-off mask raster runs on whichever provider
/// measures faster on this machine.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct MeasuredEntry {
    key: ProviderCapabilityKey,
    warm_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct CapabilityDocument {
    version: u32,
    unsupported: Vec<UnsupportedEntry>,
    #[serde(default)]
    measured: Vec<MeasuredEntry>,
}

struct CapabilityCache {
    path: Option<PathBuf>,
    document: CapabilityDocument,
    /// The failures of this session.
    session: Vec<UnsupportedEntry>,
}

impl CapabilityCache {
    fn load_default() -> Self {
        let path = crate::managed_runtime::isolated_storage_root()
            .map(|root| root.join("cache"))
            .or_else(|| dirs::cache_dir().map(|dir| dir.join("redlnx")))
            .map(|dir| dir.join(CACHE_FILE));
        let document = path
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<CapabilityDocument>(&bytes).ok())
            .filter(|document| document.version == CACHE_VERSION)
            .unwrap_or_else(|| CapabilityDocument {
                version: CACHE_VERSION,
                ..CapabilityDocument::default()
            });
        Self {
            path,
            document,
            session: Vec::new(),
        }
    }

    fn unsupported_reason(&self, key: &ProviderCapabilityKey) -> Option<String> {
        self.document
            .unsupported
            .iter()
            .filter(|entry| entry.confirmed)
            .chain(&self.session)
            .find(|entry| &entry.key == key)
            .map(|entry| entry.reason.clone())
    }

    /// The failure keeps the model off the provider for this session; a
    /// failure an earlier session recorded too confirms it for later ones.
    fn record_unsupported(
        &mut self,
        key: ProviderCapabilityKey,
        reason: String,
    ) -> Result<(), String> {
        let earlier = !self.session.iter().any(|entry| entry.key == key);
        self.session.retain(|entry| entry.key != key);
        self.session.push(UnsupportedEntry {
            key: key.clone(),
            reason: reason.clone(),
            confirmed: false,
        });
        if let Some(entry) = self
            .document
            .unsupported
            .iter_mut()
            .find(|entry| entry.key == key)
        {
            entry.confirmed |= earlier;
            entry.reason = reason;
        } else {
            self.document.unsupported.push(UnsupportedEntry {
                key,
                reason,
                confirmed: false,
            });
        }
        self.persist()
    }

    fn record_measured(&mut self, key: ProviderCapabilityKey, warm_ms: u64) -> Result<(), String> {
        self.document.measured.retain(|entry| entry.key != key);
        self.document.measured.push(MeasuredEntry { key, warm_ms });
        self.persist()
    }

    fn persist(&self) -> Result<(), String> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("create provider capability cache dir: {error}"))?;
        }
        let bytes = serde_json::to_vec_pretty(&self.document)
            .map_err(|error| format!("serialize provider capability cache: {error}"))?;
        redlnx_common::canonical_io::atomic_write_canonical(path, &bytes)
            .map_err(|error| format!("persist provider capability cache: {error}"))?;
        Ok(())
    }
}

fn cache() -> &'static Mutex<CapabilityCache> {
    static CACHE: OnceLock<Mutex<CapabilityCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(CapabilityCache::load_default()))
}

/// A run that failed for lack of device memory says nothing about what the
/// provider can do: the next attempt, with other models released or a larger
/// arena, may run. Recording it would disable the model on this machine for
/// good (an arena capped at its measured peak once lost BiRefNet's matting
/// tier for every later run). TensorRT-RTX and Myelin
/// ("Requested amount of GPU memory ... could not be allocated", "run-time
/// allocation failed"), TensorRT's and HIP's `OutOfMemory`, cuBLAS/cuDNN
/// `ALLOC_FAILED` and DirectML's `8007000E`, whose text is localized, say the
/// same.
pub(crate) fn is_memory_exhaustion(reason: &str) -> bool {
    let reason = reason.to_ascii_lowercase();
    [
        "bfcarena",
        "failed to allocate memory",
        "out of memory",
        "available memory of",
        "outofmemory",
        "could not be allocated",
        "allocation failed",
        "alloc_failed",
        "8007000e",
    ]
    .iter()
    .any(|marker| reason.contains(marker))
}

pub fn unsupported_reason(key: &ProviderCapabilityKey) -> Option<String> {
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .unsupported_reason(key)
        .filter(|reason| !is_memory_exhaustion(reason))
}

pub fn record_unsupported(key: ProviderCapabilityKey, reason: String) -> Result<(), String> {
    if is_memory_exhaustion(&reason) {
        return Ok(());
    }
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .record_unsupported(key, reason)
}

pub fn measured_warm_ms(key: &ProviderCapabilityKey) -> Option<u64> {
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .document
        .measured
        .iter()
        .find(|entry| &entry.key == key)
        .map(|entry| entry.warm_ms)
}

pub fn record_measured(key: ProviderCapabilityKey, warm_ms: u64) -> Result<(), String> {
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .record_measured(key, warm_ms)
}
