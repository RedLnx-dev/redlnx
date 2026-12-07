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

//! Filesystem resolution for the managed ONNX Runtime: which core dylib the
//! process loads, and which directories carry models and runtime assets.
//!
//! Assets use a bundled-first sweep; the core walks the installed flavours in
//! the user's order, since one process loads exactly one core.
//!
//! The flavour order lives only here and is read from the saved settings as
//! well as the environment, so the app and a CLI started from a clean shell
//! reach the same core. The caller defines a complete install: the app checks
//! its required-file manifest, a CLI only the core.

use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
pub const ORT_DYLIB_FILE: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
pub const ORT_DYLIB_FILE: &str = "libonnxruntime.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub const ORT_DYLIB_FILE: &str = "libonnxruntime.so";

pub fn managed_runtime_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(dylib_path) = std::env::var("ORT_DYLIB_PATH")
        && let Some(parent) = PathBuf::from(dylib_path).parent()
    {
        push_unique_path(&mut dirs, parent.to_path_buf());
    }

    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        push_runtime_layout(&mut dirs, exe_dir);
        push_unique_path(&mut dirs, exe_dir.join("models"));

        #[cfg(target_os = "macos")]
        {
            push_unique_path(&mut dirs, exe_dir.join("../Resources"));
            push_unique_path(&mut dirs, exe_dir.join("../Resources/gen/runtime"));
            push_unique_path(&mut dirs, exe_dir.join("../Resources/runtime"));
            push_unique_path(&mut dirs, exe_dir.join("../Resources/models"));
        }
    }

    if let Ok(current_dir) = std::env::current_dir() {
        push_runtime_layout(&mut dirs, &current_dir);
        push_unique_path(&mut dirs, current_dir.join("models"));
    }

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let app_manifest_dir = workspace_root.join("crates").join("app");
    push_unique_path(&mut dirs, app_manifest_dir.clone());
    push_unique_path(&mut dirs, app_manifest_dir.join("gen").join("runtime"));
    push_unique_path(&mut dirs, app_manifest_dir.join("models"));
    push_unique_path(&mut dirs, workspace_root.join("models"));

    let app_data_dir = default_app_data_dir();
    push_unique_path(&mut dirs, app_data_dir.clone());
    push_unique_path(&mut dirs, app_data_dir.join("models"));
    push_unique_path(&mut dirs, default_runtime_assets_dir());

    if let Ok(extra_runtime_dir) = std::env::var("REDLNX_RUNTIME_DIR") {
        push_unique_path(&mut dirs, PathBuf::from(extra_runtime_dir));
    }

    dirs
}

pub fn first_existing_runtime_file(runtime_dirs: &[PathBuf], file_name: &str) -> Option<PathBuf> {
    runtime_dirs
        .iter()
        .map(|dir| dir.join(file_name))
        .find(|candidate| candidate.is_file())
}

/// Subdirectory of `<runtime>/` holding a flavour, keyed by the engine id the
/// saved order and the provider chain speak. WebGPU answers to `vulkan`
/// there; this is the only place that knows the two names are one flavour.
fn flavour_dir_name(engine: &str) -> Option<&'static str> {
    match engine.trim().to_ascii_lowercase().as_str() {
        "cuda" => Some("cuda"),
        // On Windows MIGraphX is a plugin into another core, not a core.
        "migraphx" if cfg!(target_os = "linux") => Some("migraphx"),
        "vulkan" | "webgpu" => Some("webgpu"),
        "directml" => Some("directml"),
        _ => None,
    }
}

/// The user's engine choice, reduced to the only two fields that decide which
/// flavour a process loads. Everything else in `runtime-settings.json` is the
/// desktop app's business.
#[derive(Clone, Debug, PartialEq)]
struct EngineOrder {
    device: String,
    engine_priority: Vec<String>,
}

/// The `runtime-settings.json` subset `redlnx-ml` reads, instead of a second
/// copy of the app's `RuntimeSettings`. Missing keys default; others are
/// ignored.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SavedEngineOrder {
    device: String,
    engine_priority: Vec<String>,
}

/// The accelerated engines a machine tries when the user has expressed no
/// preference at all. Mirrors the app's own first-run order; macOS has no
/// managed flavour to install, so it names none and discovery decides.
fn platform_default_priority() -> Vec<String> {
    let engines: &[&str] = if cfg!(target_os = "macos") {
        &[]
    } else if cfg!(target_os = "windows") {
        &["cuda", "migraphx", "directml", "vulkan"]
    } else {
        &["cuda", "migraphx", "vulkan"]
    };
    engines.iter().map(|engine| engine.to_string()).collect()
}

/// The order that governs, resolved field by field: a non-empty environment
/// variable is the diagnostic override, the saved settings answer next, and a
/// missing or unparsable file falls to the platform default.
///
/// Field by field: `REDLNX_DEVICE=cuda` alone keeps the saved priority, and a
/// file without `enginePriority` gets the default, because an empty list
/// means "no flavour" and would skip every install.
fn resolve_engine_order(
    env_device: &str,
    env_priority: &str,
    saved: Option<SavedEngineOrder>,
) -> EngineOrder {
    let saved = saved.unwrap_or_default();

    let device =
        first_non_empty(&[env_device, &saved.device]).unwrap_or_else(|| "auto".to_string());

    let mut engine_priority: Vec<String> = env_priority
        .split(',')
        .map(|engine| engine.trim().to_ascii_lowercase())
        .filter(|engine| !engine.is_empty())
        .collect();
    if engine_priority.is_empty() {
        engine_priority = saved
            .engine_priority
            .iter()
            .map(|engine| engine.trim().to_ascii_lowercase())
            .filter(|engine| !engine.is_empty())
            .collect();
    }
    if engine_priority.is_empty() {
        engine_priority = platform_default_priority();
    }

    EngineOrder {
        device,
        engine_priority,
    }
}

fn first_non_empty(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .find(|value| !value.is_empty())
}

/// The flavour directories to try, in order. A pinned device names exactly one
/// — a device that is not installed must fall to the legacy/staged bootstrap
/// loudly, never onto a different flavour. `auto` walks the engine priority;
/// CPU expresses no flavour and is skipped. A pinned CPU walks the priority,
/// then the platform's flavours: every flavour's core carries the CPU
/// provider, and a fresh Linux install has no core outside its flavour
/// directory.
fn flavour_dirs_for(runtime_dir: &Path, order: &EngineOrder) -> Vec<PathBuf> {
    if !order.device.is_empty() && order.device != "auto" && order.device != "cpu" {
        return flavour_dir_name(&order.device)
            .map(|name| vec![runtime_dir.join(name)])
            .unwrap_or_default();
    }
    let engines = if order.device == "cpu" {
        order
            .engine_priority
            .iter()
            .cloned()
            .chain(platform_default_priority())
            .collect()
    } else {
        order.engine_priority.clone()
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for engine in &engines {
        let Some(name) = flavour_dir_name(engine) else {
            continue;
        };
        if engine == "cuda" && !nvidia_driver_present() {
            continue;
        }
        let dir = runtime_dir.join(name);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Whether the CUDA flavour can run here: its EP needs the NVIDIA driver's
/// `nvcuda.dll` on Windows, `libcuda.so.1` on Linux. Without it an `auto`
/// order loading the CUDA core would run every model on the CPU, so the next
/// flavour in the order is taken.
fn nvidia_driver_present() -> bool {
    if cfg!(target_os = "linux") {
        return crate::runtime::cuda_driver_library_present();
    }
    if !cfg!(target_os = "windows") {
        return true;
    }
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&root)
        .join("System32")
        .join("nvcuda.dll")
        .is_file()
}

fn read_saved_engine_order(path: &Path) -> Option<SavedEngineOrder> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<SavedEngineOrder>(&bytes).ok()
}

/// The live order for this process: environment first (the app publishes it),
/// then the file the app writes, which a headless binary from a clean shell
/// reads to reach the same core.
fn flavour_dirs_in_order(runtime_dir: &Path) -> Vec<PathBuf> {
    let order = resolve_engine_order(
        &std::env::var("REDLNX_DEVICE").unwrap_or_default(),
        &std::env::var("REDLNX_ENGINE_PRIORITY").unwrap_or_default(),
        read_saved_engine_order(&default_runtime_settings_path()),
    );
    flavour_dirs_for(runtime_dir, &order)
}

/// The ORT core dylib to load, most authoritative first: an explicit
/// `ORT_DYLIB_PATH` (the diagnostic valve), the first complete flavour in
/// `flavour_dirs`, the legacy flat root of an older install, then the
/// bundled/staged discovery. A core too old for the binding is passed over
/// ([`stale_core_minor`]).
///
/// macOS has no managed flavour and ships its core in the signed bundle: a
/// core in the user's runtime folder never comes before it, since library
/// validation does not check what the process loads. Discovery still finds
/// that folder after the bundle.
///
/// `dir_is_complete` defines a usable install, so the app and a CLI share
/// this precedence. Pure over its inputs: a wrong order is silent in
/// production (just CPU speed), so tests cover it on temporary directories.
///
/// An override inside `legacy_root` is ignored: a restart that applies an
/// install inherits the `ORT_DYLIB_PATH` the previous run published, which
/// would pin the old core. A path outside the managed runtime (a hand-built
/// or debug ORT) keeps winning.
pub(crate) fn pick_core_dylib(
    explicit_override: Option<&Path>,
    flavour_dirs: &[PathBuf],
    dir_is_complete: &dyn Fn(&Path) -> bool,
    legacy_root: &Path,
    discovery_dirs: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(explicit) = explicit_override
        .filter(|path| path.is_file())
        .filter(|path| !path.starts_with(legacy_root))
    {
        return Some(explicit.to_path_buf());
    }
    for dir in flavour_dirs {
        let core = dir.join(ORT_DYLIB_FILE);
        if core.is_file() && dir_is_complete(dir) && stale_core_minor(&core).is_none() {
            return Some(core);
        }
    }
    let legacy = legacy_root.join(ORT_DYLIB_FILE);
    if !cfg!(target_os = "macos") && legacy.is_file() && stale_core_minor(&legacy).is_none() {
        return Some(legacy);
    }
    discovery_dirs
        .iter()
        .map(|dir| dir.join(ORT_DYLIB_FILE))
        .find(|core| core.is_file() && stale_core_minor(core).is_none())
}

/// The oldest ONNX Runtime minor version the binding loads.
pub const ORT_API_MINOR: u32 = ort::MINOR_VERSION;

/// The minor version of a 1.x core older than the ONNX Runtime API this
/// binding is built for. ort refuses such a core at init and the process is
/// left without ONNX Runtime, so the core pick passes over it and the install
/// inventory reports its flavour missing, which offers the reinstall. `None`
/// for a current core and for a file that does not load: that failure is
/// init's to report. Read once per path and process.
pub fn stale_core_minor(core: &Path) -> Option<u32> {
    static VERDICTS: std::sync::Mutex<Vec<(PathBuf, Option<u32>)>> =
        std::sync::Mutex::new(Vec::new());
    let mut verdicts = VERDICTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, minor)) = verdicts.iter().find(|(path, _)| path == core) {
        return *minor;
    }
    // `probe` loads the core alone, reads its version and unloads it.
    let stale = ort::util::probe(core).filter(|minor| *minor < ORT_API_MINOR);
    if let Some(minor) = stale {
        tracing::warn!(
            core = %core.display(),
            "ONNX Runtime core is 1.{minor}, older than the 1.{} this build needs: it is not \
             loaded; reinstall its runtime from Settings > AI Engines",
            ORT_API_MINOR
        );
    }
    verdicts.push((core.to_path_buf(), stale));
    stale
}

/// The core dylib this process should load, with the caller's definition of a
/// complete install. Every entry point — app startup, CLI bootstrap,
/// harnesses — goes through here, or they load different flavours from the
/// same machine.
pub fn resolve_core_dylib_where(dir_is_complete: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let runtime_dir = default_runtime_assets_dir();
    pick_core_dylib(
        explicit_dylib_override().as_deref(),
        &flavour_dirs_in_order(&runtime_dir),
        dir_is_complete,
        &runtime_dir,
        &managed_runtime_search_dirs(),
    )
}

/// The core for a caller with no install manifest of its own: a flavour
/// directory carrying the core dylib is good enough.
pub fn resolve_core_dylib() -> Option<PathBuf> {
    resolve_core_dylib_where(&|dir| dir.join(ORT_DYLIB_FILE).is_file())
}

fn explicit_dylib_override() -> Option<PathBuf> {
    let raw = std::env::var("ORT_DYLIB_PATH").ok()?;
    let path = PathBuf::from(raw.trim());
    (!path.as_os_str().is_empty()).then_some(path)
}

pub fn resolve_managed_onnxruntime() -> Result<PathBuf> {
    resolve_core_dylib().ok_or_else(|| {
        let searched = managed_runtime_search_dirs()
            .iter()
            .map(|dir| dir.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        PhotoStyleError::Inference(format!(
            "Managed ONNX Runtime library {ORT_DYLIB_FILE} was not found. Searched: {searched}"
        ))
    })
}

/// Bring up ORT for a headless binary: resolve the core, publish the search
/// paths, initialize, and probe (a CLI has no warm-up step to defer it to).
///
/// Headless callers must not name a dylib themselves: that leaves the CUDA
/// dependency directory off the search path, and sessions fall silently to
/// the CPU.
pub fn bootstrap_ort_for_cli() -> Result<PathBuf> {
    let dylib_path = resolve_managed_onnxruntime()?;
    configure_cli_runtime_environment(&dylib_path)?;
    crate::runtime::initialize_onnxruntime(Some(&dylib_path))?;
    crate::runtime::probe_execution_providers();
    Ok(dylib_path)
}

fn push_runtime_layout(dirs: &mut Vec<PathBuf>, root: &Path) {
    push_unique_path(dirs, root.to_path_buf());
    push_unique_path(dirs, root.join("resources"));
    push_unique_path(dirs, root.join("resources").join("gen").join("runtime"));
    push_unique_path(dirs, root.join("resources").join("runtime"));
    push_unique_path(dirs, root.join("gen").join("runtime"));
}

fn configure_cli_runtime_environment(dylib_path: &Path) -> Result<()> {
    let runtime_dir = default_runtime_assets_dir();
    unsafe {
        std::env::set_var("REDLNX_RUNTIME_DIR", &runtime_dir);
        std::env::set_var("ORT_DYLIB_PATH", dylib_path);
    }

    prepend_env_path("PATH", &runtime_dir)?;
    if let Some(parent) = dylib_path.parent() {
        prepend_env_path("PATH", parent)?;
    }

    if cfg!(target_os = "linux") {
        prepend_env_path("LD_LIBRARY_PATH", &runtime_dir)?;
        if let Some(parent) = dylib_path.parent() {
            prepend_env_path("LD_LIBRARY_PATH", parent)?;
        }
    } else if cfg!(target_os = "macos") {
        prepend_env_path("DYLD_LIBRARY_PATH", &runtime_dir)?;
        if let Some(parent) = dylib_path.parent() {
            prepend_env_path("DYLD_LIBRARY_PATH", parent)?;
        }
    }

    Ok(())
}

/// Put `dir` first on `PATH` unless it is already there or is not a
/// directory. Runtime start-up only: the write races any other thread reading
/// the environment.
pub fn prepend_path_dir(dir: &Path) {
    let _ = prepend_env_path("PATH", dir);
}

fn prepend_env_path(name: &str, dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let current = std::env::var_os(name).unwrap_or_default();
    let mut entries: Vec<PathBuf> = std::env::split_paths(&current).collect();
    if entries.iter().any(|entry| entry == dir) {
        return Ok(());
    }
    entries.insert(0, dir.to_path_buf());
    let joined = std::env::join_paths(entries).map_err(|error| {
        PhotoStyleError::Inference(format!(
            "Failed to prepare managed ONNX Runtime search path {name}: {error}"
        ))
    })?;
    unsafe {
        std::env::set_var(name, joined);
    }
    Ok(())
}

pub(crate) fn default_runtime_assets_dir() -> PathBuf {
    default_app_data_dir().join("runtime")
}

/// The config root the desktop app persists `runtime-settings.json` under.
/// Defined here because the app and every headless binary must agree on it;
/// the app's `app_paths` delegates to this.
pub fn default_app_config_dir() -> PathBuf {
    if let Some(root) = isolated_storage_root() {
        return root.join("config");
    }
    if let Some(base_dir) = dirs::config_dir() {
        return base_dir.join("redlnx");
    }
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join(".config").join("redlnx")
}

pub fn default_runtime_settings_path() -> PathBuf {
    default_app_config_dir().join("runtime-settings.json")
}

static ISOLATED_STORAGE_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Redirect every RedLnx store (config, data, caches) of this process under
/// `root` (`--data-root` of the app), so tests and diagnostics
/// can run the real code against ephemeral stores instead of the user's known
/// folders. Once per process; the stores resolved before it keep their paths.
pub fn set_isolated_storage_root(root: PathBuf) -> std::result::Result<(), String> {
    if root.as_os_str().is_empty() {
        return Err("--data-root needs a directory".into());
    }
    ISOLATED_STORAGE_ROOT
        .set(root)
        .map_err(|_| "the data root is already set".into())
}

/// The root [`set_isolated_storage_root`] chose; `None` keeps the platform
/// locations.
pub fn isolated_storage_root() -> Option<PathBuf> {
    ISOLATED_STORAGE_ROOT.get().cloned()
}

pub fn default_app_data_dir() -> PathBuf {
    if let Some(root) = isolated_storage_root() {
        return root.join("data");
    }
    let base_dir = if cfg!(target_os = "windows") {
        dirs::data_local_dir()
    } else {
        dirs::data_dir()
    };
    if let Some(base_dir) = base_dir {
        return base_dir.join("redlnx");
    }

    #[cfg(target_os = "windows")]
    if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_appdata).join("redlnx");
    }

    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        return home
            .join("Library")
            .join("Application Support")
            .join("redlnx");
    }
    home.join(".local").join("share").join("redlnx")
}

fn push_unique_path(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.iter().any(|path| path == &candidate) {
        paths.push(candidate);
    }
}

#[cfg(test)]
#[path = "managed_runtime_tests.rs"]
mod tests;
