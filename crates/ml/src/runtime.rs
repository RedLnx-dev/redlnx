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

use crate::managed_runtime::ORT_DYLIB_FILE;
use crate::optimized_graph_cache;
use ort::{
    ep::{
        ArbitrarilyConfigurableExecutionProvider, ArenaExtendStrategy, CUDA, CoreML, DirectML,
        MIGraphX, ROCm, WebGPU,
        coreml::{ComputeUnits, ModelFormat},
        cuda::ConvAlgorithmSearch,
        directml::PerformancePreference,
        webgpu::ValidationMode,
    },
    session::{
        Session,
        builder::{AutoDevicePolicy, GraphOptimizationLevel, SessionBuilder},
    },
};
use redlnx_common::{PhotoStyleError, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub use crate::inference_session::{InferenceSession, PreferredSession};

/// Stack for every thread that runs ONNX inference. cuDNN 9's first
/// convolution loads backend sublibraries off the call stack and overflows the
/// 1-2 MiB a Windows main or Tokio worker thread has (loader error 1114).
pub const ONNX_INFERENCE_STACK_BYTES: usize = 16 * 1024 * 1024;

/// Run `run` on a named thread with [`ONNX_INFERENCE_STACK_BYTES`] of stack.
/// Join the handle to take the value or the panic; drop it for a detached job.
pub fn spawn_onnx_inference_thread<T, F>(
    name: &str,
    run: F,
) -> std::io::Result<std::thread::JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let limit = crate::cpu_budget::current_cpu_thread_limit();
    // The thread works for the caller's memory job, if any.
    let job = redlnx_common::resource_budget::Job::current();
    std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(ONNX_INFERENCE_STACK_BYTES)
        .spawn(move || {
            redlnx_common::resource_budget::carried(job, || match limit {
                Some(threads) => crate::with_cpu_thread_limit(threads, run),
                None => run(),
            })
        })
}

/// Streaming SHA-256 of a file in lowercase hex, the one implementation behind
/// the pinned model, runtime and repair checks and the model digest kept on
/// disk (`optimized_graph_cache::content_identity`). `progress`, when given, is
/// `(step, report)`: `report` gets the bytes read so far every `step` bytes and
/// once at the end.
pub fn file_sha256(path: &Path, progress: Option<(u64, &dyn Fn(u64))>) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    let (mut done, mut reported) = (0_u64, 0_u64);
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        done += read as u64;
        if let Some((step, report)) = progress
            && done - reported >= step
        {
            reported = done;
            report(done);
        }
    }
    if let Some((_, report)) = progress {
        report(done);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(target_os = "windows")]
const ORT_CUDA_PROVIDER_FILE: &str = "onnxruntime_providers_cuda.dll";
#[cfg(target_os = "macos")]
const ORT_CUDA_PROVIDER_FILE: &str = "libonnxruntime_providers_cuda.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_CUDA_PROVIDER_FILE: &str = "libonnxruntime_providers_cuda.so";

#[cfg(target_os = "windows")]
const ORT_ROCM_PROVIDER_FILE: &str = "onnxruntime_providers_rocm.dll";
#[cfg(target_os = "macos")]
const ORT_ROCM_PROVIDER_FILE: &str = "libonnxruntime_providers_rocm.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_ROCM_PROVIDER_FILE: &str = "libonnxruntime_providers_rocm.so";

#[cfg(target_os = "windows")]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "onnxruntime_providers_migraphx.dll";
#[cfg(target_os = "macos")]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "libonnxruntime_providers_migraphx.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "libonnxruntime_providers_migraphx.so";

#[cfg(target_os = "windows")]
const ORT_WEBGPU_PROVIDER_FILE: &str = "onnxruntime_providers_webgpu.dll";
#[cfg(target_os = "macos")]
const ORT_WEBGPU_PROVIDER_FILE: &str = "libonnxruntime_providers_webgpu.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_WEBGPU_PROVIDER_FILE: &str = "libonnxruntime_providers_webgpu.so";

#[cfg(target_os = "windows")]
const ORT_WEBGPU_DAWN_FILE: &str = "webgpu_dawn.dll";
#[cfg(target_os = "windows")]
const ORT_DXCOMPILER_FILE: &str = "dxcompiler.dll";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProviderChoice {
    Cuda,
    Rocm,
    MiGraphX,
    Vulkan,
    CoreML,
    DirectML,
    /// Never in a chain of its own: it stands in for CUDA on the graphs whose
    /// engine is compiled ([`crate::tensorrt_rtx`]).
    TensorRtRtx,
    Cpu,
}

impl ProviderChoice {
    /// Every provider a cache key can name. The graph-retention sweep walks it
    /// to tell a key it can still produce from one it cannot, so a provider
    /// missing here makes that provider's stored graphs look reclaimable.
    const ALL: [Self; 8] = [
        Self::Cuda,
        Self::Rocm,
        Self::MiGraphX,
        Self::Vulkan,
        Self::CoreML,
        Self::DirectML,
        Self::TensorRtRtx,
        Self::Cpu,
    ];

    /// Slot in [`PROVIDER_PROBES`]. Contiguous from zero and stable for the
    /// lifetime of the process — the table is indexed by it.
    fn probe_slot(self) -> usize {
        match self {
            Self::Cuda => 0,
            Self::Rocm => 1,
            Self::MiGraphX => 2,
            Self::Vulkan => 3,
            Self::CoreML => 4,
            Self::DirectML => 5,
            Self::TensorRtRtx => 6,
            Self::Cpu => 7,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Cuda => "CUDA",
            Self::Rocm => "ROCm",
            Self::MiGraphX => "MIGraphX",
            Self::Vulkan => "Vulkan",
            Self::CoreML => "CoreML",
            Self::DirectML => "DirectML",
            Self::TensorRtRtx => crate::tensorrt_rtx::LABEL,
            Self::Cpu => "CPU",
        }
    }

    fn from_label(label: &str) -> Option<Self> {
        match label {
            "CUDA" => Some(Self::Cuda),
            "ROCm" => Some(Self::Rocm),
            "MIGraphX" => Some(Self::MiGraphX),
            "Vulkan" => Some(Self::Vulkan),
            "CoreML" => Some(Self::CoreML),
            "DirectML" => Some(Self::DirectML),
            crate::tensorrt_rtx::LABEL => Some(Self::TensorRtRtx),
            "CPU" => Some(Self::Cpu),
            _ => None,
        }
    }
}

/// What is on disk for each execution provider: the core dylib's flavour and
/// the dependency libraries beside it. An asset answer is never a readiness
/// answer — a probe or actual session registration must establish that.
struct RuntimeCapabilities {
    cuda_assets: bool,
    rocm_assets: bool,
    migraphx_assets: bool,
    vulkan_assets: bool,
    coreml_assets: bool,
    directml_assets: bool,
    /// The plugin beside a CUDA runtime: it only ever stands in for CUDA.
    tensorrt_rtx_assets: bool,
    notes: Vec<String>,
}

impl RuntimeCapabilities {
    fn assets_for(&self, provider: ProviderChoice) -> bool {
        match provider {
            ProviderChoice::Cuda => self.cuda_assets,
            ProviderChoice::Rocm => self.rocm_assets,
            ProviderChoice::MiGraphX => self.migraphx_assets,
            ProviderChoice::Vulkan => self.vulkan_assets,
            ProviderChoice::CoreML => self.coreml_assets,
            ProviderChoice::DirectML => self.directml_assets,
            ProviderChoice::TensorRtRtx => self.tensorrt_rtx_assets,
            ProviderChoice::Cpu => true,
        }
    }

    fn chain_eligible(&self, provider: ProviderChoice) -> bool {
        provider_is_chain_eligible(self.assets_for(provider), &provider_probe(provider))
    }
}

/// What the loaded core has proven about one execution provider in this
/// process. A rejection carries its reason: the wrong flavour and a missing
/// dependency both read as "not ready" and need opposite fixes, which the
/// panel can tell the user only from the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderProbe {
    /// Never attempted: the assets are missing, or nothing has asked yet.
    Unknown,
    /// The loaded core registered the provider with its own dependencies.
    Registered,
    /// The loaded core tried and refused — wrong flavour, or a dependency it
    /// cannot load.
    Rejected { reason: String },
}

impl ProviderProbe {
    /// Wire label for the UI state machine.
    pub fn state(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Registered => "registered",
            Self::Rejected { .. } => "rejected",
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Rejected { reason } => Some(reason.as_str()),
            _ => None,
        }
    }
}

/// One learnt verdict per [`ProviderChoice::probe_slot`].
fn provider_probes() -> &'static Mutex<Vec<ProviderProbe>> {
    static PROBES: OnceLock<Mutex<Vec<ProviderProbe>>> = OnceLock::new();
    PROBES.get_or_init(|| Mutex::new(vec![ProviderProbe::Unknown; ProviderChoice::ALL.len()]))
}

/// Every provider label a cache key can carry.
pub(crate) fn all_provider_labels() -> impl Iterator<Item = &'static str> {
    ProviderChoice::ALL.into_iter().map(ProviderChoice::label)
}

/// Every optimization-level label a cache key can carry, rendered the way
/// [`build_session`] renders the level it keys with.
pub(crate) fn all_optimization_level_labels() -> Vec<String> {
    [
        GraphOptimizationLevel::Disable,
        GraphOptimizationLevel::Level1,
        GraphOptimizationLevel::Level2,
        GraphOptimizationLevel::Level3,
    ]
    .into_iter()
    .flat_map(|level| [format!("{level:?}"), format!("{level:?}{SINGLE_IMAGE_KEY}")])
    .collect()
}

/// The consumers that feed one image a Run. Their graphs' batch dimension is
/// fixed to 1, so ORT folds the shape arithmetic into constants and MIGraphX
/// compiles a static graph (with it free it got ZIM's shapes wrong). A
/// consumer that starts batching leaves this list; CLIP, Gemma and the scene
/// classifier batch.
const SINGLE_IMAGE_CONSUMERS: [&str; 18] = [
    "sensor-denoise",
    "ai_denoise",
    "ai_denoise_bayer",
    "mask_birefnet",
    "mask_matting",
    "mask_matting_light",
    "mask_edge_matte",
    "mask_sky_edge",
    "mask_zim_encoder",
    "mask_zim_decoder",
    "mask_sky",
    "mask_face_parts",
    "mask_face_detect",
    "mask_efficient_sam",
    "mask_depth_anything",
    "geocalib",
    "cull_face_detector",
    "cull_eye_state",
];
const BATCH_DIMENSIONS: [&str; 2] = ["batch_size", "batch"];
/// Keys a cached graph optimized with its batch fixed apart from one without.
const SINGLE_IMAGE_KEY: &str = "-batch1";

fn single_image(consumer: &str) -> bool {
    SINGLE_IMAGE_CONSUMERS.contains(&consumer)
}

fn note_provider_verdict(provider: ProviderChoice, verdict: ProviderProbe) {
    if let Ok(mut probes) = provider_probes().lock() {
        probes[provider.probe_slot()] = verdict;
    }
}

fn provider_probe(provider: ProviderChoice) -> ProviderProbe {
    provider_probes()
        .lock()
        .ok()
        .map(|probes| probes[provider.probe_slot()].clone())
        .unwrap_or(ProviderProbe::Unknown)
}

/// One provider's verdict, as the status payload carries it.
pub struct ProviderSnapshot {
    pub provider: &'static str,
    pub probe: ProviderProbe,
    /// The flavour's files are on disk for the core that is loaded.
    pub assets_present: bool,
}

/// Every accelerated provider this platform can be asked about, with what the
/// loaded core answered. The single source the panel reads: a second scan
/// would report a flavour installed after this process committed its core.
pub fn provider_snapshots() -> Vec<ProviderSnapshot> {
    let capabilities = runtime_capabilities();
    probe_candidates()
        .iter()
        .map(|&provider| ProviderSnapshot {
            provider: provider.label(),
            probe: provider_probe(provider),
            assets_present: capabilities.assets_for(provider),
        })
        .collect()
}

/// Consumer to provider for every committed session, sorted so the panel
/// list is stable.
pub fn provider_registry_snapshot() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = provider_registry()
        .lock()
        .map(|registry| {
            registry
                .iter()
                .map(|(consumer, provider)| (consumer.clone(), provider.clone()))
                .collect()
        })
        .unwrap_or_default();
    rows.sort();
    rows
}

/// The core dylib this process committed to at init.
static LOADED_CORE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The process's only ORT environment: ort builds one per process and refuses a
/// second even after the first is dropped, so it lives in a `static` that is
/// never dropped. `ReleaseEnv` therefore never runs, which also keeps ORT
/// 1.24.2's WebGPU teardown (`WebGpuContextFactory::Cleanup`, a double free
/// that aborts the process) out of every exit; the OS reclaims the device.
static ORT_ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();
static ORT_ENVIRONMENT_BUILD: Mutex<()> = Mutex::new(());

/// The core actually loaded, recorded when the environment was committed.
/// Status reads this rather than re-resolving: a resolution run after an
/// install would name a pending flavour the live process cannot have loaded.
pub fn loaded_core_path() -> Option<PathBuf> {
    LOADED_CORE.get().cloned().flatten()
}

/// Whether the fallback chain may still offer this provider: an unprobed one
/// gets an attempt; a refusal is final for the process, since the core cannot
/// change without a restart.
fn provider_is_chain_eligible(assets_present: bool, probe: &ProviderProbe) -> bool {
    assets_present && !matches!(probe, ProviderProbe::Rejected { .. })
}

/// Whether readiness may be reported to the user. Only a registration counts:
/// files beside a core that cannot load them would show `Ready` while the
/// sessions run elsewhere.
fn provider_is_ready(probe: &ProviderProbe) -> bool {
    matches!(probe, ProviderProbe::Registered)
}

fn provider_ready(provider: ProviderChoice) -> bool {
    provider_is_ready(&provider_probe(provider))
}

pub fn requested_device() -> String {
    match std::env::var("REDLNX_DEVICE") {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "cuda" | "rocm" | "migraphx" | "vulkan" | "directml" | "cpu" | "metal" => {
                value.trim().to_ascii_lowercase()
            }
            _ => "auto".to_string(),
        },
        Err(_) => "auto".to_string(),
    }
}

/// Build the process's ORT environment from `dylib_path`. Idempotent: once an
/// environment exists the candidate is never loaded, and the core recorded by
/// the first successful call stays the one Settings names.
pub fn initialize_onnxruntime(dylib_path: Option<&Path>) -> Result<()> {
    let _building = ORT_ENVIRONMENT_BUILD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if ORT_ENVIRONMENT.get().is_some() {
        tracing::info!("ONNX Runtime environment was already initialized");
        return Ok(());
    }
    // ORT 1.31 sends its first telemetry event from `CreateEnv`, before
    // `with_telemetry(false)` can run; only this variable is read earlier.
    // SAFETY: edition-2024 `set_var` races a `getenv` on another thread. The
    // first call runs at process startup (app runtime setup, CLI bootstrap)
    // before other threads read the environment; later calls find it set and
    // write nothing.
    if std::env::var_os("ORT_DISABLE_TELEMETRY").is_none_or(|value| value != "1") {
        unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") };
    }
    // Where MIGraphX keeps its compiled programs: ORT 1.31 reads only this
    // variable, not the save/load fields `ort` sets. SAFETY: as above.
    if std::env::var_os("ORT_MIGRAPHX_MODEL_CACHE_PATH").is_none()
        && let Some(directory) = crate::optimized_graph_cache::migraphx_compiled_directory()
    {
        unsafe { std::env::set_var("ORT_MIGRAPHX_MODEL_CACHE_PATH", directory) };
    }
    let builder = if let Some(dylib_path) = dylib_path {
        tracing::info!(
            dylib = %dylib_path.display(),
            "initializing ONNX Runtime environment from managed dylib"
        );
        ort::init_from(dylib_path).map_err(|error| {
            PhotoStyleError::Inference(format!(
                "Failed to load ONNX Runtime dylib {}: {}",
                dylib_path.display(),
                error
            ))
        })?
    } else {
        // The name the binding itself would load, through `init_from`:
        // `ort::init()` panics at `build()` when that dlopen fails, which kills
        // a first start that has no runtime installed yet.
        let system = std::env::var_os("ORT_DYLIB_PATH")
            .filter(|value| !value.is_empty())
            .map_or_else(|| PathBuf::from(ORT_DYLIB_FILE), PathBuf::from);
        tracing::info!(
            dylib = %system.display(),
            "initializing ONNX Runtime environment from system loader path"
        );
        ort::init_from(&system).map_err(|error| {
            PhotoStyleError::Inference(format!(
                "Failed to load ONNX Runtime dylib {}: {}",
                system.display(),
                error
            ))
        })?
    };
    let environment = builder
        .with_name("redlnx")
        .with_telemetry(false)
        .with_logger(panic_safe_ort_logger())
        .build()
        .map_err(|error| {
            PhotoStyleError::Inference(format!(
                "Failed to build the ONNX Runtime environment: {error}"
            ))
        })?;
    let _ = ORT_ENVIRONMENT.set(environment);
    let _ = LOADED_CORE.set(dylib_path.map(Path::to_path_buf));
    tracing::info!("ONNX Runtime environment initialized");
    Ok(())
}

/// The environment every session is built in. A process that never named a
/// core gets the one the binding resolves itself (`ORT_DYLIB_PATH`, then the
/// system loader), as the implicit environment of earlier bindings did.
pub(crate) fn ort_environment() -> Result<&'static ort::environment::Environment> {
    if let Some(environment) = ORT_ENVIRONMENT.get() {
        return Ok(environment);
    }
    initialize_onnxruntime(None)?;
    ORT_ENVIRONMENT.get().ok_or_else(|| {
        PhotoStyleError::Inference("ONNX Runtime environment is not initialized".to_string())
    })
}

/// The accelerated providers worth asking about on this platform. CPU is never
/// probed: it is the floor of every chain and registers nothing.
fn probe_candidates() -> &'static [ProviderChoice] {
    #[cfg(target_os = "windows")]
    {
        &[
            ProviderChoice::Cuda,
            ProviderChoice::MiGraphX,
            ProviderChoice::Vulkan,
            ProviderChoice::DirectML,
            ProviderChoice::TensorRtRtx,
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[ProviderChoice::Vulkan, ProviderChoice::CoreML]
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        &[
            ProviderChoice::Cuda,
            ProviderChoice::Rocm,
            ProviderChoice::MiGraphX,
            ProviderChoice::Vulkan,
        ]
    }
}

/// Register safe standalone provider probes once per process and keep verdicts.
/// WebGPU remains unprobed until its first real session is constructed.
///
/// A probe answers only whether the loaded core registers the provider and
/// loads its dependencies; op coverage is left to
/// `load_session_with_preference`, which falls through the chain.
///
/// Call after [`initialize_onnxruntime`] and off the critical path: one
/// registration costs seconds (RTX 4070: CUDA 1.1 s, DirectML 1.4 s). Optional:
/// the chain still offers an unprobed provider, and the first real session
/// records the same verdict.
pub fn probe_execution_providers() {
    static PROBED: OnceLock<()> = OnceLock::new();
    PROBED.get_or_init(|| {
        let capabilities = runtime_capabilities();
        for &provider in probe_candidates() {
            // ORT 1.24.2 acquires a WebGPU context in the provider factory but
            // releases it only from a constructed execution provider. Dropping
            // a registration-only builder leaks that native context reference.
            if provider == ProviderChoice::Vulkan || !capabilities.assets_for(provider) {
                continue;
            }
            let started = std::time::Instant::now();
            let outcome = ort_environment()
                .and_then(|environment| {
                    Session::builder(environment).map_err(|error| {
                        PhotoStyleError::Inference(format!(
                            "Failed to create the probe session builder: {error}"
                        ))
                    })
                })
                .and_then(|builder| {
                    register_execution_provider(builder, provider, None, None, None, None, false)
                });
            let elapsed_ms = started.elapsed().as_millis();
            match outcome {
                Ok(_) => redlnx_common::trace_event!(
                    "onnx_provider_registered",
                    "provider={} elapsed_ms={}",
                    provider.label(),
                    elapsed_ms
                ),
                Err(error) => tracing::warn!(
                    provider = provider.label(),
                    elapsed_ms,
                    error = %error,
                    "execution provider rejected by the loaded ONNX Runtime"
                ),
            }
        }
        tracing::info!(
            core = %core_dylib_path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "<system loader>".to_string()),
            registered = ?probe_candidates()
                .iter()
                .filter(|provider| provider_ready(**provider))
                .map(|provider| provider.label())
                .collect::<Vec<_>>(),
            "execution provider probe completed"
        );
    });
}

/// Set once the host process has begun tearing down. Past this point ORT's
/// logging sink becomes a no-op so a WebGPU `DeviceLost` event fired from a C++
/// static destructor cannot forward a log into an already-destroyed `tracing`
/// thread-local (which would panic across the C ABI and abort the process).
static ORT_SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

/// Memory exhaustion ORT has logged at warning level or above. TensorRT-RTX
/// names a failed allocation only in its log; its Run returns "execution
/// context enqueue failed".
static MEMORY_EXHAUSTION_LOGS: AtomicU64 = AtomicU64::new(0);

/// A count that moves while a Run fails says the Run ran out of memory.
pub(crate) fn memory_exhaustion_logs() -> u64 {
    MEMORY_EXHAUSTION_LOGS.load(Ordering::Relaxed)
}

/// Mark the process as shutting down so ORT's logging sink goes quiet.
///
/// Call this just before exit in any binary that runs GPU (WebGPU/Vulkan)
/// inference, so the EP's teardown `DeviceLost` log doesn't hit a half-destroyed
/// `tracing` subscriber. Without it the [`panic_safe_ort_logger`] net still
/// prevents the abort, but a stray panic line may print at shutdown.
pub fn begin_ort_shutdown() {
    ORT_SHUTTING_DOWN.store(true, Ordering::Relaxed);
}

/// ort-rs's default `tracing` logger wrapped in `catch_unwind`. On WebGPU,
/// `WebGpuContextFactory` is destroyed during `exit()` and logs a Dawn
/// `DeviceLost` after `tracing`'s thread-locals are gone; the panic cannot
/// unwind through the `extern "system"` callback and aborts the process
/// (rc=134) after the output was written.
fn panic_safe_ort_logger() -> ort::logging::LoggerFunction {
    use ort::logging::LogLevel;
    std::sync::Arc::new(
        |level: LogLevel, _category: &str, id: &str, location: &str, message: &str| {
            // After `begin_ort_shutdown()` drop logs; `catch_unwind` covers
            // binaries that never call it.
            if ORT_SHUTTING_DOWN.load(Ordering::Relaxed) {
                return;
            }
            if level >= LogLevel::Warning
                && crate::provider_capability::is_memory_exhaustion(message)
            {
                MEMORY_EXHAUSTION_LOGS.fetch_add(1, Ordering::Relaxed);
            }
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let span = tracing::span!(tracing::Level::TRACE, "ort", id, location);
                let _enter = span.enter();
                match level {
                    LogLevel::Verbose => tracing::trace!(target: "ort", "{message}"),
                    LogLevel::Info => tracing::info!(target: "ort", "{message}"),
                    LogLevel::Warning => tracing::warn!(target: "ort", "{message}"),
                    LogLevel::Error => tracing::error!(target: "ort", "{message}"),
                    LogLevel::Fatal => tracing::error!(target: "ort", "(FATAL): {message}"),
                }
            }));
        },
    )
}

pub fn preferred_provider_hint() -> String {
    provider_order()
        .first()
        .map(|provider| provider.label().to_string())
        .unwrap_or_else(|| "CPU".to_string())
}

/// Whether sessions are meant to run on the CPU: the CPU device chosen, or no
/// accelerated provider to try. A CPU session is then the plan, not a fallback.
pub fn cpu_is_the_plan() -> bool {
    provider_order() == [ProviderChoice::Cpu]
}

/// Whether a mask may fall back to the CPU: only where the CPU is the plan.
/// Elsewhere a mask whose GPU fails is unavailable with its reason and retries
/// the GPU on its next Run: a CPU raster takes tens of seconds and would keep
/// the session. A model measured for the CPU loads there on purpose through
/// [`load_cpu_session_pinned`].
pub fn mask_cpu_allowed() -> bool {
    cpu_is_the_plan()
}

/// The mask models' sessions (`mask_*` consumers) get no CPU session where
/// [`mask_cpu_allowed`] says so.
pub(crate) fn cpu_refused(consumer: &str) -> bool {
    !mask_cpu_allowed() && consumer.starts_with("mask_")
}

pub fn provider_fallback_chain() -> Vec<String> {
    provider_order()
        .into_iter()
        .map(|provider| provider.label().to_string())
        .collect()
}

pub fn cuda_runtime_ready() -> bool {
    provider_ready(ProviderChoice::Cuda)
}

pub fn vulkan_runtime_ready() -> bool {
    provider_ready(ProviderChoice::Vulkan)
}

pub fn directml_runtime_ready() -> bool {
    provider_ready(ProviderChoice::DirectML)
}

/// Linux: the NVIDIA driver's CUDA library (`libcuda.so.1`) loads, which
/// CUDA's provider needs. Distributions package it apart from the display
/// driver, and a Flatpak has it only through the NVIDIA GL extension. `true`
/// elsewhere, where the display driver carries it.
pub fn cuda_driver_library_present() -> bool {
    #[cfg(target_os = "linux")]
    {
        static PRESENT: OnceLock<bool> = OnceLock::new();
        *PRESENT.get_or_init(|| {
            // SAFETY: a NUL-terminated name; the handle is closed at once and
            // nothing of the library is called.
            unsafe {
                let handle =
                    libc::dlopen(c"libcuda.so.1".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
                !handle.is_null() && libc::dlclose(handle) == 0
            }
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

pub fn runtime_notes() -> Vec<String> {
    runtime_capabilities().notes
}

pub fn last_provider(consumer: &str) -> Option<String> {
    provider_registry()
        .lock()
        .ok()
        .and_then(|providers| providers.get(consumer).cloned())
}

/// Why the last session for `consumer` ended on the CPU after a GPU provider
/// was attempted, when that happened. `None` is the normal case.
pub fn last_provider_downgrade(consumer: &str) -> Option<String> {
    downgrade_registry()
        .lock()
        .ok()
        .and_then(|notes| notes.get(consumer).cloned())
}

/// The single cross-OS verdict on a settled session: a GPU provider that was
/// attempted and lost to the CPU is the silent-degradation failure mode, and it
/// is reported as an error rather than left in the per-attempt warnings. Pure so
/// the verdict can be tested without a runtime.
pub(crate) fn provider_downgrade_note(
    requested: &str,
    settled: &str,
    failures: &[String],
) -> Option<String> {
    if !settled.eq_ignore_ascii_case(ProviderChoice::Cpu.label()) {
        return None;
    }
    if failures.is_empty() {
        return None;
    }
    Some(format!(
        "requested device '{requested}' settled on CPU after {} accelerated provider(s) failed: {}",
        failures.len(),
        failures.join(" | ")
    ))
}

pub(crate) fn note_provider_downgrade(consumer: &str, note: Option<String>) {
    if let Ok(mut registry) = downgrade_registry().lock() {
        match note {
            Some(note) => registry.insert(consumer.to_string(), note),
            None => registry.remove(consumer),
        };
    }
}

pub fn load_session_with_preference<S: PreferredSession>(
    model_path: &Path,
    consumer: &'static str,
) -> Result<(S, String)> {
    load_session_with_preference_inner(model_path, consumer, CpuThreadBudget::SINGLE)
}

pub fn load_session_with_cpu_threads<S: PreferredSession>(
    model_path: &Path,
    consumer: &'static str,
    cpu_intra_threads: usize,
) -> Result<(S, String)> {
    load_session_with_preference_inner(
        model_path,
        consumer,
        CpuThreadBudget {
            requested: Some(cpu_intra_threads),
            pool_size: 1,
        },
    )
}

/// Load one session of a pool of `pool_size`. On CPU the host-thread budget is
/// split across the pool: N sessions each taking every physical core would
/// oversubscribe the machine N times over.
pub fn load_session_with_cpu_pool<S: PreferredSession>(
    model_path: &Path,
    consumer: &'static str,
    pool_size: usize,
) -> Result<(S, String)> {
    load_session_with_preference_inner(
        model_path,
        consumer,
        CpuThreadBudget {
            requested: None,
            pool_size,
        },
    )
}

fn load_session_with_preference_inner<S: PreferredSession>(
    model_path: &Path,
    consumer: &'static str,
    budget: CpuThreadBudget,
) -> Result<(S, String)> {
    let requested = requested_device();
    let gpu_only = cpu_refused(consumer);
    let allow_runtime_cpu_downgrade = requested == "auto" && !gpu_only;
    let mut order = provider_order_for(model_path);
    if gpu_only {
        order.retain(|provider| *provider != ProviderChoice::Cpu);
        if order.is_empty() {
            return Err(PhotoStyleError::Inference(format!(
                "{consumer}: masks run on the GPU only, and no GPU engine is available (requested device {requested})"
            )));
        }
    }
    if order.is_empty() {
        return Err(PhotoStyleError::Inference(format!(
            "Requested ONNX execution provider '{}' is unavailable; explicit device selection does not fall back to CPU",
            requested
        )));
    }
    let order_labels: Vec<&'static str> = order.iter().map(|p| p.label()).collect();
    redlnx_common::trace_event!(
        "onnx_session_load",
        "consumer={} requested_device={} provider_order={:?} model={}",
        consumer,
        requested.as_str(),
        order_labels,
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    let mut failures = Vec::new();

    for provider in order {
        let attempt_start = std::time::Instant::now();
        redlnx_common::trace_event!(
            "onnx_provider_attempt",
            "consumer={} provider={} model={}",
            consumer,
            provider.label(),
            redlnx_common::trace::quoted(&(model_path.display()).to_string())
        );
        match build_session(model_path, consumer, provider, budget) {
            Ok(session) => {
                let elapsed_ms = attempt_start.elapsed().as_millis();
                record_provider(consumer, provider.label());
                let downgrade =
                    provider_downgrade_note(requested.as_str(), provider.label(), &failures);
                note_provider_downgrade(consumer, downgrade.clone());
                if let Some(note) = downgrade {
                    tracing::error!(
                        consumer = consumer,
                        requested_device = requested.as_str(),
                        model = %model_path.display(),
                        "{note}"
                    );
                }
                tracing::info!(
                    consumer = consumer,
                    provider = provider.label(),
                    requested_device = requested.as_str(),
                    elapsed_ms,
                    model = %model_path.display(),
                    "onnx session initialized"
                );
                return Ok((
                    S::from_preferred_session(
                        session,
                        model_path,
                        consumer,
                        provider.label(),
                        allow_runtime_cpu_downgrade,
                    )
                    .with_cpu_budget(
                        cpu_intra_threads(budget, physical_cpu_threads()),
                        budget.pool_size,
                        session_build_policy(consumer, provider, budget)
                            .host_intra_threads
                            .unwrap_or(1),
                    ),
                    provider.label().to_string(),
                ));
            }
            Err(error) => {
                let elapsed_ms = attempt_start.elapsed().as_millis();
                tracing::warn!(
                    consumer = consumer,
                    provider = provider.label(),
                    requested_device = requested.as_str(),
                    elapsed_ms,
                    model = %model_path.display(),
                    error = %error,
                    "onnx provider unavailable, trying next fallback"
                );
                failures.push(format!("{}: {}", provider.label(), error));
            }
        }
    }

    Err(PhotoStyleError::Inference(format!(
        "Failed to initialize ONNX runtime for {} (requested device {}): {}",
        consumer,
        requested,
        failures.join(" | ")
    )))
}

pub(crate) fn cpu_threads_for_pool(pool_size: usize) -> usize {
    cpu_intra_threads(
        CpuThreadBudget {
            requested: None,
            pool_size,
        },
        physical_cpu_threads(),
    )
}

pub(crate) fn load_cpu_session_with_threads(
    model_path: &Path,
    consumer: &'static str,
    threads: usize,
) -> Result<Session> {
    load_session_with_threads(model_path, consumer, "CPU", threads)
}

pub(crate) fn load_session_with_threads(
    model_path: &Path,
    consumer: &'static str,
    provider: &str,
    threads: usize,
) -> Result<Session> {
    session_with_threads(build_session, model_path, consumer, provider, threads)
}

/// [`load_session_with_threads`] for a session loading again on the provider
/// it was born on, the CPU included where a mask was planned there (RVM on
/// WebGPU): a reload, never a fallback.
pub(crate) fn reload_session_with_threads(
    model_path: &Path,
    consumer: &'static str,
    provider: &str,
    threads: usize,
) -> Result<Session> {
    session_with_threads(
        build_planned_session,
        model_path,
        consumer,
        provider,
        threads,
    )
}

fn session_with_threads(
    build: fn(&Path, &'static str, ProviderChoice, CpuThreadBudget) -> Result<Session>,
    model_path: &Path,
    consumer: &'static str,
    provider: &str,
    threads: usize,
) -> Result<Session> {
    let choice = ProviderChoice::from_label(provider)
        .ok_or_else(|| PhotoStyleError::Inference(format!("Unknown provider {provider}")))?;
    build(
        model_path,
        consumer,
        choice,
        CpuThreadBudget {
            requested: Some(threads),
            pool_size: 1,
        },
    )
}

/// The capability key of `model_path` on `provider`. CUDA's key names
/// TensorRT-RTX where it stands in for CUDA on this graph and has not been
/// refused here, so the probe loads the engine its key names
/// ([`load_mask_probe_session`] with the key's provider).
pub fn mask_probe_capability_key(
    model_path: &Path,
    provider: &str,
    device: String,
    height: usize,
    width: usize,
) -> Result<crate::provider_capability::ProviderCapabilityKey> {
    // `ort::info()` panics when no ONNX Runtime library loads; the environment
    // returns that failure as an error.
    ort_environment()?;
    let key = crate::provider_capability::ProviderCapabilityKey {
        // The Auto plan keys every probe by the graph's hash, and the matting
        // graph is 638 MB: read once per version of its file.
        model_sha256: optimized_graph_cache::content_identity(model_path)
            .map_err(|e| PhotoStyleError::Inference(e.to_string()))?,
        ort_build: ort::info().to_string(),
        provider: provider.to_string(),
        device,
        tile_height: height,
        tile_width: width,
    };
    if provider != ProviderChoice::Cuda.label() || !tensorrt_rtx_serves(model_path) {
        return Ok(key);
    }
    let stand_in = crate::provider_capability::ProviderCapabilityKey {
        provider: ProviderChoice::TensorRtRtx.label().to_string(),
        ..key.clone()
    };
    Ok(
        if crate::provider_capability::unsupported_reason(&stand_in).is_none() {
            stand_in
        } else {
            key
        },
    )
}

/// Construct a pinned mask session without publishing a consumer verdict.
/// A failed first Run cannot install a CPU fallback in this probe.
pub fn load_mask_probe_session(
    model_path: &Path,
    consumer: &'static str,
    provider: &str,
    threads: usize,
) -> Result<InferenceSession> {
    let choice = ProviderChoice::from_label(provider)
        .ok_or_else(|| PhotoStyleError::Inference(format!("Unknown provider {provider}")))?;
    let budget = CpuThreadBudget {
        requested: Some(threads),
        pool_size: 1,
    };
    let session = build_session(model_path, consumer, choice, budget)?;
    let host_threads = session_build_policy(consumer, choice, budget)
        .host_intra_threads
        .unwrap_or(1);
    Ok(
        InferenceSession::new(session, model_path, consumer, provider, false)
            .with_cpu_budget(
                cpu_intra_threads(budget, physical_cpu_threads()),
                1,
                host_threads,
            )
            .without_registry(),
    )
}

/// Build a session pinned to the CPU execution provider, bypassing the GPU
/// fallback chain entirely.
///
/// The inference-time fallback: a GPU EP can register (so
/// [`load_session_with_preference`] returns it) and still fail at Run, e.g.
/// WebGPU cannot build a compute pipeline for a Conv shape. Callers re-run the
/// work here rather than skip it. A mask's model loads here only where it is
/// measured for the CPU (RVM on WebGPU).
pub fn load_cpu_session_pinned(
    model_path: &Path,
    consumer: &'static str,
    pool_size: usize,
) -> Result<(Session, String)> {
    let session = build_planned_session(
        model_path,
        consumer,
        ProviderChoice::Cpu,
        CpuThreadBudget {
            requested: None,
            pool_size,
        },
    )?;
    record_provider(consumer, ProviderChoice::Cpu.label());
    Ok((session, ProviderChoice::Cpu.label().to_string()))
}

pub fn load_accelerated_session(
    model_path: &Path,
    consumer: &'static str,
    provider: &str,
) -> Result<Session> {
    let Some(choice) = ProviderChoice::from_label(provider) else {
        return Err(PhotoStyleError::Inference(format!(
            "Unknown ONNX execution provider '{provider}'"
        )));
    };
    if matches!(choice, ProviderChoice::Cpu) {
        return Err(PhotoStyleError::Inference(format!(
            "'{provider}' is not an accelerated ONNX execution provider"
        )));
    }
    let attempt_start = std::time::Instant::now();
    if choice == ProviderChoice::Cuda && tensorrt_rtx_serves(model_path) {
        match build_session(
            model_path,
            consumer,
            ProviderChoice::TensorRtRtx,
            CpuThreadBudget::SINGLE,
        ) {
            Ok(session) => {
                record_provider(consumer, ProviderChoice::TensorRtRtx.label());
                redlnx_common::trace_event!(
                    "tensorrt_rtx_session_initialized",
                    "consumer={} elapsed_ms={} model={}",
                    consumer,
                    attempt_start.elapsed().as_millis(),
                    redlnx_common::trace::quoted(&(model_path.display()).to_string())
                );
                return Ok(session);
            }
            Err(error) => tracing::warn!(
                consumer,
                model = %model_path.display(),
                %error,
                "TensorRT-RTX session failed; CUDA serves the graph"
            ),
        }
    }
    redlnx_common::trace_event!(
        "onnx_pinned_provider_attempt",
        "consumer={} provider={} model={}",
        consumer,
        provider,
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    let session = build_session(model_path, consumer, choice, CpuThreadBudget::SINGLE)?;
    record_provider(consumer, choice.label());
    redlnx_common::trace_event!(
        "onnx_pinned_session",
        "consumer={} provider={} elapsed_ms={} model={}",
        consumer,
        provider,
        attempt_start.elapsed().as_millis(),
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    Ok(session)
}

fn provider_order() -> Vec<ProviderChoice> {
    let capabilities = runtime_capabilities();
    let requested = requested_device();
    let pinned = |provider: ProviderChoice| {
        if capabilities.chain_eligible(provider) {
            vec![provider]
        } else {
            Vec::new()
        }
    };
    match requested.as_str() {
        "cuda" => pinned(ProviderChoice::Cuda),
        "rocm" => pinned(ProviderChoice::Rocm),
        "migraphx" => pinned(ProviderChoice::MiGraphX),
        "vulkan" => pinned(ProviderChoice::Vulkan),
        "directml" => pinned(ProviderChoice::DirectML),
        "cpu" => vec![ProviderChoice::Cpu],
        "metal" => {
            if cfg!(target_os = "macos") {
                pinned(ProviderChoice::CoreML)
            } else {
                Vec::new()
            }
        }
        _ => {
            if let Some(priority) = provider_order_from_priority_env(&capabilities) {
                return priority;
            }
            // macOS: WebGPU on Metal (built into the bundled core) runs the
            // models whole. CoreML builds them in its NeuralNetwork format,
            // which places no node of the FP16 graphs and splits the others
            // (SigLIP2's text tower: 100 partitions), so it runs only when
            // chosen explicitly. The sensor denoise leads with CoreML instead
            // (`NrExecutionPlan::resolve`).
            let platform_order: &[ProviderChoice] = if cfg!(target_os = "macos") {
                &[ProviderChoice::Vulkan]
            } else if cfg!(target_os = "windows") {
                &[
                    ProviderChoice::Cuda,
                    ProviderChoice::MiGraphX,
                    ProviderChoice::Vulkan,
                    ProviderChoice::DirectML,
                ]
            } else {
                &[
                    ProviderChoice::Cuda,
                    ProviderChoice::Rocm,
                    ProviderChoice::MiGraphX,
                    ProviderChoice::Vulkan,
                ]
            };
            let mut order: Vec<ProviderChoice> = platform_order
                .iter()
                .copied()
                .filter(|provider| capabilities.chain_eligible(*provider))
                .collect();
            order.push(ProviderChoice::Cpu);
            order
        }
    }
}

/// TensorRT-RTX may serve `model_path` in place of CUDA: its engine is
/// compiled and the plugin was not refused in this process.
pub(crate) fn tensorrt_rtx_serves(model_path: &Path) -> bool {
    crate::tensorrt_rtx::compiled(model_path) && tensorrt_rtx_usable()
}

pub(crate) fn tensorrt_rtx_usable() -> bool {
    runtime_capabilities().chain_eligible(ProviderChoice::TensorRtRtx)
}

/// Remove the compiled engines and optimized graphs no session on this
/// machine can load any more, and the stagings of processes that ended:
/// files and bytes taken. `process_alive` answers for a staging's writer.
/// Best effort; derived caches only, never a model.
pub fn prune_compiled_caches(process_alive: impl Fn(u32) -> bool) -> (usize, u64) {
    let reclaimed = optimized_graph_cache::prune(process_alive);
    (reclaimed.files, reclaimed.bytes)
}

/// Free bytes on the volume compiled engines are written to (the runtime
/// folder); `None` when the OS does not say.
pub fn compiled_cache_free_space() -> Option<u64> {
    fs4::available_space(crate::managed_runtime::default_runtime_assets_dir()).ok()
}

/// A session build that compiles its graph, which the caller waits on: CoreML
/// on a cache miss. The app shows it beside the engines compiled ahead of
/// time.
pub struct SessionCompile<'a> {
    pub engine: &'static str,
    pub model: &'a Path,
    pub consumer: &'static str,
    pub finished: bool,
}

static SESSION_COMPILE_OBSERVER: OnceLock<fn(&SessionCompile<'_>)> = OnceLock::new();

/// Who hears of the session builds that compile. Set once, by the app.
pub fn observe_session_compiles(observer: fn(&SessionCompile<'_>)) {
    let _ = SESSION_COMPILE_OBSERVER.set(observer);
}

/// Tells the observer a session compile started, and on drop that it ended,
/// on every path out of the build.
struct SessionCompileNotice<'a> {
    engine: &'static str,
    model: &'a Path,
    consumer: &'static str,
}

impl<'a> SessionCompileNotice<'a> {
    fn start(provider: ProviderChoice, model: &'a Path, consumer: &'static str) -> Self {
        let notice = Self {
            engine: provider.label(),
            model,
            consumer,
        };
        notice.tell(false);
        notice
    }

    fn tell(&self, finished: bool) {
        if let Some(observer) = SESSION_COMPILE_OBSERVER.get() {
            observer(&SessionCompile {
                engine: self.engine,
                model: self.model,
                consumer: self.consumer,
                finished,
            });
        }
    }
}

impl Drop for SessionCompileNotice<'_> {
    fn drop(&mut self) {
        self.tell(true);
    }
}

/// The loaded core registers MIGraphX in this process.
pub(crate) fn migraphx_ready() -> bool {
    runtime_capabilities().chain_eligible(ProviderChoice::MiGraphX)
}

/// [`provider_order`] for one graph: TensorRT-RTX ahead of CUDA once it
/// serves the graph, CUDA still behind it; MIGraphX only for a graph it has
/// compiled, since a session would otherwise compile it for minutes.
fn provider_order_for(model_path: &Path) -> Vec<ProviderChoice> {
    let mut order = provider_order();
    if let Some(cuda) = order.iter().position(|p| *p == ProviderChoice::Cuda)
        && tensorrt_rtx_serves(model_path)
    {
        order.insert(cuda, ProviderChoice::TensorRtRtx);
    }
    if order.contains(&ProviderChoice::MiGraphX) && !crate::migraphx::compiled(model_path) {
        order.retain(|provider| *provider != ProviderChoice::MiGraphX);
    }
    order
}

fn provider_order_from_priority_env(
    capabilities: &RuntimeCapabilities,
) -> Option<Vec<ProviderChoice>> {
    let raw = std::env::var("REDLNX_ENGINE_PRIORITY").ok()?;
    let mut order: Vec<ProviderChoice> = Vec::new();
    for item in raw.split(',') {
        let Some(provider) = provider_from_engine_id(item.trim(), capabilities) else {
            continue;
        };
        if !order
            .iter()
            .any(|existing| existing.label() == provider.label())
        {
            order.push(provider);
        }
    }
    if !order
        .iter()
        .any(|provider| matches!(provider, ProviderChoice::Cpu))
    {
        order.push(ProviderChoice::Cpu);
    }
    (!order.is_empty()).then_some(order)
}

fn provider_from_engine_id(
    engine: &str,
    capabilities: &RuntimeCapabilities,
) -> Option<ProviderChoice> {
    let provider = match engine.to_ascii_lowercase().as_str() {
        "cuda" => ProviderChoice::Cuda,
        "rocm" => ProviderChoice::Rocm,
        "migraphx" => ProviderChoice::MiGraphX,
        "vulkan" => ProviderChoice::Vulkan,
        "directml" if cfg!(target_os = "windows") => ProviderChoice::DirectML,
        "metal" if cfg!(target_os = "macos") => ProviderChoice::CoreML,
        "cpu" => return Some(ProviderChoice::Cpu),
        _ => return None,
    };
    capabilities.chain_eligible(provider).then_some(provider)
}

#[derive(Clone, Copy)]
struct SessionBuildPolicy {
    disable_memory_pattern: bool,
    require_whole_graph: bool,
    host_intra_threads: Option<usize>,
    pool_size: usize,
}

/// How much of the machine one CPU session may take: what the caller asked
/// for, if anything, and how many sibling sessions share the box with it.
#[derive(Clone, Copy)]
struct CpuThreadBudget {
    requested: Option<usize>,
    pool_size: usize,
}

impl CpuThreadBudget {
    const SINGLE: Self = Self {
        requested: None,
        pool_size: 1,
    };
}

pub fn physical_cpu_threads() -> usize {
    num_cpus::get_physical().max(1)
}

/// Host threads for one CPU session: the physical cores divided by the pool
/// that shares them, with one core left free when a single session would
/// otherwise claim the whole machine — the app has to stay alive while
/// inference runs. A single-core box keeps its only core.
fn cpu_intra_threads(budget: CpuThreadBudget, physical: usize) -> usize {
    let physical = physical.max(1);
    let scoped_limit = crate::cpu_budget::current_cpu_thread_limit().unwrap_or(physical);
    let per_session = (physical.min(scoped_limit) / budget.pool_size.max(1)).max(1);
    let derived = budget
        .requested
        .unwrap_or(per_session)
        .clamp(1, per_session)
        .min(scoped_limit);
    if derived == physical && physical > 1 {
        physical - 1
    } else {
        derived
    }
}

fn session_build_policy(
    consumer: &'static str,
    provider: ProviderChoice,
    budget: CpuThreadBudget,
) -> SessionBuildPolicy {
    let accelerated = !matches!(provider, ProviderChoice::Cpu);
    let is_birefnet = matches!(consumer, "mask_birefnet" | "mask_matting");
    let is_matting = is_birefnet || consumer == "mask_matting_light";
    // BiRefNet's hand-written deformable convolutions compute their sampling
    // indices in int64, which ORT's WebGPU provider has no kernels for: those
    // index nodes (Clip, Concat, Reshape on 32x32 grids) run on the CPU, the
    // features and the GatherND stay on the GPU.
    let requires_accelerated_whole_graph = match consumer {
        "mask_birefnet" => !matches!(provider, ProviderChoice::Vulkan),
        "mask_matting" | "mask_face_parts" | "mask_face_detect" => true,
        _ => false,
    };
    // On an accelerated provider only the two BiRefNet graphs need their host
    // side pinned; on CPU every consumer gets the budget, since ORT's default
    // (all cores, spin-wait on) starves the rest of the app.
    let host_intra_threads = Some(if accelerated && is_birefnet {
        1
    } else {
        cpu_intra_threads(budget, physical_cpu_threads())
    });
    SessionBuildPolicy {
        // Persistent mask pairs would each keep a multi-gigabyte memory-pattern
        // arena; repeated runs fragment memory and take tens of seconds.
        disable_memory_pattern: (accelerated && is_birefnet) || (!accelerated && is_matting),
        // BiRefNet's and the face models' fixed graphs must run whole on the
        // EP: a CPU island ships activations back and forth every run. Other
        // geometry models leave shape nodes on the CPU legitimately, so
        // forbidding partitioning would reject working CUDA/DirectML sessions.
        require_whole_graph: accelerated && requires_accelerated_whole_graph,
        host_intra_threads,
        pool_size: budget.pool_size.max(1),
    }
}

/// [`build_planned_session`] where the CPU is never a mask's fallback.
fn build_session(
    model_path: &Path,
    consumer: &'static str,
    provider: ProviderChoice,
    budget: CpuThreadBudget,
) -> Result<Session> {
    if provider == ProviderChoice::Cpu && cpu_refused(consumer) {
        return Err(PhotoStyleError::Inference(format!(
            "{consumer}: masks run on the GPU only"
        )));
    }
    build_planned_session(model_path, consumer, provider, budget)
}

/// [`build_graph_session`] on the provider the caller planned, noting the
/// graph whose provider `consumer` records next ([`record_provider`]).
fn build_planned_session(
    model_path: &Path,
    consumer: &'static str,
    provider: ProviderChoice,
    budget: CpuThreadBudget,
) -> Result<Session> {
    let session = build_graph_session(model_path, consumer, provider, budget)?;
    if let Some(graph) = model_path.file_name() {
        consumer_graphs()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(consumer, graph.to_string_lossy().into_owned());
    }
    Ok(session)
}

/// Build one session, preferring a graph ORT already optimized on this exact
/// machine. A cache hit loads the serialized graph with optimization off — it
/// has nothing left to do — and any failure there falls back to the ordinary
/// online build, which then refills the slot. CoreML caches its compiled model
/// instead, under the same slot rules.
fn build_graph_session(
    model_path: &Path,
    consumer: &'static str,
    provider: ProviderChoice,
    budget: CpuThreadBudget,
) -> Result<Session> {
    let policy = session_build_policy(consumer, provider, budget);
    let opt_level = optimization_level_for_provider(provider);
    if provider == ProviderChoice::TensorRtRtx {
        return load_tensorrt_rtx(model_path, consumer, policy, opt_level);
    }
    let level_label = if single_image(consumer) {
        format!("{opt_level:?}{SINGLE_IMAGE_KEY}")
    } else {
        format!("{opt_level:?}")
    };
    let mut cache = match provider {
        ProviderChoice::CoreML => optimized_graph_cache::lookup_coreml(model_path, &level_label),
        // ORT refuses to serialize a graph holding compiled nodes and fails
        // the whole session build instead.
        ProviderChoice::MiGraphX => None,
        // The macOS build of ORT 1.31.1 refuses the same save on a CPU session,
        // and saving as `.ort` moves the saving session's own output.
        ProviderChoice::Cpu if cfg!(target_os = "macos") => None,
        _ => optimized_graph_cache::lookup(model_path, provider.label(), &level_label),
    };
    if let Some(reclaimed) = cache.as_ref().map(|cached| cached.reclaim_superseded())
        && reclaimed.files > 0
    {
        redlnx_common::trace_event!(
            "onnx_optimized_reclaimed",
            "consumer={} model={} files={} bytes={}",
            consumer,
            redlnx_common::trace::quoted(&(model_path.display()).to_string()),
            reclaimed.files,
            reclaimed.bytes
        );
    }

    if let Some(graph) = cache
        .as_ref()
        .and_then(|cached| cached.hit())
        .map(Path::to_path_buf)
    {
        let started = std::time::Instant::now();
        let built = if provider == ProviderChoice::CoreML {
            configure_builder(model_path, consumer, provider, policy, Some(&graph))
                .and_then(|builder| commit_session(builder, opt_level, model_path))
        } else {
            // The stored graph is already optimized; re-running the passes over
            // it would only re-pay the analysis this cache exists to skip.
            configure_builder(model_path, consumer, provider, policy, None)
                .and_then(|builder| {
                    commit_session(builder, GraphOptimizationLevel::Disable, &graph)
                })
                .or_else(|error| {
                    // A model whose weights live in sibling files (the SigLIP towers)
                    // leaves their names in the stored graph; ORT 1.31 resolves them
                    // next to the graph and refuses, so load it from memory with the
                    // model's own folder as the external-data root.
                    if !error.to_string().contains("External data path") {
                        return Err(error);
                    }
                    configure_builder(model_path, consumer, provider, policy, None).and_then(
                        |builder| commit_cached_external_data(builder, &graph, model_path),
                    )
                })
        };
        match built {
            Ok(session) => {
                redlnx_common::trace_event!(
                    "onnx_optimized_loaded",
                    "consumer={} provider={} opt_level={:?} elapsed_ms={} graph={}",
                    consumer,
                    provider.label(),
                    opt_level,
                    started.elapsed().as_millis(),
                    redlnx_common::trace::quoted(&(graph.display()).to_string())
                );
                return Ok(session);
            }
            Err(error) => {
                tracing::warn!(
                    consumer,
                    provider = provider.label(),
                    graph = %graph.display(),
                    %error,
                    "pre-optimized ONNX graph unusable; discarding it and optimizing online"
                );
                if let Some(cached) = cache.as_mut() {
                    cached.discard();
                }
            }
        }
    }

    let staged = cache.as_ref().and_then(|cached| cached.stage());
    let compiling = (provider == ProviderChoice::CoreML && staged.is_some())
        .then(|| SessionCompileNotice::start(provider, model_path, consumer));
    let builder = configure_builder(
        model_path,
        consumer,
        provider,
        policy,
        staged.as_ref().map(|staged| staged.path()),
    )?;
    let session = commit_session(builder, opt_level, model_path)?;
    drop(compiling);
    let Some(graph) = staged.and_then(|staged| staged.publish()) else {
        return Ok(session);
    };
    redlnx_common::trace_event!(
        "optimized_onnx_graph_cached",
        "consumer={} provider={} opt_level={:?}",
        consumer,
        provider.label(),
        opt_level
    );
    // DirectML runs TreeNet from the cached graph far faster than from the one
    // it has just optimized (X-H2 tiles 2.6 s against 4.1 s on an RTX 4070),
    // and the app keeps its first session: swap to the cached one at once.
    if provider != ProviderChoice::DirectML || consumer != "sensor-denoise" {
        return Ok(session);
    }
    drop(session);
    let started = std::time::Instant::now();
    match configure_builder(model_path, consumer, provider, policy, None)
        .and_then(|builder| commit_session(builder, GraphOptimizationLevel::Disable, &graph))
    {
        Ok(session) => {
            redlnx_common::trace_event!(
                "onnx_session_rebuilt",
                "consumer={} provider={} elapsed_ms={} graph={}",
                consumer,
                provider.label(),
                started.elapsed().as_millis(),
                redlnx_common::trace::quoted(&(graph.display()).to_string())
            );
            Ok(session)
        }
        Err(error) => {
            tracing::warn!(
                consumer,
                provider = provider.label(),
                %error,
                "cached graph unusable right after caching; optimizing online"
            );
            configure_builder(model_path, consumer, provider, policy, None)
                .and_then(|builder| commit_session(builder, opt_level, model_path))
        }
    }
}

/// A session on the engine compiled ahead of time for `model_path`. Never a
/// compilation: without an engine on disk this fails and CUDA serves. An
/// engine the registered plugin does not load is discarded, so the next rest
/// compiles it again.
fn load_tensorrt_rtx(
    model_path: &Path,
    consumer: &'static str,
    policy: SessionBuildPolicy,
    opt_level: GraphOptimizationLevel,
) -> Result<Session> {
    let compiled = crate::tensorrt_rtx::compiled_dir(model_path).ok_or_else(|| {
        PhotoStyleError::Inference(format!(
            "no compiled TensorRT-RTX engine for {}",
            model_path.display()
        ))
    })?;
    let started = std::time::Instant::now();
    let builder = configure_builder(
        model_path,
        consumer,
        ProviderChoice::TensorRtRtx,
        policy,
        Some(&compiled),
    )?;
    commit_session(
        builder,
        opt_level,
        &crate::tensorrt_rtx::context_model(&compiled),
    )
    .inspect(|_| {
        redlnx_common::trace_event!(
            "tensorrt_engine_loaded",
            "consumer={} elapsed_ms={} engine={}",
            consumer,
            started.elapsed().as_millis(),
            redlnx_common::trace::quoted(&(compiled.display()).to_string())
        )
    })
    .inspect_err(|error| {
        // A mask stage loads its engine again whenever its session went: a
        // full device refuses that load and says nothing of the engine.
        if crate::provider_capability::is_memory_exhaustion(&error.to_string()) {
            tracing::warn!(
                consumer,
                engine = %compiled.display(),
                %error,
                "compiled TensorRT-RTX engine not loaded: the device is out of memory"
            );
            return;
        }
        tracing::warn!(
            consumer,
            engine = %compiled.display(),
            %error,
            "compiled TensorRT-RTX engine unusable; discarding it"
        );
        crate::tensorrt_rtx::discard(model_path);
    })
}

/// A builder on TensorRT-RTX for `model_path` with the session policy of
/// `consumer`, its runtime cache under `compiled`.
pub(crate) fn tensorrt_rtx_builder(
    model_path: &Path,
    consumer: &'static str,
    compiled: &Path,
) -> Result<SessionBuilder> {
    let provider = ProviderChoice::TensorRtRtx;
    let policy = session_build_policy(consumer, provider, CpuThreadBudget::SINGLE);
    configure_builder(model_path, consumer, provider, policy, Some(compiled))
}

/// A session on the engine compiled into `compiled`, wherever that is.
pub(crate) fn tensorrt_rtx_session(
    model_path: &Path,
    consumer: &'static str,
    compiled: &Path,
) -> Result<Session> {
    commit_session(
        tensorrt_rtx_builder(model_path, consumer, compiled)?,
        optimization_level_for_provider(ProviderChoice::TensorRtRtx),
        &crate::tensorrt_rtx::context_model(compiled),
    )
}

pub(crate) fn tensorrt_rtx_level_label() -> String {
    format!(
        "{:?}",
        optimization_level_for_provider(ProviderChoice::TensorRtRtx)
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SensorDenoiser {
    TreeNet,
    Ansel,
}

/// Register `provider` on `builder` with the options RedLnx pins for it, and
/// record the verdict in the probe table.
///
/// The session build and the startup probe share this one implementation: two
/// registrations with different options would let the panel report readiness
/// that inference never gets. Every arm ends in `error_on_failure()` — ORT's
/// default is to log the failure and leave the session on the CPU still
/// labelled with the requested provider. `arena_limit` caps CUDA's arena, which
/// takes only what a Run asks: the cap decides only when a Run fails. Without
/// one the arena is uncapped. `compiled_cache` is where CoreML compiles its
/// model and TensorRT-RTX keeps its runtime cache, for `model`.
fn register_execution_provider(
    builder: SessionBuilder,
    provider: ProviderChoice,
    model: Option<&Path>,
    compiled_cache: Option<&Path>,
    arena_limit: Option<u64>,
    sensor_model: Option<SensorDenoiser>,
    webgpu_nchw: bool,
) -> Result<SessionBuilder> {
    redlnx_common::trace_event!("onnx_provider_register", "provider={}", provider.label());
    let sensor_denoise = sensor_model.is_some();
    let registered = match provider {
        ProviderChoice::Cuda => {
            let mut cuda = CUDA::default()
                .with_conv_algorithm_search(if sensor_denoise {
                    ConvAlgorithmSearch::Exhaustive
                } else {
                    ConvAlgorithmSearch::Heuristic
                })
                .with_conv_max_workspace(sensor_denoise)
                .with_prefer_nhwc(sensor_denoise)
                .with_arena_extend_strategy(ArenaExtendStrategy::SameAsRequested);
            if let Some(limit) = arena_limit.and_then(|limit| usize::try_from(limit).ok()) {
                cuda = cuda.with_memory_limit(limit);
            }
            builder.with_execution_providers([cuda.build().error_on_failure()])
        }
        ProviderChoice::Rocm => {
            builder.with_execution_providers([ROCm::default().build().error_on_failure()])
        }
        // Windows: AMD's plugin, appended by its device as TensorRT-RTX is.
        ProviderChoice::MiGraphX if cfg!(target_os = "windows") => {
            match crate::migraphx::device() {
                Ok(device) => builder.with_devices([device], None),
                Err(reason) => {
                    note_provider_verdict(
                        provider,
                        ProviderProbe::Rejected {
                            reason: reason.clone(),
                        },
                    );
                    return Err(PhotoStyleError::Inference(format!(
                        "Failed to enable {} provider: {reason}",
                        provider.label()
                    )));
                }
            }
        }
        ProviderChoice::MiGraphX => {
            builder.with_execution_providers([MIGraphX::default().build().error_on_failure()])
        }
        ProviderChoice::Vulkan => {
            // The optimized-graph cache keys on model and provider, not on
            // these options: changing one needs a new model file or cache key,
            // or stale graphs are served.
            // Release builds of ORT 1.28+ skip Dawn validation unless asked;
            // `basic` is 1.24.2's default. The CPU fallbacks and the capability
            // cache act on the errors it raises (a binding limit past the
            // device's, BiRefNet `Split_33`): without it they are wrong output.
            let mut webgpu = WebGPU::default().with_validation_mode(ValidationMode::Basic);
            // On an RTX 4070, Dawn's Vulkan backend lost the device on the first
            // TreeNet batch and Ansel tile; D3D12 runs both. Linux has only
            // Vulkan and macOS only Metal, their defaults.
            if cfg!(windows) {
                webgpu = webgpu.with_arbitrary_config("dawnBackendType", "D3D12");
            }
            if webgpu_nchw {
                webgpu = webgpu.with_arbitrary_config("preferredLayout", "NCHW");
            }
            builder.with_execution_providers([webgpu.build().error_on_failure()])
        }
        ProviderChoice::CoreML => {
            // What these options compile is what `coreml-compiled` holds: a
            // change to them needs a new cache root, or old entries are served.
            let mut coreml = CoreML::default();
            // The sensor denoiser compiles as an MLProgram for the GPU
            // (MPSGraph): about four times ncnn over MoltenVK on an M4 Pro,
            // where the Neural Engine is slower. Static shapes only: CoreML
            // aborted the process compiling the dynamic-shape Bayer graph.
            if sensor_denoise {
                coreml = coreml
                    .with_model_format(ModelFormat::MLProgram)
                    .with_compute_units(ComputeUnits::CPUAndGPU)
                    .with_static_input_shapes(true);
            }
            if let Some(directory) = compiled_cache {
                coreml = coreml.with_model_cache_dir(directory.display());
            }
            builder.with_execution_providers([coreml.build().error_on_failure()])
        }
        ProviderChoice::DirectML => builder
            .with_execution_providers([directml_on_render_adapter().build().error_on_failure()]),
        // A plugin: registered on the environment once, then appended by its
        // device. A device the plugin does not list (a GPU older than Ampere)
        // is a refusal like any other.
        ProviderChoice::TensorRtRtx => match crate::tensorrt_rtx::device() {
            Ok(device) => {
                let options = model.zip(compiled_cache).map(|(model, directory)| {
                    crate::tensorrt_rtx::session_options(model, directory, !sensor_denoise)
                });
                builder.with_devices([device], options.as_deref())
            }
            Err(reason) => {
                note_provider_verdict(
                    provider,
                    ProviderProbe::Rejected {
                        reason: reason.clone(),
                    },
                );
                return Err(PhotoStyleError::Inference(format!(
                    "Failed to enable {} provider: {reason}",
                    provider.label()
                )));
            }
        },
        // A builder with no provider appended picks one by `ort`'s default
        // device policy, which registers CoreML on macOS: a CPU session there
        // would not run on the CPU, and the optimized-graph cache cannot
        // serialize its compiled nodes.
        ProviderChoice::Cpu => {
            return builder
                .with_auto_device(AutoDevicePolicy::PreferCPU)
                .map_err(|e| {
                    PhotoStyleError::Inference(format!(
                        "Failed to keep the session on the CPU: {e}"
                    ))
                });
        }
    };

    match registered {
        Ok(builder) => {
            note_provider_verdict(provider, ProviderProbe::Registered);
            Ok(builder)
        }
        Err(error) => {
            let reason = error.to_string();
            note_provider_verdict(provider, ProviderProbe::Rejected { reason });
            Err(PhotoStyleError::Inference(format!(
                "Failed to enable {} provider: {error}",
                provider.label()
            )))
        }
    }
}

/// The render's adapter as PCI vendor and device ids.
type RenderAdapter = fn() -> Option<(u32, u32)>;

static RENDER_ADAPTER: OnceLock<RenderAdapter> = OnceLock::new();

/// Where the render's adapter comes from: DirectML runs on it. Registered
/// once by the app.
pub fn register_render_adapter(probe: RenderAdapter) {
    let _ = RENDER_ADAPTER.set(probe);
}

/// DirectML on the render's adapter: the DXGI index whose PCI ids are the
/// render's, the index ORT's DirectML factory passes to `EnumAdapters1`. Until
/// the render's adapter is known, or where no DXGI adapter matches it, the
/// high-performance preference the render asks wgpu for.
fn directml_on_render_adapter() -> DirectML {
    static LOGGED: Mutex<std::collections::BTreeSet<[String; 4]>> =
        Mutex::new(std::collections::BTreeSet::new());
    let render = RENDER_ADAPTER.get().and_then(|probe| probe());
    let matched = render.and_then(|render| {
        dxgi_hardware_adapters()
            .into_iter()
            .find(|(_, _, vendor, device)| (*vendor, *device) == render)
    });
    let render_adapter = render.map_or_else(
        || "unknown".to_string(),
        |(vendor, device)| format!("{vendor:04x}:{device:04x}"),
    );
    let (adapter, vendor, device) = match &matched {
        Some((_, description, vendor, device)) => (
            description.clone(),
            format!("{vendor:04x}"),
            format!("{device:04x}"),
        ),
        None => (
            "high-performance preference".to_string(),
            "unknown".to_string(),
            "unknown".to_string(),
        ),
    };
    let outcome = [adapter, vendor, device, render_adapter];
    if LOGGED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(outcome.clone())
    {
        let [adapter, vendor, device, render_adapter] = outcome;
        tracing::info!(
            adapter = adapter.as_str(),
            vendor = vendor.as_str(),
            device = device.as_str(),
            render_adapter = render_adapter.as_str(),
            same_as_render = matched.is_some(),
            "DirectML adapter"
        );
    }
    match matched {
        Some((index, ..)) => DirectML::default().with_device_id(index),
        None => {
            DirectML::default().with_performance_preference(PerformancePreference::HighPerformance)
        }
    }
}

/// The hardware adapters DXGI lists, as (index, description, PCI vendor id,
/// device id): the index is the one `EnumAdapters1` takes, software adapters
/// counted.
#[cfg(windows)]
fn dxgi_hardware_adapters() -> Vec<(i32, String, u32, u32)> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    // SAFETY: COM calls on interfaces the `windows` crate releases on drop;
    // `EnumAdapters1` fails past the last adapter, which ends the walk.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return Vec::new();
        };
        (0..)
            .map_while(|index| Some((index, factory.EnumAdapters1(index).ok()?)))
            .filter_map(|(index, adapter)| {
                Some((i32::try_from(index).ok()?, adapter.GetDesc1().ok()?))
            })
            .filter(|(_, desc)| (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0)
            .map(|(index, desc)| {
                let name = &desc.Description;
                let len = name
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(name.len());
                let description = String::from_utf16_lossy(&name[..len]);
                (index, description, desc.VendorId, desc.DeviceId)
            })
            .collect()
    }
}

#[cfg(not(windows))]
fn dxgi_hardware_adapters() -> Vec<(i32, String, u32, u32)> {
    Vec::new()
}

/// A session's CUDA arena, in bytes, from ORT's allocator statistics.
pub(crate) struct CudaArena {
    /// The most it has had in use (BFCArena's `MaxInUse`).
    pub(crate) peak: u64,
    /// Its cap (`Limit`), `u64::MAX` when uncapped.
    pub(crate) limit: u64,
    /// What it holds from the device now (`TotalAllocated`).
    pub(crate) held: u64,
}

/// The CUDA arena of `session`; `None` when it has none or ORT gives no
/// figures.
pub(crate) fn cuda_arena(session: &Session) -> Option<CudaArena> {
    use ort::AsPointer;
    use ort::memory::{AllocationDevice, Allocator, AllocatorType, MemoryInfo, MemoryType};
    use std::ffi::CStr;
    let info = MemoryInfo::new(
        AllocationDevice::CUDA,
        0,
        AllocatorType::Arena,
        MemoryType::Default,
    )
    .ok()?;
    let allocator = Allocator::new(session, info).ok()?;
    let api = ort::api();
    let mut stats: *mut ort::sys::OrtKeyValuePairs = std::ptr::null_mut();
    // SAFETY: `allocator` lives through every call. ORT owns the pairs it
    // returns and the strings `GetKeyValue` points into until
    // `ReleaseKeyValuePairs`, which runs once, after every figure is parsed.
    // A failed status is released unread.
    unsafe {
        let status = (api.AllocatorGetStats)(allocator.ptr(), &mut stats);
        if !status.0.is_null() {
            (api.ReleaseStatus)(status.0);
            return None;
        }
        if stats.is_null() {
            return None;
        }
        let read = |key: &CStr| {
            let value = (api.GetKeyValue)(stats, key.as_ptr());
            if value.is_null() {
                return None;
            }
            let text = CStr::from_ptr(value).to_str().ok()?;
            // An uncapped arena's limit, SIZE_MAX, reads -1 through
            // BFCArena's int64 figures.
            text.parse::<u64>()
                .ok()
                .or_else(|| text.parse::<i64>().is_ok().then_some(u64::MAX))
        };
        let figures = [c"MaxInUse", c"Limit", c"TotalAllocated"].map(read);
        (api.ReleaseKeyValuePairs)(stats);
        let [Some(peak), Some(limit), Some(held)] = figures else {
            return None;
        };
        Some(CudaArena { peak, limit, held })
    }
}

/// Everything about a session that is decided before the model bytes are read:
/// execution provider, memory policy, host threads, and where the session
/// persists what it builds — the optimized graph, or CoreML's compiled model.
fn configure_builder(
    model_path: &Path,
    consumer: &'static str,
    provider: ProviderChoice,
    policy: SessionBuildPolicy,
    persist_to: Option<&Path>,
) -> Result<SessionBuilder> {
    redlnx_common::trace_event!(
        "onnx_session_builder_create",
        "consumer={} provider={} model={}",
        consumer,
        provider.label(),
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    let mut builder = Session::builder(ort_environment()?).map_err(|e| {
        PhotoStyleError::Inference(format!("Failed to create ONNX session builder: {}", e))
    })?;
    redlnx_common::trace_event!(
        "onnx_session_builder_created",
        "provider={} model={}",
        provider.label(),
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    // TensorRT-RTX builds its engines for the shapes of their profiles, keyed
    // without this: its graphs keep their dimensions.
    if single_image(consumer) && provider != ProviderChoice::TensorRtRtx {
        for name in BATCH_DIMENSIONS {
            builder = builder.with_dimension_override(name, 1).map_err(|error| {
                PhotoStyleError::Inference(format!("fix the {name} dimension to 1: {error}"))
            })?;
        }
    }

    let compiled = matches!(
        provider,
        ProviderChoice::CoreML | ProviderChoice::TensorRtRtx
    );
    let compiled_cache = persist_to.filter(|_| compiled);
    let serialize_to = persist_to.filter(|_| !compiled);
    let model_name = model_path.file_name().and_then(|n| n.to_str());
    let sensor_model = match model_name {
        Some(
            "treenet-bayer.onnx"
            | "treenet-bayer-coreml.onnx"
            | "treenet-bayer-cuda.onnx"
            | "treenet-bayer-fp32.onnx"
            | "treenet-xtrans.onnx"
            | "treenet-xtrans-coreml.onnx"
            | "treenet-xtrans-cuda.onnx"
            | "treenet-xtrans-fp32.onnx",
        ) => Some(SensorDenoiser::TreeNet),
        Some("ansel-large-fp16.onnx") => Some(SensorDenoiser::Ansel),
        _ => None,
    };
    // WebGPU defaults to NHWC. Measured: TreeNet 30% faster in NCHW (Dawn
    // D3D12, RTX 4070); Ansel two to three times slower in it (Dawn Vulkan,
    // Radeon 780M). ORT 1.31.1's NHWC kernels return a wrong MODNet alpha with
    // no error, even under `validationMode=full` (mean |d| 0.156 from CUDA on
    // a portrait; 1.24.2 matched); NCHW matches CUDA within 0.0001.
    let webgpu_nchw =
        sensor_model == Some(SensorDenoiser::TreeNet) || model_name == Some("modnet-fp32.onnx");
    // What the device has free as the session loads, never under the model's
    // measured peak. That peak is one RTX 4070's, and Runs capped at a
    // measured peak ran out there (the matting rows of `need`).
    let arena_limit = (provider == ProviderChoice::Cuda)
        .then(|| {
            use redlnx_common::resource_budget::{device_free, need::model_device_measured};
            device_free().map(|free| free.max(model_device_measured(model_path).unwrap_or(0)))
        })
        .flatten();
    let builder = register_execution_provider(
        builder,
        provider,
        Some(model_path),
        compiled_cache,
        arena_limit,
        sensor_model,
        webgpu_nchw,
    )?;
    let mut builder = builder;
    if policy.disable_memory_pattern {
        builder = builder.with_memory_pattern(false).map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to disable ONNX memory pattern: {e}"))
        })?;
    }
    // DirectML's arena keeps every Run's buffers until the session drops:
    // BiRefNet General's 7.0 GB beside the matting's 5.3 GB lost a 12 GB
    // RTX 4070. Without it the Subject chain's models take the device in turn.
    if provider == ProviderChoice::DirectML && matches!(consumer, "mask_birefnet" | "mask_matting")
    {
        builder = builder
            .with_config_entry("ep.dml.disable_memory_arena", "1")
            .map_err(|e| {
                PhotoStyleError::Inference(format!("Failed to disable the DirectML arena: {e}"))
            })?;
    }
    // The face parser computes its upsampling sizes from the input shape; with
    // the batch fixed those integer shape nodes fold into constants before the
    // graph is partitioned, so no shape arithmetic is left for the CPU.
    if consumer == "mask_face_parts" {
        builder = builder
            .with_dimension_override("batch_size", 1)
            .map_err(|e| {
                PhotoStyleError::Inference(format!("Failed to fix the face parser batch: {e}"))
            })?;
    }
    // TreeNet always runs 256-pixel tiles; the Bayer graph leaves them free,
    // which CoreML only compiles static.
    if provider == ProviderChoice::CoreML && consumer == "sensor-denoise" {
        let tile = |e: ort::Error<SessionBuilder>| {
            PhotoStyleError::Inference(format!("Failed to fix the TreeNet tile: {e}"))
        };
        builder = builder
            .with_dimension_override("height", 256)
            .map_err(tile)?
            .with_dimension_override("width", 256)
            .map_err(tile)?;
    }
    if policy.require_whole_graph {
        builder = builder.with_disable_cpu_fallback().map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to require whole-graph GPU execution: {e}"))
        })?;
    }
    if let Some(host_intra_threads) = policy.host_intra_threads {
        builder = builder
            .with_intra_threads(host_intra_threads)
            .map_err(|e| {
                PhotoStyleError::Inference(format!("Failed to set ONNX intra-op threads: {e}"))
            })?;
        builder = builder.with_inter_threads(1).map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to set ONNX inter-op threads: {e}"))
        })?;
        builder = builder.with_intra_op_spinning(false).map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to disable ONNX host spinning: {e}"))
        })?;
    }
    if let Some(serialize_to) = serialize_to {
        builder = builder
            .with_optimized_model_path(serialize_to)
            .map_err(|e| {
                PhotoStyleError::Inference(format!("Failed to set ONNX optimized-model path: {e}"))
            })?;
    }
    redlnx_common::trace_event!(
        "onnx_execution_provider_configuration",
        "consumer={} provider={} memory_pattern={} whole_graph={} host_threads={} pool_size={} model={}",
        consumer,
        provider.label(),
        !policy.disable_memory_pattern,
        policy.require_whole_graph,
        policy.host_intra_threads.unwrap_or(0),
        policy.pool_size,
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    Ok(builder)
}

/// A stored optimized graph whose initializers stay in the original model's
/// sibling files, committed from memory with that folder as their root.
fn commit_cached_external_data(
    builder: SessionBuilder,
    graph: &Path,
    model_path: &Path,
) -> Result<Session> {
    let folder = model_path.parent().unwrap_or_else(|| Path::new("."));
    let bytes = std::fs::read(graph).map_err(|e| {
        PhotoStyleError::Inference(format!("read optimized graph {}: {e}", graph.display()))
    })?;
    let builder = builder
        .with_config_entry(
            "session.model_external_initializers_file_folder_path",
            folder.to_string_lossy(),
        )
        .map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to set the external-data folder: {e}"))
        })?;
    let mut builder = builder
        .with_optimization_level(GraphOptimizationLevel::Disable)
        .map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to set ONNX optimization level: {e}"))
        })?;
    builder.commit_from_memory(&bytes).map_err(|e| {
        PhotoStyleError::Inference(format!(
            "Failed to load optimized graph {} with external data from {}: {e}",
            graph.display(),
            folder.display()
        ))
    })
}

fn commit_session(
    builder: SessionBuilder,
    opt_level: GraphOptimizationLevel,
    model_path: &Path,
) -> Result<Session> {
    let mut builder = builder.with_optimization_level(opt_level).map_err(|e| {
        PhotoStyleError::Inference(format!("Failed to set ONNX optimization level: {}", e))
    })?;
    let commit_start = std::time::Instant::now();
    redlnx_common::trace_event!(
        "commit_from_file_start",
        "opt_level={:?} model={}",
        opt_level,
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    let session = builder
        .commit_from_file(model_path)
        .map_err(|e| PhotoStyleError::Inference(format!("Failed to load ONNX model: {}", e)))?;
    redlnx_common::trace_event!(
        "commit_from_file_done",
        "elapsed_ms={} model={}",
        commit_start.elapsed().as_millis(),
        redlnx_common::trace::quoted(&(model_path.display()).to_string())
    );
    Ok(session)
}

/// The optimization level depends on the execution provider, never on the OS.
/// `_provider` stays in the signature because ORT scopes levels per provider:
/// a provider that needs a lower ceiling gets it here.
fn optimization_level_for_provider(_provider: ProviderChoice) -> GraphOptimizationLevel {
    GraphOptimizationLevel::Level3
}

pub(crate) fn record_provider(consumer: &str, provider: &str) {
    if let Ok(mut registry) = provider_registry().lock() {
        registry.insert(consumer.to_string(), provider.to_string());
    }
    // "Unavailable" names no engine.
    if ProviderChoice::from_label(provider).is_none() {
        return;
    }
    let graph = consumer_graphs()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(consumer)
        .cloned();
    if let Some(graph) = graph {
        static ORDER: AtomicU64 = AtomicU64::new(0);
        graph_session_registry()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                graph,
                GraphSession {
                    consumer: consumer.to_string(),
                    provider: provider.to_string(),
                    order: ORDER.fetch_add(1, Ordering::Relaxed),
                },
            );
    }
}

/// The last session a graph file loaded in this process. A released or
/// forgotten session keeps it: Settings names the engine each model ran on.
#[derive(Clone, Debug)]
pub struct GraphSession {
    pub consumer: String,
    pub provider: String,
    /// The later the session, the larger.
    pub order: u64,
}

/// Every graph file that loaded a session in this process, with its last.
pub fn graph_sessions() -> Vec<(String, GraphSession)> {
    graph_session_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .map(|(graph, session)| (graph.clone(), session.clone()))
        .collect()
}

/// The graph file of each consumer's latest session build.
fn consumer_graphs() -> &'static Mutex<HashMap<&'static str, String>> {
    static GRAPHS: OnceLock<Mutex<HashMap<&'static str, String>>> = OnceLock::new();
    GRAPHS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn graph_session_registry() -> &'static Mutex<HashMap<String, GraphSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, GraphSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Drop a consumer whose production session was replaced by a plan that no
/// longer uses it, so the status panel does not report a released session.
pub fn forget_provider(consumer: &str) {
    if let Ok(mut registry) = provider_registry().lock() {
        registry.remove(consumer);
    }
}

fn provider_registry() -> &'static Mutex<HashMap<String, String>> {
    static PROVIDERS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    PROVIDERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn downgrade_registry() -> &'static Mutex<HashMap<String, String>> {
    static DOWNGRADES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    DOWNGRADES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether the ONNX Runtime dylib RedLnx loads was built with the DirectML EP.
///
/// DML is compiled statically into `onnxruntime.dll`, and the CUDA and WebGPU
/// flavours lack it, so the core's presence says nothing. A DML build carries
/// the `DirectML.dll` delay-load import name in its image and other builds
/// never do (checked on ORT 1.24.2): a byte scan needs no ORT call. Cached per
/// dylib path, which cannot change within a process.
fn dylib_advertises_directml() -> bool {
    if !cfg!(target_os = "windows") {
        return false;
    }
    let Some(dylib) = core_dylib_path() else {
        // ORT comes from the system loader and cannot be inspected.
        return false;
    };
    static PROBES: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let probes = PROBES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = probes.lock()
        && let Some(&known) = cache.get(&dylib)
    {
        return known;
    }
    let advertises = std::fs::read(&dylib)
        .map(|bytes| {
            bytes
                .windows(b"DirectML.dll".len())
                .any(|window| window.eq_ignore_ascii_case(b"DirectML.dll"))
        })
        .unwrap_or(false);
    if let Ok(mut cache) = probes.lock() {
        cache.insert(dylib, advertises);
    }
    advertises
}

/// The panel line for one accelerated provider, from what is installed and
/// what the loaded core answered when asked to register it. A process loads
/// one runtime flavour, so installed files the core refuses mean "restart",
/// and the note must tell that apart from a broken install.
fn provider_note(provider: ProviderChoice, assets_present: bool, install_hint: &str) -> String {
    let label = provider.label();
    match (assets_present, provider_probe(provider)) {
        (_, ProviderProbe::Registered) => {
            format!("{label} is registered on the loaded ONNX Runtime.")
        }
        (true, ProviderProbe::Rejected { reason }) => format!(
            "{label} files are installed, but the loaded ONNX Runtime refused to register the \
             provider ({reason}). Restart RedLnx so the runtime installed from Settings is the \
             one loaded."
        ),
        (true, ProviderProbe::Unknown) => {
            format!("{label} files are installed; the provider is tried at the next session.")
        }
        (false, _) => format!("{label} is not installed in RedLnx runtime storage. {install_hint}"),
    }
}

fn runtime_capabilities() -> RuntimeCapabilities {
    let mut notes = Vec::new();
    let coreml_assets = cfg!(target_os = "macos");
    let directml_assets = cfg!(target_os = "windows") && dylib_advertises_directml();
    let mut cuda_assets = find_runtime_file(ORT_CUDA_PROVIDER_FILE).is_some();
    let rocm_assets = cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && find_runtime_file(ORT_ROCM_PROVIDER_FILE).is_some();
    let migraphx_assets = (cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && find_runtime_file(ORT_MIGRAPHX_PROVIDER_FILE).is_some())
        || crate::migraphx::plugin().is_some();
    // On Linux/macOS WebGPU is a separate provider library. On Windows ORT
    // 1.24.2's WebGPU plugin DLL is incomplete, so RedLnx supports the
    // upstream static layout: WebGPU lives in onnxruntime.dll and Dawn/DXC
    // DLLs sit beside it.
    let vulkan_assets = webgpu_runtime_path().is_some();

    if cfg!(target_os = "windows") {
        let has_cudart = has_any_dll_prefix(&["cudart64"]);
        let has_cudnn = has_any_dll_prefix(&["cudnn"]);
        let has_cublas = has_any_dll_prefix(&["cublas64"]);

        if !has_cudart {
            notes
                .push("CUDA runtime DLLs not found; NVIDIA acceleration is not ready.".to_string());
        }
        if !has_cudnn {
            notes.push(
                "cuDNN DLLs not found in RedLnx runtime storage; NVIDIA acceleration is incomplete."
                    .to_string(),
            );
        }
        if !has_cublas {
            notes.push("cuBLAS DLLs not found; CUDA inference may fail and fall back.".to_string());
        }
        cuda_assets = cuda_assets && has_cudart && has_cudnn && has_cublas;

        notes.push(provider_note(
            ProviderChoice::Cuda,
            cuda_assets,
            "Download the NVIDIA CUDA runtime from Settings > AI Engines.",
        ));
        notes.push(provider_note(
            ProviderChoice::Vulkan,
            vulkan_assets,
            "Install the Vulkan/WebGPU runtime from Settings > AI Engines for AMD, Intel and \
             integrated GPUs.",
        ));
        notes.push(provider_note(
            ProviderChoice::DirectML,
            directml_assets,
            "Install the DirectML-flavored runtime from Settings > AI Engines.",
        ));
        if requested_device() == "cuda" && !cuda_assets {
            notes.push(
                "CUDA was requested but runtime DLLs are incomplete; RedLnx will use CPU fallback."
                    .to_string(),
            );
        }
        if requested_device() == "directml" && !directml_assets {
            notes.push(
                "DirectML was requested but the loaded ONNX Runtime does not provide \
                 it; RedLnx will use CPU fallback."
                    .to_string(),
            );
        }
    } else if cfg!(target_os = "macos") {
        notes.push(provider_note(
            ProviderChoice::CoreML,
            coreml_assets,
            "CoreML ships with macOS; a rejection means the loaded runtime was built without it.",
        ));
        if !cuda_assets {
            notes.push(
                "CUDA provider library not found; Apple builds will prefer CoreML or CPU fallback."
                    .to_string(),
            );
        }
    } else {
        notes.push(provider_note(
            ProviderChoice::Cuda,
            cuda_assets,
            "Download the CUDA runtime from Settings > AI Engines.",
        ));
        notes.push(provider_note(
            ProviderChoice::Rocm,
            rocm_assets,
            "Install the ROCm provider library for AMD acceleration.",
        ));
        if migraphx_assets {
            notes.push(provider_note(ProviderChoice::MiGraphX, true, ""));
        }
        notes.push(provider_note(
            ProviderChoice::Vulkan,
            vulkan_assets,
            "Install the WebGPU/Vulkan runtime from Settings > AI Engines.",
        ));
        if !cuda_assets && !rocm_assets && !migraphx_assets && !vulkan_assets {
            notes.push(
                "No Linux GPU provider library found; ONNX Runtime will use CPU fallback."
                    .to_string(),
            );
        }
    }

    RuntimeCapabilities {
        cuda_assets,
        rocm_assets,
        migraphx_assets,
        vulkan_assets,
        coreml_assets,
        directml_assets,
        tensorrt_rtx_assets: cuda_assets && crate::tensorrt_rtx::plugin_path().is_some(),
        notes,
    }
}

/// The directory the loaded core sits in: the core this process committed,
/// else the one the app published before committing it. The NR worker runs
/// without `ORT_DYLIB_PATH` (`LEGACY_NR_ENV_KEYS`) and names its core itself.
fn loaded_core_dir() -> Option<PathBuf> {
    if let Some(core) = loaded_core_path() {
        return core.parent().map(Path::to_path_buf);
    }
    let dylib_path = std::env::var("ORT_DYLIB_PATH").ok()?;
    let dylib_path = PathBuf::from(dylib_path.trim());
    (!dylib_path.as_os_str().is_empty())
        .then(|| dylib_path.parent().map(Path::to_path_buf))
        .flatten()
}

/// `true` when the loaded core lives in its own directory directly under the
/// managed runtime root — the per-flavour layout.
///
/// That directory is then exclusive: only its provider libraries and their
/// dependencies count. A legacy flat root holds another flavour's files, and
/// counting them promises a provider the loaded core cannot register. Pure
/// path logic, so no platform branch.
fn core_dir_is_exclusive(core_dir: &Path, runtime_root: &Path) -> bool {
    core_dir != runtime_root && core_dir.parent() == Some(runtime_root)
}

fn runtime_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    let core_dir = loaded_core_dir();
    let runtime_root = std::env::var("REDLNX_RUNTIME_DIR").ok().map(PathBuf::from);
    if let Some(core_dir) = core_dir.as_ref() {
        push_unique_dir(&mut dirs, core_dir.clone());
    }
    let scoped_to_flavour = match (core_dir.as_ref(), runtime_root.as_ref()) {
        (Some(core_dir), Some(root)) => core_dir_is_exclusive(core_dir, root),
        _ => false,
    };
    if scoped_to_flavour {
        // A shipped flavour carries every dependency beside its core; files
        // elsewhere (legacy root, other flavour, system CUDA) are not its own.
        return dirs;
    }
    if let Some(runtime_root) = runtime_root {
        push_unique_dir(&mut dirs, runtime_root);
    }
    if let Some(ld_library_path) = std::env::var_os("LD_LIBRARY_PATH") {
        for dir in std::env::split_paths(&ld_library_path) {
            push_unique_dir(&mut dirs, dir);
        }
    }
    if let Some(dyld_library_path) = std::env::var_os("DYLD_LIBRARY_PATH") {
        for dir in std::env::split_paths(&dyld_library_path) {
            push_unique_dir(&mut dirs, dir);
        }
    }
    if let Some(rocm_root) = std::env::var_os("ROCM_PATH").or_else(|| std::env::var_os("HIP_PATH"))
    {
        let rocm_root = PathBuf::from(rocm_root);
        push_unique_dir(&mut dirs, rocm_root.join("lib"));
        push_unique_dir(&mut dirs, rocm_root.join("lib64"));
    }
    if cfg!(target_os = "linux") {
        push_unique_dir(&mut dirs, PathBuf::from("/opt/rocm/lib"));
        push_unique_dir(&mut dirs, PathBuf::from("/opt/rocm/lib64"));
        push_unique_dir(&mut dirs, PathBuf::from("/usr/local/lib"));
        push_unique_dir(&mut dirs, PathBuf::from("/usr/lib64"));
        push_unique_dir(&mut dirs, PathBuf::from("/usr/lib"));
    }

    // Windows takes CUDA only from the flavour RedLnx installs, never from a
    // system toolkit or the PATH.
    if cfg!(target_os = "windows") {
        return dirs;
    }

    if let Some(cuda_root) = std::env::var_os("CUDA_PATH") {
        let cuda_bin = PathBuf::from(&cuda_root).join("bin");
        push_unique_dir(&mut dirs, cuda_bin.clone());
        // CUDA 13.x moved DLLs to bin\x64\
        push_unique_dir(&mut dirs, cuda_bin.join("x64"));
    }
    if let Some(cudnn_root) = std::env::var_os("CUDNN_PATH") {
        let cudnn_bin = PathBuf::from(&cudnn_root).join("bin");
        push_unique_dir(&mut dirs, cudnn_bin.clone());
        // cuDNN 9.x nests under bin\<cuda_version>\x64\
        push_subdirs_recursive(&mut dirs, &cudnn_bin, 2);
    }

    let path_entries = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_entries) {
        push_unique_dir(&mut dirs, dir);
    }

    dirs
}

fn find_runtime_file(file_name: &str) -> Option<PathBuf> {
    runtime_search_dirs()
        .into_iter()
        .map(|dir| dir.join(file_name))
        .find(|candidate| candidate.exists())
}

#[cfg(target_os = "windows")]
fn webgpu_runtime_path() -> Option<PathBuf> {
    if let Some(plugin_provider) = find_runtime_file(ORT_WEBGPU_PROVIDER_FILE) {
        return Some(plugin_provider);
    }

    let ort_dylib = find_runtime_file(ORT_DYLIB_FILE)?;
    let dawn = find_runtime_file(ORT_WEBGPU_DAWN_FILE)?;
    find_runtime_file(ORT_DXCOMPILER_FILE)?;

    if ort_dylib.exists() { Some(dawn) } else { None }
}

#[cfg(not(target_os = "windows"))]
fn webgpu_runtime_path() -> Option<PathBuf> {
    // A real, separate provider library, if one is present (legacy layout).
    if let Some(plugin_provider) = find_runtime_file(ORT_WEBGPU_PROVIDER_FILE) {
        return Some(plugin_provider);
    }
    // Built-in layout: WebGPU is compiled into the core dylib, so its presence
    // makes WebGPU eligible and the first registration settles it.
    core_dylib_path()
}

// The ONNX Runtime core dylib RedLnx loads: the explicit `ORT_DYLIB_PATH` (set
// at startup by the app's runtime setup) first, else the first core dylib in
// the runtime search dirs. Used by the WebGPU readiness gate (non-Windows
// built-in layout) and by the DirectML byte-probe (Windows).
pub(crate) fn core_dylib_path() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("ORT_DYLIB_PATH") {
        let explicit = PathBuf::from(explicit.trim());
        if !explicit.as_os_str().is_empty() && explicit.is_file() {
            return Some(explicit);
        }
    }
    find_runtime_file(ORT_DYLIB_FILE)
}

fn has_any_dll_prefix(prefixes: &[&str]) -> bool {
    runtime_search_dirs()
        .into_iter()
        .any(|dir| match std::fs::read_dir(&dir) {
            Ok(entries) => entries.filter_map(|entry| entry.ok()).any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .map(|name| {
                        let lower = name.to_ascii_lowercase();
                        lower.ends_with(".dll")
                            && prefixes.iter().any(|prefix| lower.starts_with(prefix))
                    })
                    .unwrap_or(false)
            }),
            Err(_) => false,
        })
}

/// Walk up to `max_depth` levels of subdirectories, adding any that contain
/// at least one `.dll` file.  Used to discover cuDNN / CUDA DLLs that live in
/// nested version-specific folders (e.g. `CUDNN\v9.21\bin\13.2\x64\`).
fn push_subdirs_recursive(dirs: &mut Vec<PathBuf>, root: &Path, max_depth: u8) {
    if max_depth == 0 || !root.is_dir() {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                push_unique_dir(dirs, path.clone());
                push_subdirs_recursive(dirs, &path, max_depth - 1);
            }
        }
    }
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, dir: PathBuf) {
    if dirs.iter().any(|candidate| candidate == &dir) {
        return;
    }
    dirs.push(dir);
}

/// The ONNX Runtime dylib a test can initialize: the staged app runtime or the
/// managed runtime dir. It is a build artefact, not a repo file, so a test
/// that needs it reports a skip when it is absent.
#[cfg(test)]
pub(crate) fn test_ort_dylib() -> Option<PathBuf> {
    [
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/app/gen/runtime")
            .join(ORT_DYLIB_FILE),
        crate::managed_runtime::default_runtime_assets_dir().join(ORT_DYLIB_FILE),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "numeric_locale_gpu_tests.rs"]
mod numeric_locale_gpu_tests;
