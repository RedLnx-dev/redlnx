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
// Persisted export preferences and per-photo admission: each photo waits once
// for its declared need in the RAM render part, its device need included on
// unified memory. Photo dispatch waits outside Rayon so nested operators can
// use their pool.

use redlnx_app::app_paths::JsonConfig;
use serde::{Deserialize, Serialize};

/// Settings-backed export performance config, persisted as JSON alongside the
/// store. The Settings "Export performance" control is its only writer.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPerfConfig {
    /// Whether the export may develop on the GPU (default on). Off pins the
    /// whole export to the CPU rows, the reference path of the determinism
    /// contract, for a render reproducible bit-for-bit on another machine. A
    /// setting, not a cargo feature, so switching needs no rebuild.
    #[serde(default = "gpu_export_default")]
    pub gpu_export: bool,
}

fn gpu_export_default() -> bool {
    true
}

impl Default for ExportPerfConfig {
    fn default() -> Self {
        Self {
            gpu_export: gpu_export_default(),
        }
    }
}

/// The machine's RAM and GPU memory, which the Settings memory share applies to.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPerfMemory {
    pub total_bytes: u64,
    pub device_bytes: Option<u64>,
}

static CONFIG: JsonConfig<ExportPerfConfig> =
    JsonConfig::new("export-perf-config.json", "export perf config");

fn config_snapshot() -> ExportPerfConfig {
    CONFIG.snapshot()
}

fn persist_config(config: &ExportPerfConfig) -> Result<(), String> {
    CONFIG.persist(config)
}

/// Hand the render the arm the user chose. Every export entry point calls this
/// before its first photo, so a Settings change lands on the next export
/// without a restart.
///
/// The GPU context is initialized here, not just read: the admission gate never
/// creates one, so an export starting before the startup warmup would take the
/// CPU rows at ~19% of the wall, silently.
pub(crate) fn apply_gpu_arm() {
    #[cfg(feature = "gpu")]
    {
        let arm = config_snapshot().gpu_export;
        redlnx_render::gpu::export_admission::set_enabled(arm);
        if arm {
            let _ = redlnx_render::gpu::context::try_init();
        }
    }
}

/// One photo's job and its reservation for the whole develop, the same for
/// the editor's export, a batch, a multi-target export and the denoise
/// precompute.
pub(crate) struct PhotoClaim {
    _memory: redlnx_common::resource_budget::Permit,
    job: redlnx_common::resource_budget::Job,
}

impl PhotoClaim {
    /// Run the photo's develop as its job: a stage that waits for memory never
    /// waits on what the photo already holds (`resource_budget::Job`).
    pub(crate) fn run<R>(&self, develop: impl FnOnce() -> R) -> R {
        self.job.enter(develop)
    }
}

/// Open a photo's job and wait, after the editor's render in progress, for
/// its declared need (`resource_budget::reserve_photo`). The permit releases
/// on error, cancellation or panic; `None` = aborted.
pub(crate) fn claim_slot(
    memory: redlnx_app::export_budget::PhotoMemory,
    should_abort: impl Fn() -> bool,
) -> Option<PhotoClaim> {
    if !redlnx_app::governor::governor().yield_to_render(&should_abort) {
        return None;
    }
    let job = redlnx_common::resource_budget::Job::new();
    let permit = job.enter(|| {
        redlnx_common::resource_budget::reserve_photo(memory.host, memory.device, should_abort)
    })?;
    Some(PhotoClaim {
        _memory: permit,
        job,
    })
}

#[tauri::command]
pub fn export_perf_config_get() -> ExportPerfConfig {
    config_snapshot()
}

#[tauri::command]
pub fn export_perf_config_set(config: ExportPerfConfig) -> Result<ExportPerfConfig, String> {
    persist_config(&config)?;
    Ok(config)
}

/// RAM and GPU memory, for the Settings line that states what the share is of.
#[tauri::command]
pub fn export_perf_memory() -> ExportPerfMemory {
    let (total_bytes, device_bytes) = redlnx_common::resource_budget::totals();
    ExportPerfMemory {
        total_bytes,
        device_bytes,
    }
}

/// What the device could not hold since the last call: photos developed in
/// bands, rows that ran on the CPU. The export runner tells the user.
#[tauri::command]
pub fn export_device_notices() -> Vec<String> {
    #[cfg(feature = "gpu")]
    {
        redlnx_render::gpu::export_admission::take_notices()
    }
    #[cfg(not(feature = "gpu"))]
    {
        Vec::new()
    }
}
