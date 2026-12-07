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

//! Disk cache for ONNX graphs that ORT has already optimized ("offline mode").
//!
//! Graph optimization is paid again at every session build, and at Level3 its
//! expensive half is a layout transformation specific to the hardware it ran
//! on. ORT can serialize the result (`SetOptimizedModelFilePath`) so the next
//! build loads a graph with nothing left to do — but serving a graph optimized
//! for another machine, another execution provider or another optimization
//! level is a wrong answer that nothing downstream would notice. So the key
//! carries every factor able to change the output: model identity, provider,
//! optimization level, the ONNX Runtime that produced it, and an identity of
//! the machine down to its vector-instruction set. Change one, get a new file.
//!
//! What this deliberately does not do: block a session build. A miss, an
//! unwritable directory, a torn entry — each degrades to the ordinary online
//! path. Entries are written to a per-process staging name and renamed into
//! place only after the session commits, so a concurrent build never reads a
//! half-written graph.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};

use crate::optimized_graph_retention;

/// Hex digits of the digest a name carries. Long enough that no two situations
/// on one machine collide, short enough to keep the name readable.
pub(crate) const KEY_DIGITS: usize = 16;

/// `<stem>.source` holds the path of the model a stem's entries are built
/// from: the prune reads it to tell a stem whose model is gone.
const SOURCE_SUFFIX: &str = ".source";
const STAGING_SUFFIX: &str = ".staging";
const TENSORRT_RTX_ROOT: &str = "tensorrt-rtx-compiled";
/// The SHA-256 of the files keyed by content, by path, length and
/// modification time ([`content_identity`]).
const CONTENT_DIGEST_ROOT: &str = "content-digests";

/// The only directories the prune deletes in, all under the runtime assets
/// root, and whether their keyed entries are ours to judge. Each holds derived
/// caches that the next session or compile rebuilds; model files live
/// elsewhere (`runtime/models`, the app's `models`) and are never under one of
/// these. MIGraphX names and keys its own programs in its root, so there only
/// the dead stagings go.
const PRUNABLE_ROOTS: [(&str, bool); 4] = [
    ("onnx-optimized", true),
    ("coreml-compiled", true),
    (TENSORRT_RTX_ROOT, true),
    (MIGRAPHX_ROOT, false),
];

/// The cache slot for one (model, provider, level, runtime, machine) tuple: a
/// serialized graph file, or a compiled-model directory.
pub(crate) struct OptimizedGraph {
    path: PathBuf,
    present: bool,
    stem: String,
    legacy_stem: String,
    key: String,
    basis: KeyBasis,
}

/// A slot being filled: ORT writes to `temporary`, and the entry only becomes
/// visible under its real name once the session has committed.
pub(crate) struct StagedGraph {
    temporary: PathBuf,
    published: PathBuf,
    source: PathBuf,
    model: String,
    kept: bool,
}

pub(crate) fn lookup(model: &Path, provider: &str, opt_level: &str) -> Option<OptimizedGraph> {
    slot(model, provider, opt_level, "onnx-optimized", ".onnx")
}

/// The directory a CoreML session compiles its model into. ORT treats any
/// existing directory there as a valid compiled model and keys it by the model
/// path alone, so validity has to come from this key and from publishing only
/// after a session committed on it.
pub(crate) fn lookup_coreml(model: &Path, opt_level: &str) -> Option<OptimizedGraph> {
    slot(model, "CoreML", opt_level, "coreml-compiled", "")
}

/// The directory a TensorRT-RTX engine is compiled into: the EP context
/// model, its engine binary and the runtime cache. `provider` carries the
/// plugin's identity ([`crate::tensorrt_rtx`]).
pub(crate) fn lookup_tensorrt_rtx(
    model: &Path,
    provider: &str,
    opt_level: &str,
) -> Option<OptimizedGraph> {
    slot(model, provider, opt_level, TENSORRT_RTX_ROOT, "")
}

/// The directory MIGraphX writes its compiled programs into. The provider keys
/// each file itself (MIGraphX version, graph id, GPU architecture, input
/// shapes), so a stale program is never loaded for a changed graph or device.
pub(crate) fn migraphx_compiled_directory() -> Option<PathBuf> {
    cache_directory(MIGRAPHX_ROOT)
}

/// The marker that `model` was compiled and run once on MIGraphX by this core
/// on this machine, beside the programs MIGraphX keeps for it.
pub(crate) fn lookup_migraphx(model: &Path, opt_level: &str) -> Option<OptimizedGraph> {
    slot(model, "MIGraphX", opt_level, MIGRAPHX_ROOT, ".ready")
}

/// The marker that compiling `model` on MIGraphX failed with this core on this
/// machine: not retried until one of them changes.
pub(crate) fn lookup_migraphx_failed(model: &Path, opt_level: &str) -> Option<OptimizedGraph> {
    slot(model, "MIGraphX", opt_level, MIGRAPHX_ROOT, ".failed")
}

const MIGRAPHX_ROOT: &str = "migraphx-compiled";

fn slot(
    model: &Path,
    provider: &str,
    opt_level: &str,
    root: &str,
    suffix: &str,
) -> Option<OptimizedGraph> {
    let directory = cache_directory(root)?;
    // One file reached by two spellings of its path (`RedLnx` and `redlnx` on
    // Windows) is one model, not two engines to compile.
    let model = std::fs::canonicalize(model).unwrap_or_else(|_| model.to_path_buf());
    let basis = KeyBasis::for_model(&model)?;
    let key = basis.key(provider, opt_level);
    let (stem, legacy_stem) = cache_stems(&model);
    let path = directory.join(format!("{stem}-{key}{suffix}"));
    let present = path.exists();
    Some(OptimizedGraph {
        path,
        present,
        stem,
        legacy_stem,
        key,
        basis,
    })
}

impl OptimizedGraph {
    /// The stored graph, if this build can load one instead of optimizing.
    pub(crate) fn hit(&self) -> Option<&Path> {
        self.present.then_some(self.path.as_path())
    }

    pub(crate) fn stage(&self) -> Option<StagedGraph> {
        if self.present {
            return None;
        }
        static STAGING: AtomicU64 = AtomicU64::new(0);
        let stamp = STAGING.fetch_add(1, Ordering::Relaxed);
        Some(StagedGraph {
            temporary: self.path.with_file_name(format!(
                "{}-{}.{}-{stamp}.staging",
                self.stem,
                self.key,
                std::process::id()
            )),
            published: self.path.clone(),
            source: self
                .path
                .with_file_name(format!("{}{SOURCE_SUFFIX}", self.stem)),
            model: self.basis.model.clone(),
            kept: false,
        })
    }

    /// Forget an entry that failed to load. The slot goes back to empty so the
    /// build that follows refills it instead of leaving the model permanently
    /// on the slow path.
    pub(crate) fn discard(&mut self) {
        let _ = remove_entry(&self.path);
        self.present = false;
    }

    /// Reclaim the stored graphs of this model that no provider and level pair
    /// could key today. Hooked to the session build rather than to a publish:
    /// what supersedes an entry is a new model or runtime, and the build that
    /// follows one is the only event that sees it.
    pub(crate) fn reclaim_superseded(&self) -> optimized_graph_retention::Reclaimed {
        let Some(directory) = self.path.parent() else {
            return optimized_graph_retention::Reclaimed::NOTHING;
        };
        if !identity_is_determinate() {
            return optimized_graph_retention::Reclaimed::NOTHING;
        }
        let producible = self.basis.producible_keys();
        debug_assert!(
            producible.contains(&self.key),
            "the key being served is not producible, so the sweep would take it"
        );
        let mut reclaimed = optimized_graph_retention::sweep(directory, &self.stem, &producible);
        // Entries named before the path tag existed are unreachable by name.
        let legacy = optimized_graph_retention::sweep(directory, &self.legacy_stem, &[]);
        reclaimed.files += legacy.files;
        reclaimed.bytes += legacy.bytes;
        reclaimed
    }
}

impl StagedGraph {
    pub(crate) fn path(&self) -> &Path {
        &self.temporary
    }

    /// The published entry, or `None` when ORT wrote nothing or the rename lost.
    pub(crate) fn publish(mut self) -> Option<PathBuf> {
        if !self.temporary.exists() {
            return None;
        }
        // Named before it is visible: the prune takes the entries of a stem
        // that names no model. Created once, so a reader never sees it
        // rewritten.
        let named = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.source)
            .and_then(|mut file| std::io::Write::write_all(&mut file, self.model.as_bytes()));
        if let Err(error) = named
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            tracing::warn!(
                source = %self.source.display(),
                %error,
                "cache entry published without its model's name; the next prune takes it"
            );
        }
        // Windows `rename` replaces a destination file, so a concurrent build
        // that produced the same key wins the race with identical bytes.
        // A directory that lost the race fails here and is dropped instead.
        self.kept = std::fs::rename(&self.temporary, &self.published).is_ok();
        self.kept.then(|| self.published.clone())
    }
}

impl Drop for StagedGraph {
    fn drop(&mut self) {
        if !self.kept {
            let _ = remove_entry(&self.temporary);
        }
    }
}

pub(crate) fn remove_entry(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn cache_directory(root: &str) -> Option<PathBuf> {
    let directory = crate::managed_runtime::default_runtime_assets_dir().join(root);
    std::fs::create_dir_all(&directory).ok()?;
    Some(directory)
}

/// Remove, across [`PRUNABLE_ROOTS`], what no session on this machine can
/// load any more: the entries of a model that is gone, those whose key no
/// provider and level produce from the model as it is today (another runtime,
/// plugin or model), those named before a stem recorded its model, and the
/// stagings of processes that ended. `process_alive` answers for a staging's
/// writer; a live one's is never touched. The per-build reclaim sees only its
/// own model's stem, so this is what reaches a stem no build opens again.
pub(crate) fn prune(process_alive: impl Fn(u32) -> bool) -> optimized_graph_retention::Reclaimed {
    let mut reclaimed = optimized_graph_retention::Reclaimed::NOTHING;
    // Keyed without the runtime's or the machine's identity, every entry
    // would look unreachable.
    if !identity_is_determinate() {
        return reclaimed;
    }
    let assets = crate::managed_runtime::default_runtime_assets_dir();
    let mut stagings = 0;
    for (root, keyed) in PRUNABLE_ROOTS {
        let directory = assets.join(root);
        let Ok(listing) = std::fs::read_dir(&directory) else {
            continue;
        };
        let names: Vec<String> = listing
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        for name in &names {
            if staging_writer(name).is_some_and(|pid| !process_alive(pid))
                && remove_prunable(&directory, name)
            {
                stagings += 1;
            }
        }
        // An engine's key carries the plugin's identity: without the plugin
        // none would be producible.
        if !keyed || (root == TENSORRT_RTX_ROOT && crate::tensorrt_rtx::key_label().is_none()) {
            continue;
        }
        let sourced: Vec<&str> = names
            .iter()
            .filter_map(|name| name.strip_suffix(SOURCE_SUFFIX))
            .collect();
        for stem in &sourced {
            let source = format!("{stem}{SOURCE_SUFFIX}");
            // Empty: a writer has just created it.
            let Some(model) = std::fs::read_to_string(directory.join(&source))
                .ok()
                .filter(|model| !model.is_empty())
            else {
                continue;
            };
            let model = Path::new(&model);
            let producible = match KeyBasis::for_model(model) {
                Some(basis) => basis.producible_keys(),
                None if !model.exists() => Vec::new(),
                None => continue,
            };
            add(
                &mut reclaimed,
                optimized_graph_retention::sweep(&directory, stem, &producible),
            );
            if producible.is_empty() {
                remove_prunable(&directory, &source);
            }
        }
        let mut unnamed: Vec<&str> = names
            .iter()
            .filter(|name| !name.ends_with(SOURCE_SUFFIX) && !name.ends_with(STAGING_SUFFIX))
            .filter_map(|name| {
                let (stem, _) = name
                    .strip_suffix(".onnx")
                    .unwrap_or(name)
                    .rsplit_once('-')?;
                (!sourced.contains(&stem)).then_some(stem)
            })
            .collect();
        unnamed.sort_unstable();
        unnamed.dedup();
        for stem in unnamed {
            // Published while the listing ran: its name came first.
            if directory.join(format!("{stem}{SOURCE_SUFFIX}")).exists() {
                continue;
            }
            add(
                &mut reclaimed,
                optimized_graph_retention::sweep(&directory, stem, &[]),
            );
        }
    }
    if reclaimed.files > 0 || stagings > 0 {
        redlnx_common::trace_event!(
            "tensorrt_engines_pruned",
            "files={} bytes={} stagings={}",
            reclaimed.files,
            reclaimed.bytes,
            stagings
        );
    }
    reclaimed
}

fn add(
    total: &mut optimized_graph_retention::Reclaimed,
    more: optimized_graph_retention::Reclaimed,
) {
    total.files += more.files;
    total.bytes += more.bytes;
}

/// The process writing `<stem>-<key>.<pid>-<n>.staging`.
fn staging_writer(name: &str) -> Option<u32> {
    let (named, _) = name.strip_suffix(STAGING_SUFFIX)?.rsplit_once('-')?;
    named.rsplit_once('.')?.1.parse().ok()
}

/// Remove `name` from `directory`, one of [`PRUNABLE_ROOTS`]: anything else is
/// refused.
fn remove_prunable(directory: &Path, name: &str) -> bool {
    let assets = crate::managed_runtime::default_runtime_assets_dir();
    let path = directory.join(name);
    let prunable = PRUNABLE_ROOTS
        .iter()
        .any(|(root, _)| path.parent() == Some(assets.join(root).as_path()));
    if !prunable {
        tracing::error!(path = %path.display(), "refused to prune a path outside the compiled caches");
        return false;
    }
    match remove_entry(&path) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "compiled cache entry not pruned");
            false
        }
    }
}

/// The name stem of a model's entries (file stem plus a path tag), and the
/// legacy bare file stem. The tag keeps models sharing a file name (both CLIP
/// towers are `model.onnx`) from sweeping each other's entries.
fn cache_stems(model: &Path) -> (String, String) {
    let legacy = model
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("model")
        .to_string();
    let path_tag = hex::encode(Sha256::digest(model.to_string_lossy().as_bytes()));
    (format!("{legacy}.{}", &path_tag[..8]), legacy)
}

/// Everything that makes a serialized graph valid for exactly one situation.
/// Split out from the digest so the invariant is testable without a model,
/// an ONNX Runtime or a second machine.
pub(crate) struct GraphKeyFactors<'a> {
    pub(crate) model: &'a str,
    pub(crate) model_len: u64,
    pub(crate) model_content: &'a str,
    pub(crate) provider: &'a str,
    pub(crate) opt_level: &'a str,
    pub(crate) runtime: &'a str,
    pub(crate) machine: &'a str,
}

pub(crate) fn digest(factors: &GraphKeyFactors) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "model={}\nlen={}\ncontent={}\nprovider={}\nlevel={}\nruntime={}\nmachine={}\n",
            factors.model,
            factors.model_len,
            factors.model_content,
            factors.provider,
            factors.opt_level,
            factors.runtime,
            factors.machine
        )
        .as_bytes(),
    );
    hex::encode(hasher.finalize())[..KEY_DIGITS].to_string()
}

/// The key factors a running process cannot vary: which model file, which ONNX
/// Runtime, which machine. Held apart from provider and level so the keys this
/// machine can still produce are one cross product away.
struct KeyBasis {
    model: String,
    model_len: u64,
    model_content: String,
    runtime: String,
    machine: String,
}

impl KeyBasis {
    fn for_model(model: &Path) -> Option<Self> {
        let (model_len, _) = file_identity(model)?;
        let model_content = content_identity(model).ok()?;
        Some(Self {
            model: model.to_string_lossy().into_owned(),
            model_len,
            model_content,
            runtime: runtime_identity(),
            machine: machine_identity(),
        })
    }

    fn key(&self, provider: &str, opt_level: &str) -> String {
        digest(&GraphKeyFactors {
            model: &self.model,
            model_len: self.model_len,
            model_content: &self.model_content,
            provider,
            opt_level,
            runtime: &self.runtime,
            machine: &self.machine,
        })
    }

    /// Every key a session on this machine could still ask for. Provider and
    /// level are unreadable from a stored name, so reachability is decided by
    /// producing the whole set and comparing.
    fn producible_keys(&self) -> Vec<String> {
        let levels = crate::runtime::all_optimization_level_labels();
        let mut keys = Vec::with_capacity(levels.len() * 9);
        let providers = crate::runtime::all_provider_labels()
            .map(str::to_string)
            .chain(crate::tensorrt_rtx::key_label());
        for provider in providers {
            for level in &levels {
                keys.push(self.key(&provider, level));
            }
        }
        keys
    }
}

fn file_identity(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs())?;
    Some((metadata.len(), modified))
}

/// A file's content as a key factor: its SHA-256. The digest is kept for each
/// length and modification time the file is seen with, in the process and on
/// disk, so a model is read once per version of its file: an installer writes
/// the same bytes with another modification time, and every compiled engine
/// of that model stays valid. The one model digest of the crate: the cache
/// keys and the provider probes' capability keys both read it.
pub(crate) fn content_identity(path: &Path) -> std::io::Result<String> {
    type Seen = Vec<(PathBuf, u64, u64, String)>;
    static SEEN: Mutex<Seen> = Mutex::new(Vec::new());
    let (len, modified) = file_identity(path).ok_or_else(|| {
        std::io::Error::other(format!(
            "no length or modification time for {}",
            path.display()
        ))
    })?;
    let known = |seen: &Seen| {
        seen.iter()
            .find(|(file, l, m, _)| file == path && *l == len && *m == modified)
            .map(|(.., digest)| digest.clone())
    };
    if let Some(digest) = known(&SEEN.lock().unwrap_or_else(PoisonError::into_inner)) {
        return Ok(digest);
    }
    let stamp = format!("{len} {modified} ");
    let memo = cache_directory(CONTENT_DIGEST_ROOT).map(|directory| {
        let tag = hex::encode(Sha256::digest(path.to_string_lossy().as_bytes()));
        directory.join(format!("{}.sha256", &tag[..KEY_DIGITS]))
    });
    // A torn or foreign memo fails the check and the file is read again.
    let stored = memo
        .as_ref()
        .and_then(|memo| std::fs::read_to_string(memo).ok())
        .and_then(|text| text.strip_prefix(&stamp).map(str::to_string))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let digest = match stored {
        Some(digest) => digest,
        None => {
            let digest = crate::runtime::file_sha256(path, None)?;
            if let Some(memo) = &memo
                && let Err(error) = std::fs::write(memo, format!("{stamp}{digest}"))
            {
                tracing::debug!(memo = %memo.display(), %error, "content digest not kept on disk");
            }
            digest
        }
    };
    SEEN.lock().unwrap_or_else(PoisonError::into_inner).push((
        path.to_path_buf(),
        len,
        modified,
        digest.clone(),
    ));
    Ok(digest)
}

/// The core the process committed, which the NR worker names without the
/// `ORT_DYLIB_PATH` the app publishes.
fn core_dylib() -> Option<PathBuf> {
    crate::runtime::loaded_core_path().or_else(crate::runtime::core_dylib_path)
}

/// Which ONNX Runtime produced the graph: the API version, and the core's
/// bytes, since two patch releases share an API version.
fn runtime_identity() -> String {
    let mut identity = format!("ort-api-{}", ort::MINOR_VERSION);
    if let Some(content) = core_dylib().and_then(|dylib| content_identity(&dylib).ok()) {
        identity.push('/');
        identity.push_str(&content);
    }
    identity
}

/// The host part of the keys where the machine has no name to read.
const UNNAMED_HOST: &str = "unknown-host";

/// Which machine the graph was optimized for: the instruction set (a graph
/// laid out for AVX2 is not servable to a CPU without it), and the host name
/// for what the ISA does not cover (GPU model, driver generation).
fn machine_identity() -> String {
    let identity = format!(
        "{}/{}/{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        host_name().unwrap_or_else(|| UNNAMED_HOST.to_string())
    );
    #[cfg(target_arch = "x86_64")]
    let identity = {
        let mut identity = identity;
        for feature in [
            "fma",
            "avx2",
            "avx512f",
            "avx512bw",
            "avx512vnni",
            "avx512_bf16",
        ] {
            if is_x86_feature_detected(feature) {
                identity.push('/');
                identity.push_str(feature);
            }
        }
        identity
    };
    identity
}

#[cfg(target_arch = "x86_64")]
fn is_x86_feature_detected(feature: &str) -> bool {
    match feature {
        "fma" => std::arch::is_x86_feature_detected!("fma"),
        "avx2" => std::arch::is_x86_feature_detected!("avx2"),
        "avx512f" => std::arch::is_x86_feature_detected!("avx512f"),
        "avx512bw" => std::arch::is_x86_feature_detected!("avx512bw"),
        "avx512vnni" => std::arch::is_x86_feature_detected!("avx512vnni"),
        "avx512_bf16" => std::arch::is_x86_feature_detected!("avx512bf16"),
        _ => false,
    }
}

/// What names this machine, the same at every launch: Windows sets
/// `COMPUTERNAME` for every process; Linux reads the static host name, else
/// the kernel's, never a shell's `HOSTNAME`, which a terminal exports and a
/// desktop launcher does not. macOS renames the host after the network it
/// joins, so a Mac is [`UNNAMED_HOST`]. `None` when the name cannot be read.
fn host_name() -> Option<String> {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(target_os = "linux")]
    let name = ["/etc/hostname", "/proc/sys/kernel/hostname"]
        .into_iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .find(|name| !name.trim().is_empty());
    #[cfg(not(any(windows, target_os = "linux")))]
    let name = Some(UNNAMED_HOST.to_string());
    name.map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
}

/// Whether the runtime and machine identities resolve. Without them every
/// stored key looks unreachable, so retention must not evict; keying still
/// works.
fn identity_is_determinate() -> bool {
    core_dylib()
        .and_then(|dylib| content_identity(&dylib).ok())
        .is_some()
        && host_name().is_some()
}

#[cfg(test)]
#[path = "optimized_graph_cache_tests.rs"]
mod tests;
