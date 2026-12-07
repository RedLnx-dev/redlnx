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
//
// Immutable product policy for the complete AI-NR route.  Settings and the
// runtime/GPU inventories are projected here once; render and worker code must
// not rediscover that policy through process environment variables.

use std::path::PathBuf;

#[cfg(feature = "render-audit")]
static SENSOR_STITCH_AUDIT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "render-audit")]
static SENSOR_AUDIT_SAMPLES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "render-audit")]
static SENSOR_AUDIT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Opt-in CPU oracle columns for the existing denoise measurement harness.
#[cfg(feature = "render-audit")]
pub fn set_sensor_stitch_audit(enabled: bool) {
    SENSOR_AUDIT_SAMPLES.store(0, std::sync::atomic::Ordering::Relaxed);
    SENSOR_AUDIT_FAILED.store(false, std::sync::atomic::Ordering::Relaxed);
    SENSOR_STITCH_AUDIT.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "render-audit")]
pub fn sensor_stitch_audit_samples() -> usize {
    if SENSOR_AUDIT_FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        0
    } else {
        SENSOR_AUDIT_SAMPLES.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[cfg(feature = "ai-denoise")]
pub(crate) fn sensor_stitch_audit_enabled() -> bool {
    #[cfg(feature = "render-audit")]
    return SENSOR_STITCH_AUDIT.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "render-audit"))]
    false
}

#[cfg(all(feature = "ai-denoise", feature = "render-audit"))]
pub(crate) fn audit_sensor_samples(
    stage: &str,
    pairs: impl Iterator<Item = (f32, f32)>,
    tolerance: f32,
) -> Result<(), String> {
    let mut max_abs = 0.0_f32;
    let mut squares = 0.0_f64;
    let mut nonfinite = 0_usize;
    let mut count = 0_usize;
    for (actual, expected) in pairs {
        count += 1;
        if !actual.is_finite() || !expected.is_finite() {
            nonfinite += 1;
            continue;
        }
        let delta = (actual - expected).abs();
        max_abs = max_abs.max(delta);
        squares += f64::from(delta).powi(2);
    }
    let rms = (squares / count.max(1) as f64).sqrt();
    redlnx_common::trace_event!(
        "sensor_denoise_gpu_oracle",
        "stage={} samples={} max_abs={} rms={} nonfinite={} tolerance={}",
        stage,
        count,
        max_abs,
        rms,
        nonfinite,
        tolerance
    );
    if count == 0 || nonfinite != 0 || max_abs > tolerance {
        SENSOR_AUDIT_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        return Err(format!(
            "{stage} GPU oracle failed: samples={count} max_abs={max_abs} rms={rms} nonfinite={nonfinite} tolerance={tolerance}"
        ));
    }
    if stage == "stitch-half-grid" {
        SENSOR_AUDIT_SAMPLES.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HostPlatform {
    Windows,
    Linux,
    MacOs,
    Other,
}

impl HostPlatform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::MacOs => "macos",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AdapterVendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Other,
    Unavailable,
}

impl AdapterVendor {
    pub fn from_pci(vendor: u32) -> Self {
        match vendor {
            0x10de => Self::Nvidia,
            0x1002 => Self::Amd,
            0x8086 => Self::Intel,
            0x106b => Self::Apple,
            0 => Self::Unavailable,
            _ => Self::Other,
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Nvidia => "nvidia",
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Apple => "apple",
            Self::Other => "other",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShaderBackend {
    Dx12,
    Vulkan,
    Metal,
    Unavailable,
}

impl ShaderBackend {
    pub fn from_wgpu_label(label: &str) -> Self {
        match label.trim().to_ascii_lowercase().as_str() {
            "dx12" => Self::Dx12,
            "vulkan" => Self::Vulkan,
            "metal" => Self::Metal,
            _ => Self::Unavailable,
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Dx12 => "dx12",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum NrProvider {
    Cuda,
    Rocm,
    MiGraphX,
    NcnnVulkan,
    WebGpu,
    DirectMl,
    CoreMl,
    Cpu,
}

impl NrProvider {
    pub fn from_setting(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cuda" => Some(Self::Cuda),
            "rocm" => Some(Self::Rocm),
            "migraphx" => Some(Self::MiGraphX),
            "ncnn-vulkan" | "ncnn" => Some(Self::NcnnVulkan),
            "vulkan" | "webgpu" => Some(Self::WebGpu),
            "directml" => Some(Self::DirectMl),
            "metal" | "coreml" => Some(Self::CoreMl),
            "cpu" => Some(Self::Cpu),
            _ => None,
        }
    }

    /// Exact label understood by redlnx-ml's provider registry.
    pub fn runtime_label(self) -> &'static str {
        match self {
            Self::Cuda => "CUDA",
            Self::Rocm => "ROCm",
            Self::MiGraphX => "MIGraphX",
            Self::NcnnVulkan => "ncnn-Vulkan",
            Self::WebGpu => "Vulkan",
            Self::DirectMl => "DirectML",
            Self::CoreMl => "CoreML",
            Self::Cpu => "CPU",
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Rocm => "rocm",
            Self::MiGraphX => "migraphx",
            Self::NcnnVulkan => "ncnn-vulkan",
            Self::WebGpu => "vulkan",
            Self::DirectMl => "directml",
            Self::CoreMl => "metal",
            Self::Cpu => "cpu",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DevicePolicy {
    Auto,
    Explicit(NrProvider),
}

impl DevicePolicy {
    pub fn from_setting(value: &str) -> Self {
        let normalized = value.trim().to_ascii_lowercase();
        if normalized == "auto" || normalized.is_empty() {
            Self::Auto
        } else {
            NrProvider::from_setting(&normalized).map_or(Self::Auto, Self::Explicit)
        }
    }

    pub fn wire_name(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Explicit(provider) => provider.wire_name(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum NrVariantPolicy {
    Auto,
    Linear,
    Bayer,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NrRuntimeIdentity {
    pub dylib_path: Option<PathBuf>,
    pub build: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NrAdapterIdentity {
    pub name: String,
    pub vendor: AdapterVendor,
    pub device: u32,
    pub backend: ShaderBackend,
    pub driver: String,
}

impl NrAdapterIdentity {
    pub fn unavailable() -> Self {
        Self {
            name: "unavailable".to_string(),
            vendor: AdapterVendor::Unavailable,
            device: 0,
            backend: ShaderBackend::Unavailable,
            driver: String::new(),
        }
    }

    pub fn fingerprint(&self) -> String {
        format!(
            "{}:{}:{:04x}:{}:{}",
            self.name,
            self.vendor.wire_name(),
            self.device,
            self.backend.wire_name(),
            self.driver
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NrModelPaths {
    pub linear: Option<PathBuf>,
    pub bayer: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NcnnDevice {
    pub index: i32,
    pub vendor: u32,
    pub device: u32,
    pub kind: i32,
    pub fp16_storage: bool,
    pub cooperative_matrix: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NcnnPlan {
    pub device: NcnnDevice,
    pub model_dir: PathBuf,
    pub cache_dir: PathBuf,
}

pub fn matching_ncnn_device(
    adapter: &NrAdapterIdentity,
    devices: &[NcnnDevice],
) -> Option<NcnnDevice> {
    let vendor = match adapter.vendor {
        AdapterVendor::Amd => 0x1002,
        AdapterVendor::Intel => 0x8086,
        AdapterVendor::Apple => 0x106b,
        AdapterVendor::Nvidia | AdapterVendor::Other | AdapterVendor::Unavailable => return None,
    };
    devices.iter().copied().find(|device| {
        device.vendor == vendor
            // Apple silicon has one GPU and Metal gives no device id to match.
            && (adapter.vendor == AdapterVendor::Apple || device.device == adapter.device)
            && device.kind != 3
            && device.fp16_storage
    })
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NrExecutionPlan {
    pub host: HostPlatform,
    pub device_policy: DevicePolicy,
    /// Normalized Settings order, kept for diagnostics and worker transport.
    pub settings_priority: Vec<NrProvider>,
    pub runtime: NrRuntimeIdentity,
    pub adapter: NrAdapterIdentity,
    pub models: NrModelPaths,
    #[serde(default)]
    pub ncnn: Option<NcnnPlan>,
    pub providers: Vec<NrProvider>,
    pub cpu_fallback: bool,
    pub variant: NrVariantPolicy,
    pub tile: usize,
    pub overlap: usize,
}

#[derive(Clone, Debug)]
pub struct NrPlanInput {
    pub host: HostPlatform,
    pub device: String,
    pub priority: Vec<String>,
    pub runtime: NrRuntimeIdentity,
    pub adapter: NrAdapterIdentity,
    /// Providers the loaded runtime can honestly attempt in this process.
    pub available: Vec<NrProvider>,
    pub models: NrModelPaths,
    pub ncnn: Option<NcnnPlan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrCfa {
    Bayer,
    XTrans,
    Linear,
    Other,
}

impl NrCfa {
    pub fn from_frame(frame: &redlnx_core::RawLinearFrame) -> Self {
        if frame.cpp() != 1 {
            return Self::Linear;
        }
        match frame.cfa().map(|cfa| (cfa.width, cfa.height)) {
            Some((2, 2)) => Self::Bayer,
            Some((6, 6)) => Self::XTrans,
            _ => Self::Other,
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Bayer => "bayer",
            Self::XTrans => "x-trans",
            Self::Linear => "linear",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NrDemosaic {
    WgpuRcd,
    WgpuMarkesteijn,
    OnnxBayer,
    CpuFallback(String),
}

impl NrDemosaic {
    pub fn wire_name(&self) -> &'static str {
        match self {
            Self::WgpuRcd => "wgpu-rcd",
            Self::WgpuMarkesteijn => "wgpu-markesteijn",
            Self::OnnxBayer => "onnx-bayer",
            Self::CpuFallback(_) => "cpu-fallback",
        }
    }

    pub fn fallback_reason(&self) -> &str {
        match self {
            Self::CpuFallback(reason) => reason,
            _ => "none",
        }
    }
}

pub struct NrLedger<'a> {
    pub cfa: NrCfa,
    pub demosaic: NrDemosaic,
    pub nr: &'static str,
    pub consumer: &'static str,
    pub provider: &'a str,
    pub plan: &'a NrExecutionPlan,
    pub provisional: bool,
    pub session_reused: bool,
    pub plane_reused: bool,
    pub tier_reused: bool,
    pub shader_us: u128,
    pub onnx_us: u128,
}

impl NrLedger<'_> {
    pub fn trace(&self) {
        redlnx_common::trace_event!(
            "ai_nr_frame_ledger",
            "cfa={} demosaic={} demosaic_fallback_reason={} nr={} consumer={} ep={} shader_backend={} adapter={} ncnn_requested={} ncnn_matched={} runtime={} provisional={} session_reused={} plane_reused={} tier_reused={} shader_us={} onnx_us={}",
            self.cfa.wire_name(),
            self.demosaic.wire_name(),
            self.demosaic.fallback_reason(),
            self.nr,
            self.consumer,
            self.provider,
            self.plan.adapter.backend.wire_name(),
            redlnx_common::trace::quoted(&(self.plan.adapter.fingerprint()).to_string()),
            self.plan
                .settings_priority
                .contains(&NrProvider::NcnnVulkan),
            self.plan.ncnn.is_some(),
            redlnx_common::trace::quoted(
                &(self
                    .plan
                    .runtime
                    .dylib_path
                    .as_deref()
                    .map_or_else(|| "system".to_string(), |path| path.display().to_string(),))
                .to_string()
            ),
            self.provisional,
            self.session_reused,
            self.plane_reused,
            self.tier_reused,
            self.shader_us,
            self.onnx_us
        );
    }
}

impl NrExecutionPlan {
    pub const TILE: usize = 1024;
    pub const OVERLAP: usize = 96;

    pub fn resolve(input: NrPlanInput) -> Self {
        let policy = DevicePolicy::from_setting(&input.device);
        let mut settings_priority = input
            .priority
            .iter()
            .filter_map(|provider| NrProvider::from_setting(provider))
            .collect::<Vec<_>>();
        settings_priority.retain(|provider| *provider != NrProvider::Cpu);
        dedup(&mut settings_priority);

        if input.ncnn.is_some() && !settings_priority.contains(&NrProvider::NcnnVulkan) {
            let before = settings_priority
                .iter()
                .position(|provider| matches!(provider, NrProvider::WebGpu | NrProvider::CoreMl))
                .unwrap_or(settings_priority.len());
            settings_priority.insert(before, NrProvider::NcnnVulkan);
        }

        // Apple: CoreML runs TreeNet on the GPU through MPSGraph more than
        // twice as fast as WebGPU on Metal (M4 Pro), so it leads there.
        if input.host == HostPlatform::MacOs && policy == DevicePolicy::Auto {
            settings_priority.retain(|provider| *provider != NrProvider::CoreMl);
            settings_priority.insert(0, NrProvider::CoreMl);
        }

        let permitted = platform_chain(input.host);
        let requested = match policy {
            DevicePolicy::Auto => settings_priority.clone(),
            DevicePolicy::Explicit(NrProvider::Cpu) => vec![NrProvider::Cpu],
            DevicePolicy::Explicit(provider) => vec![provider],
        };
        let mut providers = requested
            .into_iter()
            .filter(|provider| {
                *provider == NrProvider::Cpu
                    || (permitted.contains(provider) && input.available.contains(provider))
            })
            .collect::<Vec<_>>();
        dedup(&mut providers);
        let cpu_fallback = matches!(policy, DevicePolicy::Auto);
        if cpu_fallback {
            providers.push(NrProvider::Cpu);
        }

        Self {
            host: input.host,
            device_policy: policy,
            settings_priority,
            runtime: input.runtime,
            adapter: input.adapter,
            models: input.models,
            ncnn: input.ncnn,
            providers,
            cpu_fallback,
            variant: NrVariantPolicy::Auto,
            tile: Self::TILE,
            overlap: Self::OVERLAP,
        }
    }

    pub fn provider_labels(&self) -> Vec<String> {
        if self.device_policy == DevicePolicy::Explicit(NrProvider::NcnnVulkan) {
            return [
                NrProvider::WebGpu.runtime_label(),
                NrProvider::Cpu.runtime_label(),
            ]
            .into_iter()
            .map(str::to_string)
            .collect();
        }
        self.providers
            .iter()
            .filter(|provider| **provider != NrProvider::NcnnVulkan)
            .map(|provider| provider.runtime_label().to_string())
            .collect()
    }

    pub fn identity(&self) -> String {
        format!(
            "host={};device={};runtime={};adapter={};providers={}",
            self.host.wire_name(),
            self.device_policy.wire_name(),
            self.runtime
                .dylib_path
                .as_deref()
                .map_or_else(|| "system".to_string(), |path| path.display().to_string()),
            self.adapter.fingerprint(),
            self.providers
                .iter()
                .map(|provider| provider.wire_name())
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

fn dedup(providers: &mut Vec<NrProvider>) {
    let mut seen = Vec::new();
    providers.retain(|provider| {
        if seen.contains(provider) {
            false
        } else {
            seen.push(*provider);
            true
        }
    });
}

/// Host-level ONNX provider inventory. The shader adapter's vendor is
/// deliberately not an input: the GPU running WGSL and the execution
/// provider running ONNX can be different devices (Intel/AMD display +
/// discrete CUDA), so availability comes from runtime probes, never from
/// what WGPU picked for shaders.
fn platform_chain(host: HostPlatform) -> Vec<NrProvider> {
    match host {
        HostPlatform::Windows => vec![
            NrProvider::Cuda,
            NrProvider::MiGraphX,
            NrProvider::NcnnVulkan,
            NrProvider::WebGpu,
            NrProvider::DirectMl,
        ],
        HostPlatform::Linux => vec![
            NrProvider::Cuda,
            NrProvider::Rocm,
            NrProvider::MiGraphX,
            NrProvider::NcnnVulkan,
            NrProvider::WebGpu,
        ],
        HostPlatform::MacOs => vec![NrProvider::WebGpu, NrProvider::CoreMl],
        HostPlatform::Other => Vec::new(),
    }
}

#[cfg(test)]
#[path = "nr_execution_tests.rs"]
mod tests;
