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

//! Hugging Face weight cache for the CLIP two-tower models.
//!
//! The onboarding setup (with the content-search consent on) or the first
//! embedding pass fetch the whole model ([`ensure_model_cached`]), the first
//! text search its text tower ([`ensure_text_model_cached`]): the pinned files
//! land in `models/clip/` of the app's data folder (`managed_runtime::default_app_data_dir`: the
//! local profile on Windows, where earlier builds' roaming cache moves once,
//! `super::roaming`). The `_offline` variants only verify.
//! Files come through the shared resumable downloader (`crate::download`),
//! each checked against its compiled-in SHA256; no listing API is asked.

use crate::download::{ArchiveSpec, ProgressSink, fetch_pinned};
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// SigLIP 2 L/16 at 384 px (Apache-2.0, google/siglip2), as exported by immich.
pub const DEFAULT_CLIP_MODEL: &str = "immich-app/ViT-L-16-SigLIP2-384__webli";
pub const DEFAULT_CLIP_REVISION: &str = "20c4d1191a49d0e0dc4a57e271a6a68fc3e55a1d";
/// EmbeddingGemma 2 (Apache-2.0, google/embeddinggemma-2) as exported to ONNX
/// by onnx-community; text and vision graphs only, never the audio encoder.
pub const EMBEDDING_GEMMA_MODEL: &str = "onnx-community/embeddinggemma-2-ONNX";
const EMBEDDING_GEMMA_REVISION: &str = "daa72c51243991dfcaf9f9137d2c573d8f7790c0";
pub const ALLOWED_DOWNLOAD_HOSTS: [&str; 4] = [
    "github.com",
    "objects.githubusercontent.com",
    "raw.githubusercontent.com",
    "huggingface.co",
];

#[derive(Clone, Copy)]
struct RequiredFile {
    path: &'static str,
    sha256: &'static str,
}

// The text tower ships its weights as one external file per tensor.
include!("siglip2_files.rs");

/// The SigLIP 2 towers in fp16, the graphs TensorRT-RTX runs: it keeps a
/// graph's own types, and on the fp32 export it runs no faster than CUDA.
/// RedLnx converts them from the pinned export and publishes them beside its
/// other models: tower, file, SHA256.
pub const SIGLIP2_TENSORRT_RTX_GRAPHS: [(&str, &str, &str); 2] = [
    (
        "visual",
        "siglip2-visual-fp16.onnx",
        "5cc461c3c6430bd663f02a7a97652234e3861ec96f292064ad578f99c69d8f86",
    ),
    (
        "textual",
        "siglip2-textual-fp16.onnx",
        "d58adc896e54a2aa05dd62e367b0ef8682dacb504215e8aff2be0dabf2a4a2b2",
    ),
];
const TENSORRT_RTX_GRAPH_RELEASE: &str =
    "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v1-models";

const REQUIRED_FILES: &[RequiredFile] = SIGLIP2_FILES;

/// The FP32 graphs ([`super::GemmaVariant::default`]); checksums are the
/// upstream LFS object ids at the pinned revision.
const EMBEDDING_GEMMA_FILES: &[RequiredFile] = &[
    RequiredFile {
        path: "config.json",
        sha256: "8d011bfe08b5e345bbe0b81e5c6fd02c381920b345b986047bc2a33ce7b90d1d",
    },
    RequiredFile {
        path: "tokenizer.json",
        sha256: "4d777ef5bdc1aa36227abdfb77c3e49e7b9c892d16e1b6bda41c393504828be4",
    },
    RequiredFile {
        path: "onnx/model.onnx",
        sha256: "bc47de15f81208a5c99e5ab10f746d5e33b51ea228b7dc0bef9c133a94f1c1c3",
    },
    RequiredFile {
        path: "onnx/model.onnx_data",
        sha256: "9fd452bfc6916e5a92f080f8dada35598ca4512b21c65897d4c5974d5f9630a2",
    },
    RequiredFile {
        path: "onnx/vision_encoder.onnx",
        sha256: "a3fb44f8b5b152cfee6afe16e2cd69e774b7e1d3b822d1db1190ddf7b08b575e",
    },
    RequiredFile {
        path: "onnx/vision_encoder.onnx_data",
        sha256: "ca8d28c99feb8129618f141978a27adae25090e0dadb68a30c235e191c01e37e",
    },
];

fn pinned(model_id: &str) -> Option<(&'static str, &'static [RequiredFile])> {
    match model_id {
        DEFAULT_CLIP_MODEL => Some((DEFAULT_CLIP_REVISION, REQUIRED_FILES)),
        EMBEDDING_GEMMA_MODEL => Some((EMBEDDING_GEMMA_REVISION, EMBEDDING_GEMMA_FILES)),
        _ => None,
    }
}

/// Width of a pinned model's embeddings, known before its weights are on disk:
/// the catalog builds the model's index ahead of the first batch.
pub fn model_embed_dim(model_id: &str) -> Option<usize> {
    match model_id {
        DEFAULT_CLIP_MODEL => Some(1024),
        EMBEDDING_GEMMA_MODEL => Some(768),
        _ => None,
    }
}

fn required_files(model_id: &str) -> &'static [RequiredFile] {
    pinned(model_id).map_or(&[], |(_, files)| files)
}

/// The model library search and its index use, as chosen in Settings and
/// mirrored into `REDLNX_EMBEDDING_MODEL` by the app: SigLIP unless `gemma`.
/// Near-duplicates, cull series, phases and mood keep SigLIP, whose
/// thresholds they are calibrated on.
pub fn search_model() -> &'static str {
    match std::env::var("REDLNX_EMBEDDING_MODEL").as_deref() {
        Ok("gemma") => EMBEDDING_GEMMA_MODEL,
        _ => DEFAULT_CLIP_MODEL,
    }
}

/// Whether the text tower's pinned files are on disk (no checksum, no
/// network): the cheap probe before a search or a warmup loads it.
pub fn text_model_present(model_id: &str) -> bool {
    let dir = clip_cache_dir(model_id);
    let files = required_files(model_id);
    !files.is_empty()
        && files
            .iter()
            .filter(|file| CacheScope::Text.includes(file.path))
            .all(|file| dir.join(file.path).is_file())
}

pub fn clip_cache_dir(model_id: &str) -> PathBuf {
    let root = cache_root();
    super::roaming::start(&root);
    root.join(model_id.replace('/', "__"))
}

pub(super) fn cache_root() -> PathBuf {
    crate::managed_runtime::default_app_data_dir()
        .join("models")
        .join("clip")
}

/// Whether [`ensure_model_cached`] would make no request: the model verified
/// on disk, and the TensorRT-RTX graphs where that engine is installed.
pub fn model_installed(model_id: &str) -> bool {
    ensure_model_cached_offline(model_id).is_ok_and(|dir| {
        !wants_tensorrt_rtx_graphs(model_id)
            || SIGLIP2_TENSORRT_RTX_GRAPHS
                .iter()
                .all(|(tower, file, _)| dir.join(tower).join(file).is_file())
    })
}

fn wants_tensorrt_rtx_graphs(model_id: &str) -> bool {
    model_id == DEFAULT_CLIP_MODEL && crate::tensorrt_rtx::plugin_path().is_some()
}

/// Fetch and verify both towers, and TensorRT-RTX's graphs where it is
/// installed. A set `stop` flag ends a transfer between chunks; its partial
/// file resumes on the next call.
pub fn ensure_model_cached(
    model_id: &str,
    progress: ProgressSink<'_>,
    stop: Option<&AtomicBool>,
) -> Result<PathBuf> {
    ensure_model_cache(
        model_id,
        clip_cache_dir(model_id),
        Some(Fetch { progress, stop }),
        CacheScope::Full,
        required_files(model_id),
    )
}

/// Verify an installed model without contacting the model host or fetching files.
pub fn ensure_model_cached_offline(model_id: &str) -> Result<PathBuf> {
    ensure_model_cache(
        model_id,
        clip_cache_dir(model_id),
        None,
        CacheScope::Full,
        required_files(model_id),
    )
}

/// Fetch and verify only the files needed by the textual tower.
pub fn ensure_text_model_cached(model_id: &str, progress: ProgressSink<'_>) -> Result<PathBuf> {
    ensure_model_cache(
        model_id,
        clip_cache_dir(model_id),
        Some(Fetch {
            progress,
            stop: None,
        }),
        CacheScope::Text,
        required_files(model_id),
    )
}

/// Verify the textual tower without contacting the model host.
pub fn ensure_text_model_cached_offline(model_id: &str) -> Result<PathBuf> {
    ensure_model_cache(
        model_id,
        clip_cache_dir(model_id),
        None,
        CacheScope::Text,
        required_files(model_id),
    )
}

#[derive(Clone, Copy)]
enum CacheScope {
    Full,
    Text,
}

impl CacheScope {
    /// SigLIP keeps its text tower under `textual/`; EmbeddingGemma 2 needs
    /// its tokenizer and text model (`onnx/model*`), not the vision encoder.
    fn includes(self, path: &str) -> bool {
        matches!(self, Self::Full)
            || path == "config.json"
            || path.starts_with("textual/")
            || path == "tokenizer.json"
            || path.starts_with("onnx/model")
    }

    fn marker(self, dir: &Path, revision: &str) -> PathBuf {
        let suffix = match self {
            Self::Full => "",
            Self::Text => "text-",
        };
        dir.join(format!(".verified-{suffix}{revision}"))
    }
}

/// How missing files are fetched: where progress goes, and the flag that
/// stops a transfer.
#[derive(Clone, Copy)]
struct Fetch<'a> {
    progress: ProgressSink<'a>,
    stop: Option<&'a AtomicBool>,
}

fn ensure_model_cache(
    model_id: &str,
    dir: PathBuf,
    fetch: Option<Fetch<'_>>,
    scope: CacheScope,
    files: &[RequiredFile],
) -> Result<PathBuf> {
    let Some((revision, _)) = pinned(model_id) else {
        return Err(PhotoStyleError::Config(format!(
            "CLIP model {model_id} has no pinned revision and checksums"
        )));
    };
    super::roaming::wait(&cache_root());

    let marker = scope.marker(&dir, revision);
    let all_present = files
        .iter()
        .filter(|file| scope.includes(file.path))
        .all(|file| dir.join(file.path).is_file());
    if all_present && marker_matches_cache(&dir, &marker, scope, files, revision) {
        if let Some(fetch) = fetch {
            fetch_tensorrt_rtx_graphs(model_id, &dir, scope, fetch);
        }
        return Ok(dir);
    }
    if !all_present && fetch.is_none() {
        return Err(PhotoStyleError::Config(
            "CLIP model is not fully installed".into(),
        ));
    }
    let _ = std::fs::remove_file(&marker);

    let missing: Vec<RequiredFile> = files
        .iter()
        .filter(|file| scope.includes(file.path))
        .copied()
        .filter(|file| !dir.join(file.path).is_file())
        .collect();
    for file in files
        .iter()
        .filter(|file| scope.includes(file.path))
        .filter(|file| dir.join(file.path).is_file())
    {
        verify_sha256(&dir.join(file.path), file.sha256)?;
    }

    if !missing.is_empty() {
        let Some(fetch) = fetch else {
            return Err(PhotoStyleError::Config(
                "CLIP model cache changed during verification".into(),
            ));
        };
        for (index, file) in missing.iter().enumerate() {
            let url = format!(
                "https://huggingface.co/{model_id}/resolve/{revision}/{}",
                file.path
            );
            let spec = ArchiveSpec {
                url: &url,
                archive_name: file.path,
                label: "the search model",
                expected_sha256: Some(file.sha256),
                expected_size: None,
                host_locked: true,
                flavour: None,
                package_index: index + 1,
                package_count: missing.len(),
            };
            fetch_pinned(&spec, &dir, fetch.progress, fetch.stop)
                .map_err(|error| PhotoStyleError::Config(error.to_string()))?;
        }
    }

    std::fs::write(&marker, verification_stamp(&dir, scope, files, revision)?)
        .map_err(|e| PhotoStyleError::Config(format!("write {}: {e}", marker.display())))?;
    if let Some(fetch) = fetch {
        fetch_tensorrt_rtx_graphs(model_id, &dir, scope, fetch);
    }
    Ok(dir)
}

/// Where the user installed TensorRT-RTX, the fp16 towers it runs beside the
/// export. Only the embedding pass fetches them, so a search never waits on
/// their host; a failed fetch leaves the export serving.
fn fetch_tensorrt_rtx_graphs(model_id: &str, dir: &Path, scope: CacheScope, fetch: Fetch<'_>) {
    if !matches!(scope, CacheScope::Full) || !wants_tensorrt_rtx_graphs(model_id) {
        return;
    }
    for (index, (tower, file, sha256)) in SIGLIP2_TENSORRT_RTX_GRAPHS.iter().enumerate() {
        let name = format!("{tower}/{file}");
        if dir.join(&name).is_file() {
            continue;
        }
        let url = format!("{TENSORRT_RTX_GRAPH_RELEASE}/{file}");
        let spec = ArchiveSpec {
            url: &url,
            archive_name: &name,
            label: "the TensorRT-RTX search graph",
            expected_sha256: Some(sha256),
            expected_size: None,
            host_locked: true,
            flavour: None,
            package_index: index + 1,
            package_count: SIGLIP2_TENSORRT_RTX_GRAPHS.len(),
        };
        if let Err(error) = fetch_pinned(&spec, dir, fetch.progress, fetch.stop) {
            tracing::warn!(%error, file, "TensorRT-RTX search graph not fetched");
        }
    }
}

fn marker_matches_cache(
    dir: &Path,
    marker: &Path,
    scope: CacheScope,
    files: &[RequiredFile],
    revision: &str,
) -> bool {
    let Ok(stored) = std::fs::read_to_string(marker) else {
        return false;
    };
    verification_stamp(dir, scope, files, revision).is_ok_and(|current| current == stored)
}

fn verification_stamp(
    dir: &Path,
    scope: CacheScope,
    files: &[RequiredFile],
    revision: &str,
) -> Result<String> {
    let mut stamp = format!("{revision}\n");
    for file in files.iter().filter(|file| scope.includes(file.path)) {
        let path = dir.join(file.path);
        let size = path
            .metadata()
            .map_err(|error| {
                PhotoStyleError::Config(format!("inspect {}: {error}", path.display()))
            })?
            .len();
        stamp.push_str(&format!("{}\t{size}\n", file.path));
    }
    Ok(stamp)
}

fn verify_sha256(path: &Path, expected: &str) -> Result<()> {
    let actual = sha256_hex(path)?;
    if actual == expected {
        return Ok(());
    }
    std::fs::remove_file(path).map_err(|e| {
        PhotoStyleError::Config(format!(
            "CLIP checksum mismatch for {}: expected {expected}, got {actual}; removing the bad file failed: {e}",
            path.display()
        ))
    })?;
    Err(PhotoStyleError::Config(format!(
        "CLIP checksum mismatch for {}: expected {expected}, got {actual}; the bad file was removed",
        path.display()
    )))
}

fn sha256_hex(path: &Path) -> Result<String> {
    crate::runtime::file_sha256(path, None)
        .map_err(|e| PhotoStyleError::Config(format!("hash {}: {e}", path.display())))
}

pub fn validate_download_url(url: &str, host_locked: bool) -> std::result::Result<(), String> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| format!("invalid runtime download URL {url:?}: {e}"))?;
    if parsed.scheme() != "https" {
        return Err(format!(
            "refusing non-HTTPS runtime download URL (supply-chain guard): {url}"
        ));
    }
    if host_locked {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if !ALLOWED_DOWNLOAD_HOSTS
            .iter()
            .any(|allowed| host == *allowed)
        {
            return Err(format!(
                "refusing runtime download from host {host:?} not in the allow-list \
                 {ALLOWED_DOWNLOAD_HOSTS:?} (supply-chain guard): {url}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;
