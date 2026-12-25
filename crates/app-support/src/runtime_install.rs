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

//! Ownership of the ONNX Runtime flavours on disk: layout, inventory,
//! staging, and the boot-time promotion transaction.
//!
//! Every flavour lives in its own directory under `<runtime>/`, never a shared
//! root: a running process maps the core it loaded, and Windows refuses to
//! write or delete a mapped file (`ERROR_SHARING_VIOLATION`). Installs
//! therefore never touch an active directory — they build a complete,
//! verified set under `<runtime>/.pending/<flavour>/` and stop there. The
//! promotion happens at the next start, before ORT is initialised, through a
//! rename sequence that always leaves either a complete active set or a
//! complete rollback.
//!
//! The flat `<runtime>/onnxruntime.*` layout of older installs is read as a
//! legacy fallback and is never written, migrated or deleted here.
//!
//! Installs start only from the System Check and Settings (the
//! `download_*_runtime` commands of app-commands-workflow `settings.rs`); the
//! promotion runs from `runtime_setup::configure_onnxruntime_runtime`.

use redlnx_ml::ORT_DYLIB_FILE;
use std::fs;
use std::path::{Path, PathBuf};

use crate::app_paths::default_runtime_assets_dir;
use crate::command_support::security_block::{self, Feature};
use crate::runtime_download::ProgressSink;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::runtime_download::{ArchiveSpec, InstallPhase, InstallProgress};

/// Staged sets waiting for the next start.
const PENDING_ROOT: &str = ".pending";
/// Written last into every set an install stages.
const MANIFEST_FILE: &str = "runtime-manifest.txt";
/// The previous active set during a promotion, and the recovery source when a
/// promotion is interrupted.
const ROLLBACK_ROOT: &str = ".rollback";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeFlavour {
    Cuda,
    /// AMD: on Linux the core with MIGraphX and WebGPU behind it; on Windows
    /// AMD's plugin, fetched through Windows ML, registered into the
    /// DirectML core as TensorRT-RTX is into CUDA's.
    MiGraphX,
    WebGpu,
    DirectMl,
    /// The TensorRT-RTX plugin: no core of its own, it registers into the
    /// CUDA one.
    TensorRtRtx,
}

impl RuntimeFlavour {
    /// Directory name and wire identifier. `directml` keeps the name the
    /// existing installs already use.
    pub fn id(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::MiGraphX if cfg!(target_os = "windows") => redlnx_ml::migraphx::PLUGIN_DIR,
            Self::MiGraphX => "migraphx",
            Self::WebGpu => "webgpu",
            Self::DirectMl => "directml",
            Self::TensorRtRtx => redlnx_ml::tensorrt_rtx::PLUGIN_DIR,
        }
    }

    /// The engine id used by the saved order and the provider chain. WebGPU is
    /// `vulkan` there; this is the only place mapping the two names.
    pub fn engine_id(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::MiGraphX => "migraphx",
            Self::WebGpu => "vulkan",
            Self::DirectMl => "directml",
            Self::TensorRtRtx => redlnx_ml::tensorrt_rtx::PLUGIN_DIR,
        }
    }

    pub fn from_engine_id(engine: &str) -> Option<Self> {
        match engine.trim().to_ascii_lowercase().as_str() {
            "cuda" => Some(Self::Cuda),
            "migraphx" | redlnx_ml::migraphx::PLUGIN_DIR => Some(Self::MiGraphX),
            "vulkan" | "webgpu" => Some(Self::WebGpu),
            "directml" => Some(Self::DirectMl),
            redlnx_ml::tensorrt_rtx::PLUGIN_DIR => Some(Self::TensorRtRtx),
            _ => None,
        }
    }

    /// The flavour is an ONNX Runtime core a process can load.
    pub fn carries_core(self) -> bool {
        match self {
            Self::TensorRtRtx => false,
            Self::MiGraphX => !cfg!(target_os = "windows"),
            _ => true,
        }
    }

    /// Every file that must be present for the flavour to be worth loading.
    /// Anything short of the full list is an incomplete install: the core
    /// would load and the provider would then fail to register, which reads
    /// to the user as a silent CPU fallback.
    #[cfg(target_os = "windows")]
    pub fn required_files(self) -> &'static [&'static str] {
        match self {
            Self::Cuda => &[
                "onnxruntime.dll",
                "onnxruntime_providers_shared.dll",
                "onnxruntime_providers_cuda.dll",
            ],
            // The Dawn that ORT 1.31 builds with loads only `dxcompiler.dll`,
            // not `dxil.dll`.
            Self::WebGpu => &["onnxruntime.dll", "webgpu_dawn.dll", "dxcompiler.dll"],
            // DirectML is statically compiled into the core dylib, so the
            // flavour is the pair: the DML-enabled core and the DML runtime.
            Self::DirectMl => &["onnxruntime.dll", "DirectML.dll"],
            // The copied AMD package, named by its manifest.
            Self::MiGraphX => &[redlnx_ml::migraphx::PLUGIN_MANIFEST],
            Self::TensorRtRtx => &[
                redlnx_ml::tensorrt_rtx::PLUGIN_FILE,
                "tensorrt_rtx_1_7.dll",
                "tensorrt_onnxparser_rtx_1_7.dll",
            ],
        }
    }

    #[cfg(target_os = "linux")]
    pub fn required_files(self) -> &'static [&'static str] {
        match self {
            Self::Cuda => {
                const FILES: [&str; 8] = {
                    let [cublas_lt, cublas, curand, cudart, cudnn] = LINUX_CUDA_SONAMES;
                    [
                        "libonnxruntime.so",
                        "libonnxruntime_providers_shared.so",
                        "libonnxruntime_providers_cuda.so",
                        cublas_lt,
                        cublas,
                        curand,
                        cudart,
                        cudnn,
                    ]
                };
                &FILES
            }
            // The package ships no `libonnxruntime_providers_webgpu.so`: the
            // EP is linked into the core, and whether it is there is a
            // question for `runtime_capability`, not for a file listing.
            Self::WebGpu => &["libonnxruntime.so", "libonnxruntime_providers_shared.so"],
            // The core, its MIGraphX provider and the ROCm libraries the
            // bundle carries beside them.
            Self::MiGraphX => &[
                "libonnxruntime.so",
                "libonnxruntime_providers_shared.so",
                "libonnxruntime_providers_migraphx.so",
                "libmigraphx_gpu.so.2014000",
                "libamdhip64.so.7",
                "librocblas.so.5",
            ],
            Self::DirectMl | Self::TensorRtRtx => &[],
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    pub fn required_files(self) -> &'static [&'static str] {
        &[]
    }
}

/// The flavours this platform can install. macOS is empty on purpose: CoreML
/// ships with the operating system and has no downloadable runtime.
pub fn supported_flavours() -> &'static [RuntimeFlavour] {
    #[cfg(target_os = "windows")]
    {
        &[
            RuntimeFlavour::Cuda,
            RuntimeFlavour::WebGpu,
            RuntimeFlavour::DirectMl,
            RuntimeFlavour::TensorRtRtx,
            RuntimeFlavour::MiGraphX,
        ]
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        &[
            RuntimeFlavour::Cuda,
            RuntimeFlavour::MiGraphX,
            RuntimeFlavour::WebGpu,
        ]
    }
    // The CUDA and MIGraphX packages hold x86-64 libraries alone.
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        &[RuntimeFlavour::WebGpu]
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        &[]
    }
}

pub fn runtime_root() -> PathBuf {
    default_runtime_assets_dir()
}

pub fn flavour_dir(root: &Path, flavour: RuntimeFlavour) -> PathBuf {
    root.join(flavour.id())
}

pub fn pending_dir(root: &Path, flavour: RuntimeFlavour) -> PathBuf {
    root.join(PENDING_ROOT).join(flavour.id())
}

fn rollback_dir(root: &Path, flavour: RuntimeFlavour) -> PathBuf {
    root.join(ROLLBACK_ROOT).join(flavour.id())
}

pub fn downloads_dir(root: &Path) -> PathBuf {
    root.join("downloads")
}

/// The legacy flat core, when an older install left one. Read-only: nothing
/// in this module ever writes or removes it.
pub fn legacy_core(root: &Path) -> Option<PathBuf> {
    let candidate = root.join(ORT_DYLIB_FILE);
    candidate.is_file().then_some(candidate)
}

/// Whether `dir` is a complete install of the flavour its own name announces.
/// The core resolver hands out directories, not flavours; the layout is this
/// module's, so the mapping back from a directory name lives here too.
pub fn dir_is_complete(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .and_then(flavour_from_id)
        .filter(|flavour| flavour.carries_core())
        .is_some_and(|flavour| is_complete(dir, flavour))
}

fn flavour_from_id(id: &str) -> Option<RuntimeFlavour> {
    supported_flavours()
        .iter()
        .copied()
        .find(|flavour| flavour.id() == id)
}

pub fn is_complete(dir: &Path, flavour: RuntimeFlavour) -> bool {
    let required = flavour.required_files();
    !required.is_empty() && required.iter().all(|file| dir.join(file).is_file())
}

fn missing_files(dir: &Path, flavour: RuntimeFlavour) -> Vec<&'static str> {
    flavour
        .required_files()
        .iter()
        .copied()
        .filter(|file| !dir.join(file).is_file())
        .collect()
}

#[derive(Clone, Debug)]
pub struct FlavourState {
    pub flavour: RuntimeFlavour,
    /// A complete set is active in `<runtime>/<flavour>/`.
    pub installed: bool,
    /// A complete set is staged and takes effect at the next start.
    pub pending: bool,
    /// The active set RedLnx installed lost files (its manifest is still
    /// there) and nothing is staged to replace it: Repair installs it again.
    pub damaged: bool,
    pub core_path: Option<PathBuf>,
}

/// The single disk scan of the installed and pending flavours, shared by the
/// status payload and the core pick so they agree.
#[derive(Clone, Debug)]
pub struct RuntimeInventory {
    pub root: PathBuf,
    pub flavours: Vec<FlavourState>,
    pub legacy_core: Option<PathBuf>,
}

impl RuntimeInventory {
    pub fn scan() -> Self {
        Self::scan_at(&runtime_root())
    }

    pub fn scan_at(root: &Path) -> Self {
        let flavours = supported_flavours()
            .iter()
            .map(|&flavour| {
                let active = flavour_dir(root, flavour);
                // A core too old for the binding is never loaded: the flavour
                // reads as missing, so Settings offers its reinstall.
                let installed = is_complete(&active, flavour)
                    && (!flavour.carries_core()
                        || redlnx_ml::stale_core_minor(&active.join(ORT_DYLIB_FILE)).is_none());
                let pending = is_complete(&pending_dir(root, flavour), flavour);
                FlavourState {
                    flavour,
                    installed,
                    pending,
                    damaged: !pending
                        && !is_complete(&active, flavour)
                        && active.join(MANIFEST_FILE).is_file(),
                    core_path: (installed && flavour.carries_core())
                        .then(|| active.join(ORT_DYLIB_FILE)),
                }
            })
            .collect();
        Self {
            root: root.to_path_buf(),
            flavours,
            legacy_core: legacy_core(root),
        }
    }

    pub fn state(&self, flavour: RuntimeFlavour) -> Option<&FlavourState> {
        self.flavours.iter().find(|state| state.flavour == flavour)
    }

    pub fn installed(&self, flavour: RuntimeFlavour) -> bool {
        self.state(flavour).is_some_and(|state| state.installed)
    }

    pub fn pending(&self, flavour: RuntimeFlavour) -> bool {
        self.state(flavour).is_some_and(|state| state.pending)
    }

    pub fn damaged(&self, flavour: RuntimeFlavour) -> bool {
        self.state(flavour).is_some_and(|state| state.damaged)
    }

    pub fn core_path(&self, flavour: RuntimeFlavour) -> Option<PathBuf> {
        self.state(flavour)
            .and_then(|state| state.core_path.clone())
    }
}

/// Empty the staging directory for `flavour` and hand it back. Anything a
/// previous interrupted run left there is discarded: a staged set is only
/// worth keeping once it has been verified whole.
pub fn begin_staging(root: &Path, flavour: RuntimeFlavour) -> Result<PathBuf, String> {
    let staging = pending_dir(root, flavour);
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|error| {
            io_failure(
                flavour,
                "Failed to clear the staged runtime",
                &staging,
                error,
            )
        })?;
    }
    fs::create_dir_all(&staging).map_err(|error| {
        io_failure(
            flavour,
            "Failed to create the staged runtime",
            &staging,
            error,
        )
    })?;
    Ok(staging)
}

/// The message for an I/O failure on `path` while installing `flavour`,
/// listed when a security product or an OS policy refused it.
fn io_failure(flavour: RuntimeFlavour, action: &str, path: &Path, error: std::io::Error) -> String {
    security_block::record(Feature::Runtime, Some(flavour.engine_id()), path, &error);
    format!("{action} {}: {error}", path.display())
}

/// Verify the staged set and leave it as the pending install. A set that is
/// not whole is removed rather than left to be promoted at the next start.
pub fn finish_staging(root: &Path, flavour: RuntimeFlavour) -> Result<(), String> {
    let staging = pending_dir(root, flavour);
    let missing = missing_files(&staging, flavour);
    if !missing.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "The {} runtime package is incomplete: {} missing. Nothing was staged, so the \
             installed runtime is untouched — retry the download.",
            flavour.id(),
            missing.join(", ")
        ));
    }
    if let Some(minor) = flavour
        .carries_core()
        .then(|| redlnx_ml::stale_core_minor(&staging.join(ORT_DYLIB_FILE)))
        .flatten()
    {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "The {} runtime package carries ONNX Runtime 1.{minor}, older than the 1.{} this \
             build needs. Nothing was staged, so the installed runtime is untouched.",
            flavour.id(),
            redlnx_ml::ORT_API_MINOR
        ));
    }
    if let Some(gap) = capability_gap(&staging, flavour) {
        let _ = fs::remove_dir_all(&staging);
        tracing::warn!(
            flavour = flavour.id(),
            reason = gap,
            "staged ONNX Runtime rejected: the core cannot register its provider"
        );
        return Err(format!(
            "The {} runtime package cannot register its provider: {gap}. Nothing was staged, so \
             the installed runtime is untouched.",
            flavour.id()
        ));
    }
    write_manifest(&staging)
        .map_err(|error| format!("Failed to write the runtime manifest: {error}"))?;
    Ok(())
}

/// Why a staged set must not be promoted, when the files alone cannot say.
/// Runs once per install, on the staging gate: it reads the whole core.
#[cfg(target_os = "linux")]
fn capability_gap(dir: &Path, flavour: RuntimeFlavour) -> Option<&'static str> {
    let missing_ep = flavour == RuntimeFlavour::WebGpu
        && !crate::runtime_capability::core_registers_webgpu(&dir.join(ORT_DYLIB_FILE));
    missing_ep.then_some("the core exposes no WebGPU provider factory")
}

#[cfg(not(target_os = "linux"))]
fn capability_gap(_dir: &Path, _flavour: RuntimeFlavour) -> Option<&'static str> {
    None
}

/// Promote every verified pending set, recovering first from an interrupted
/// promotion. Returns the flavours that became active.
///
/// Must run before anything resolves a core dylib: a promotion that lands
/// after `initialize_onnxruntime` would move files the process has already
/// mapped.
pub fn apply_pending_installs(root: &Path) -> Vec<RuntimeFlavour> {
    let mut applied = Vec::new();
    for &flavour in supported_flavours() {
        if let Err(error) = recover_interrupted(root, flavour) {
            tracing::error!(flavour = flavour.id(), %error, "runtime rollback recovery failed");
            continue;
        }
        match promote_pending(root, flavour) {
            Ok(true) => {
                tracing::info!(
                    flavour = flavour.id(),
                    dir = %flavour_dir(root, flavour).display(),
                    "staged ONNX Runtime promoted"
                );
                applied.push(flavour);
            }
            Ok(false) => {}
            Err(error) => {
                tracing::error!(flavour = flavour.id(), %error, "staged ONNX Runtime not promoted")
            }
        }
    }
    let _ = prune_empty(root.join(PENDING_ROOT));
    let _ = prune_empty(root.join(ROLLBACK_ROOT));
    applied
}

/// Finish a promotion that a crash cut in half. A rollback directory exists
/// only between the two renames below, so its presence means exactly one of:
/// the active set was already replaced (keep it, drop the rollback), or it was
/// moved aside and never replaced (restore it).
fn recover_interrupted(root: &Path, flavour: RuntimeFlavour) -> Result<(), String> {
    let rollback = rollback_dir(root, flavour);
    if !rollback.is_dir() {
        return Ok(());
    }
    let active = flavour_dir(root, flavour);
    if is_complete(&active, flavour) {
        fs::remove_dir_all(&rollback)
            .map_err(|error| format!("Failed to drop {}: {error}", rollback.display()))?;
        return Ok(());
    }
    if active.exists() {
        fs::remove_dir_all(&active).map_err(|error| {
            format!(
                "Failed to clear the incomplete {}: {error}",
                active.display()
            )
        })?;
    }
    fs::rename(&rollback, &active).map_err(|error| {
        format!(
            "Failed to restore {} from {}: {error}",
            active.display(),
            rollback.display()
        )
    })?;
    tracing::warn!(
        flavour = flavour.id(),
        "restored the previous ONNX Runtime after an interrupted promotion"
    );
    Ok(())
}

fn promote_pending(root: &Path, flavour: RuntimeFlavour) -> Result<bool, String> {
    let pending = pending_dir(root, flavour);
    if !is_complete(&pending, flavour) {
        return Ok(false);
    }
    let active = flavour_dir(root, flavour);
    let rollback = rollback_dir(root, flavour);
    if let Some(parent) = rollback.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
    }
    if rollback.exists() {
        fs::remove_dir_all(&rollback)
            .map_err(|error| format!("Failed to drop {}: {error}", rollback.display()))?;
    }
    let had_active = active.exists();
    if had_active {
        fs::rename(&active, &rollback)
            .map_err(|error| format!("Failed to move {} aside: {error}", active.display()))?;
    }
    if let Err(error) = fs::rename(&pending, &active) {
        if had_active {
            let _ = fs::rename(&rollback, &active);
        }
        return Err(format!("Failed to activate {}: {error}", pending.display()));
    }
    if !is_complete(&active, flavour) {
        let _ = fs::remove_dir_all(&active);
        if had_active {
            let _ = fs::rename(&rollback, &active);
        }
        return Err(format!(
            "The promoted {} runtime is incomplete; the previous one was restored",
            flavour.id()
        ));
    }
    if rollback.exists() {
        let _ = fs::remove_dir_all(&rollback);
    }
    Ok(true)
}

fn prune_empty(dir: PathBuf) -> std::io::Result<()> {
    if dir.is_dir() && fs::read_dir(&dir)?.next().is_none() {
        fs::remove_dir(&dir)?;
    }
    Ok(())
}

fn write_manifest(dir: &Path) -> std::io::Result<()> {
    use std::io::Write;

    let mut rows = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            rows.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    rows.sort();
    let mut output = fs::File::create(dir.join(MANIFEST_FILE))?;
    for row in rows {
        writeln!(output, "{row}")?;
    }
    Ok(())
}

/// What one install gesture did.
pub struct InstallOutcome {
    pub downloaded: bool,
    pub staged_files: usize,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Hosted assets. Product defaults are RedLnx-owned release URLs with pinned
// hashes, all in `runtime_defaults`.
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
use crate::runtime_defaults::{
    LINUX_AARCH64_WEBGPU_ORT, LINUX_CUDA_LIBS, LINUX_CUDA_ORT, LINUX_CUDA_SONAMES,
    LINUX_MIGRAPHX_ORT, LINUX_WEBGPU_ORT, PinnedArchive,
};
#[cfg(target_os = "windows")]
use crate::runtime_defaults::{
    WINDOWS_CUDA_LIBS, WINDOWS_CUDA_ORT, WINDOWS_DIRECTML_ORT, WINDOWS_TENSORRT_RTX,
    WINDOWS_WEBGPU_ORT, WINDOWS_WINML_CATALOG,
};
#[cfg(target_os = "windows")]
const CUDA_DLL_PREFIXES: [&str; 8] = [
    "cublas", "cudart", "cudnn", "cufft", "curand", "cusparse", "nvrtc", "zlibwapi",
];
#[cfg(target_os = "windows")]
const MSVC_DLL_NAMES: [&str; 4] = [
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "concrt140.dll",
];

/// Unpack whitelist for the Linux archives. `libnvrtc` is in it because cuDNN
/// dlopens it for its runtime-compiled engines.
#[cfg(target_os = "linux")]
const LINUX_CUDA_LIB_PREFIXES: [&str; 6] = [
    "libcublas",
    "libcudart",
    "libcudnn",
    "libcufft",
    "libcurand",
    "libnvrtc",
];

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// Download and stage `flavour`. Nothing outside `<runtime>/.pending/` and the
/// download cache is written, so this is safe while the app has a core mapped.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn install_flavour(
    root: &Path,
    flavour: RuntimeFlavour,
    progress: ProgressSink<'_>,
) -> Result<InstallOutcome, String> {
    // A new attempt: a block listed for an earlier one is reported again if it recurs.
    security_block::take(Feature::Runtime, Some(flavour.engine_id()));
    let cache = downloads_dir(root);
    fs::create_dir_all(&cache)
        .map_err(|error| format!("Failed to create the runtime download cache: {error}"))?;
    let staging = begin_staging(root, flavour)?;

    let packages = flavour_packages(flavour)?;
    let mut downloaded = false;
    let mut staged_files = 0usize;
    for (index, package) in packages.iter().enumerate() {
        let spec = ArchiveSpec {
            url: &package.url,
            archive_name: &package.archive_name,
            label: &package.label,
            expected_sha256: Some(package.sha256.as_str()),
            expected_size: Some(package.bytes),
            host_locked: true,
            flavour: Some(flavour.id()),
            package_index: index + 1,
            package_count: packages.len(),
        };
        let fetched =
            redlnx_ml::download::fetch_pinned(&spec, &cache, progress, None).map_err(|error| {
                if let Some(path) = error.path() {
                    security_block::record(
                        Feature::Runtime,
                        Some(flavour.engine_id()),
                        path,
                        &error,
                    );
                }
                error.to_string()
            })?;
        downloaded |= fetched.downloaded;
        progress(InstallProgress {
            artifact: package.archive_name.clone(),
            flavour: Some(flavour.id().to_string()),
            phase: InstallPhase::Extract,
            bytes: 0,
            total: 0,
            bytes_per_second: 0,
            package_index: index + 1,
            package_count: packages.len(),
        });
        staged_files += extract_package(&fetched.path, &staging, package.kind, flavour)?;
    }
    // Windows: the catalog just staged fetches AMD's plugin beside itself.
    if cfg!(target_os = "windows") && flavour == RuntimeFlavour::MiGraphX {
        crate::winml_plugin::fetch_into(&staging)?;
    }

    finish_staging(root, flavour)?;
    // The staged set is verified whole: its archives are not read again, and
    // a reinstall downloads them anew.
    for package in &packages {
        let archive = cache.join(&package.archive_name);
        if let Err(error) = fs::remove_file(&archive) {
            tracing::warn!(archive = %archive.display(), %error, "installed runtime archive not removed");
        }
    }
    progress(InstallProgress {
        artifact: flavour.id().to_string(),
        flavour: Some(flavour.id().to_string()),
        phase: InstallPhase::Pending,
        bytes: 0,
        total: 0,
        bytes_per_second: 0,
        package_index: packages.len(),
        package_count: packages.len(),
    });

    Ok(InstallOutcome {
        downloaded,
        staged_files,
        notes: vec![format!(
            "Staged {staged_files} files for the {} runtime. Restart RedLnx to load it: the \
             ONNX Runtime core is chosen once at startup.",
            flavour.id()
        )],
    })
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn install_flavour(
    _root: &Path,
    _flavour: RuntimeFlavour,
    _progress: ProgressSink<'_>,
) -> Result<InstallOutcome, String> {
    Err("Downloadable ONNX Runtime flavours are not available on this platform".to_string())
}

/// The bytes an install of `flavour` downloads. `None` where part of it is
/// not pinned here: on Windows, AMD's plugin comes through Windows ML's
/// catalog.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn download_bytes(flavour: RuntimeFlavour) -> Option<u64> {
    if cfg!(target_os = "windows") && flavour == RuntimeFlavour::MiGraphX {
        return None;
    }
    let packages = flavour_packages(flavour).ok()?;
    Some(packages.iter().map(|package| package.bytes).sum())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn download_bytes(_flavour: RuntimeFlavour) -> Option<u64> {
    None
}

/// Which whitelist an archive is unpacked through.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
enum PackageKind {
    /// An ONNX Runtime distribution: core dylib, providers, their sidecars.
    OrtRuntime,
    /// A vendor bundle: CUDA/cuDNN user-space libraries.
    VendorLibs,
    /// The TensorRT-RTX plugin, its runtime and their notices.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    TensorRtRtx,
    /// Windows ML's provider catalog and its licence.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    WinMlCatalog,
    /// The Linux MIGraphX core with AMD's ROCm libraries and their kernel
    /// directories, unpacked keeping its layout.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    RocmBundle,
}

#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
struct Package {
    url: String,
    archive_name: String,
    label: String,
    sha256: String,
    bytes: u64,
    kind: PackageKind,
}

#[cfg(target_os = "windows")]
fn flavour_packages(flavour: RuntimeFlavour) -> Result<Vec<Package>, String> {
    let packages = match flavour {
        RuntimeFlavour::Cuda => {
            let mut packages = vec![Package {
                archive_name: WINDOWS_CUDA_ORT.archive.to_string(),
                url: WINDOWS_CUDA_ORT.url.to_string(),
                label: "ONNX Runtime CUDA package".to_string(),
                sha256: WINDOWS_CUDA_ORT.sha256.to_string(),
                bytes: WINDOWS_CUDA_ORT.bytes,
                kind: PackageKind::OrtRuntime,
            }];
            for bundle in &WINDOWS_CUDA_LIBS {
                packages.push(Package {
                    archive_name: bundle.archive.to_string(),
                    url: bundle.url.to_string(),
                    label: "CUDA runtime bundle".to_string(),
                    sha256: bundle.sha256.to_string(),
                    bytes: bundle.bytes,
                    kind: PackageKind::VendorLibs,
                });
            }
            packages
        }
        RuntimeFlavour::WebGpu => vec![Package {
            archive_name: WINDOWS_WEBGPU_ORT.archive.to_string(),
            url: WINDOWS_WEBGPU_ORT.url.to_string(),
            label: "Windows WebGPU/Vulkan runtime".to_string(),
            sha256: WINDOWS_WEBGPU_ORT.sha256.to_string(),
            bytes: WINDOWS_WEBGPU_ORT.bytes,
            kind: PackageKind::OrtRuntime,
        }],
        RuntimeFlavour::DirectMl => vec![Package {
            archive_name: WINDOWS_DIRECTML_ORT.archive.to_string(),
            url: WINDOWS_DIRECTML_ORT.url.to_string(),
            label: "DirectML ONNX Runtime".to_string(),
            sha256: WINDOWS_DIRECTML_ORT.sha256.to_string(),
            bytes: WINDOWS_DIRECTML_ORT.bytes,
            kind: PackageKind::OrtRuntime,
        }],
        RuntimeFlavour::TensorRtRtx => vec![Package {
            archive_name: WINDOWS_TENSORRT_RTX.archive.to_string(),
            url: WINDOWS_TENSORRT_RTX.url.to_string(),
            label: "TensorRT-RTX plugin".to_string(),
            sha256: WINDOWS_TENSORRT_RTX.sha256.to_string(),
            bytes: WINDOWS_TENSORRT_RTX.bytes,
            kind: PackageKind::TensorRtRtx,
        }],
        // The catalog component only: `install_flavour` then fetches AMD's
        // plugin through it.
        RuntimeFlavour::MiGraphX => vec![Package {
            archive_name: WINDOWS_WINML_CATALOG.archive.to_string(),
            url: WINDOWS_WINML_CATALOG.url.to_string(),
            label: "Windows ML provider catalog".to_string(),
            sha256: WINDOWS_WINML_CATALOG.sha256.to_string(),
            bytes: WINDOWS_WINML_CATALOG.bytes,
            kind: PackageKind::WinMlCatalog,
        }],
    };
    Ok(packages)
}

#[cfg(target_os = "linux")]
fn flavour_packages(flavour: RuntimeFlavour) -> Result<Vec<Package>, String> {
    let webgpu = if cfg!(target_arch = "aarch64") {
        &LINUX_AARCH64_WEBGPU_ORT
    } else {
        &LINUX_WEBGPU_ORT
    };
    let packages = match flavour {
        RuntimeFlavour::Cuda | RuntimeFlavour::MiGraphX if cfg!(target_arch = "aarch64") => {
            return Err(format!("{} is an x86-64 runtime flavour", flavour.id()));
        }
        // The first archive is the CUDA-flavoured ONNX Runtime; the others
        // are the CUDA and cuDNN user-space libraries it links against.
        RuntimeFlavour::Cuda => std::iter::once(&LINUX_CUDA_ORT)
            .chain(&LINUX_CUDA_LIBS)
            .enumerate()
            .map(|(index, bundle): (usize, &PinnedArchive)| Package {
                archive_name: bundle.archive.to_string(),
                url: bundle.url.to_string(),
                label: "Linux CUDA runtime bundle".to_string(),
                sha256: bundle.sha256.to_string(),
                bytes: bundle.bytes,
                kind: if index == 0 {
                    PackageKind::OrtRuntime
                } else {
                    PackageKind::VendorLibs
                },
            })
            .collect(),
        RuntimeFlavour::WebGpu => vec![Package {
            archive_name: webgpu.archive.to_string(),
            url: webgpu.url.to_string(),
            label: "Linux WebGPU/Vulkan runtime".to_string(),
            sha256: webgpu.sha256.to_string(),
            bytes: webgpu.bytes,
            kind: PackageKind::OrtRuntime,
        }],
        RuntimeFlavour::MiGraphX => vec![Package {
            archive_name: LINUX_MIGRAPHX_ORT.archive.to_string(),
            url: LINUX_MIGRAPHX_ORT.url.to_string(),
            label: "Linux MIGraphX runtime".to_string(),
            sha256: LINUX_MIGRAPHX_ORT.sha256.to_string(),
            bytes: LINUX_MIGRAPHX_ORT.bytes,
            kind: PackageKind::RocmBundle,
        }],
        RuntimeFlavour::DirectMl | RuntimeFlavour::TensorRtRtx => {
            return Err(format!(
                "{} is a Windows-only runtime flavour",
                flavour.id()
            ));
        }
    };
    Ok(packages)
}

#[cfg(target_os = "windows")]
fn extract_package(
    archive_path: &Path,
    staging: &Path,
    kind: PackageKind,
    flavour: RuntimeFlavour,
) -> Result<usize, String> {
    use std::io::copy;
    use zip::ZipArchive;

    let archive_file = fs::File::open(archive_path)
        .map_err(|error| io_failure(flavour, "Failed to open", archive_path, error))?;
    let mut archive = ZipArchive::new(archive_file)
        .map_err(|error| format!("Failed to read {}: {error}", archive_path.display()))?;

    let mut extracted = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Failed to read a runtime archive entry: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|error| format!("Failed to read a runtime archive entry name: {error}"))?;
        let Some(file_name) = Path::new(&*entry_name)
            .file_name()
            .and_then(|value| value.to_str())
        else {
            continue;
        };
        let lower = file_name.to_ascii_lowercase();
        let wanted = match kind {
            PackageKind::OrtRuntime => is_ort_runtime_asset(&lower),
            PackageKind::VendorLibs => is_vendor_lib_asset(&lower),
            PackageKind::TensorRtRtx => is_tensorrt_rtx_asset(&lower),
            PackageKind::WinMlCatalog => {
                lower == crate::winml_plugin::CATALOG_DLL.to_ascii_lowercase()
                    || lower.ends_with("-license.txt")
            }
            PackageKind::RocmBundle => false,
        };
        if !wanted {
            continue;
        }
        let destination = staging.join(file_name);
        let mut output = fs::File::create(&destination)
            .map_err(|error| io_failure(flavour, "Failed to write", &destination, error))?;
        copy(&mut entry, &mut output)
            .map_err(|error| io_failure(flavour, "Failed to extract", &destination, error))?;
        extracted += 1;
    }
    Ok(extracted)
}

#[cfg(target_os = "windows")]
fn is_ort_runtime_asset(lower_name: &str) -> bool {
    (lower_name.ends_with(".dll") && lower_name.starts_with("onnxruntime"))
        || lower_name == "directml.dll"
        || lower_name == "webgpu_dawn.dll"
        || lower_name == "dxcompiler.dll"
        || lower_name == "tint.dll"
        || is_runtime_metadata(lower_name)
}

#[cfg(target_os = "windows")]
fn is_vendor_lib_asset(lower_name: &str) -> bool {
    let is_dll = lower_name.ends_with(".dll")
        && (CUDA_DLL_PREFIXES
            .iter()
            .any(|prefix| lower_name.starts_with(prefix))
            || MSVC_DLL_NAMES.contains(&lower_name));
    is_dll || lower_name.starts_with("nvidia-") || is_runtime_metadata(lower_name)
}

/// The plugin, the TensorRT-RTX libraries, the CUDA runtime they were built
/// with, and NVIDIA's notices (`TRTRTX_*.txt`).
#[cfg(target_os = "windows")]
fn is_tensorrt_rtx_asset(lower_name: &str) -> bool {
    let is_dll = lower_name.ends_with(".dll")
        && (lower_name.starts_with("tensorrt")
            || lower_name.starts_with("onnxruntime_providers_nv_tensorrt_rtx")
            || lower_name.starts_with("cudart64"));
    is_dll || lower_name.starts_with("trtrtx_") || is_runtime_metadata(lower_name)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn is_runtime_metadata(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "license"
            | "notice.txt"
            | "thirdpartynotices.txt"
            | "version_number"
            | "runtime-manifest.txt"
            | "redlnx-runtime-package.json"
    ) || lower_name.ends_with("license.txt")
}

#[cfg(target_os = "linux")]
fn extract_package(
    archive_path: &Path,
    staging: &Path,
    kind: PackageKind,
    flavour: RuntimeFlavour,
) -> Result<usize, String> {
    let archive_file = fs::File::open(archive_path)
        .map_err(|error| io_failure(flavour, "Failed to open", archive_path, error))?;
    let decoder = zstd::stream::read::Decoder::new(archive_file)
        .map_err(|error| format!("Failed to read the zstd runtime archive: {error}"))?;
    let mut archive = tar::Archive::new(decoder);
    let mut extracted = 0usize;

    let entries = archive
        .entries()
        .map_err(|error| format!("Failed to inspect the runtime archive: {error}"))?;
    for entry in entries {
        let mut entry =
            entry.map_err(|error| format!("Failed to read a runtime archive entry: {error}"))?;
        if entry.header().entry_type().is_dir() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|error| format!("Failed to read a runtime archive path: {error}"))?
            .into_owned();
        let Some(file_name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let relative = if kind == PackageKind::RocmBundle {
            match rocm_bundle_path(&path) {
                Some(relative) => relative,
                None => continue,
            }
        } else if is_linux_runtime_asset(&file_name.to_ascii_lowercase()) {
            PathBuf::from(file_name)
        } else {
            continue;
        };
        let destination = staging.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| io_failure(flavour, "Failed to create", parent, error))?;
        }
        if destination.exists() || destination.is_symlink() {
            fs::remove_file(&destination)
                .map_err(|error| io_failure(flavour, "Failed to replace", &destination, error))?;
        }
        entry
            .unpack(&destination)
            .map_err(|error| io_failure(flavour, "Failed to extract", &destination, error))?;
        extracted += 1;
    }
    Ok(extracted)
}

/// Where an entry of the AMD bundle lands, relative to the flavour directory:
/// its libraries at the top, rocBLAS's and hipBLASLt's kernels in the
/// `library` directory each finds beside itself, the notices in `licenses`.
/// The archive's top directory is dropped; anything leaving the flavour
/// directory or outside those places is not unpacked.
#[cfg(target_os = "linux")]
fn rocm_bundle_path(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let parts: Vec<&str> = path
        .components()
        .skip(1)
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let wanted = match parts.as_slice() {
        [file] => file.starts_with("lib") || is_runtime_metadata(&file.to_ascii_lowercase()),
        ["rocblas" | "hipblaslt", "library", _] | ["licenses", _] => true,
        _ => false,
    };
    wanted.then(|| parts.iter().collect())
}

#[cfg(target_os = "linux")]
fn is_linux_runtime_asset(lower_name: &str) -> bool {
    lower_name.starts_with("libonnxruntime")
        || LINUX_CUDA_LIB_PREFIXES
            .iter()
            .any(|prefix| lower_name.starts_with(prefix))
        || lower_name.starts_with("nvidia-")
        || is_runtime_metadata(lower_name)
}
