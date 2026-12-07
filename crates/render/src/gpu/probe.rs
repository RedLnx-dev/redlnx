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
// Diagnostic identity and limits of the GPU the render stack uses.
//
// Nothing here enumerates an adapter: the context already holds the
// AdapterInfo and Limits it was built from, and a second wgpu::Instance could
// answer about a different adapter and pays a loader walk.

use crate::gpu::context;

/// The compute GPU, as the adapter itself reports it.
#[derive(Clone, Debug)]
pub struct AdapterSnapshot {
    pub name: String,
    /// PCI-SIG vendor id — `0x10de` NVIDIA, `0x1002` AMD, `0x8086` Intel.
    pub vendor: u32,
    pub device: u32,
    pub backend: String,
    pub driver: String,
}

/// The adapter the render stack computes on, or `None` when this machine has
/// none. Anything that needs to know which GPU is in the box asks here: the
/// display-adapter name cannot answer it (driver INFs localize it, and desktop
/// enumeration also lists virtual displays), and a second enumeration would
/// answer about a different adapter than the one doing the work.
pub fn adapter_snapshot() -> Option<AdapterSnapshot> {
    let context = context::try_init()?;
    let info = &context.adapter_info;
    Some(AdapterSnapshot {
        name: info.name.clone(),
        vendor: info.vendor,
        device: info.device,
        backend: format!("{:?}", info.backend),
        driver: format!("{} {}", info.driver, info.driver_info)
            .trim()
            .to_string(),
    })
}

/// The adapter identity only if the context is already warm; never
/// initializes. Startup-path callers (the NR plan built inside
/// `AppState::default`) must not force a cold adapter enumeration on the
/// main thread; the off-thread warmup owns that one `try_init`.
pub fn adapter_snapshot_warm() -> Option<AdapterSnapshot> {
    let lease = context::current()?;
    let info = &lease.adapter_info;
    Some(AdapterSnapshot {
        name: info.name.clone(),
        vendor: info.vendor,
        device: info.device,
        backend: format!("{:?}", info.backend),
        driver: format!("{} {}", info.driver, info.driver_info)
            .trim()
            .to_string(),
    })
}

/// Stable identity of the render adapter, for the AI-denoise capability cache
/// key. `unavailable:` when no GPU context exists — never a guess.
pub fn adapter_identity() -> String {
    let Some(context) = context::try_init() else {
        return format!(
            "unavailable:{}:{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
    };
    let info = &context.adapter_info;
    format!(
        "{}:{:04x}:{:04x}:{:?}:{}:{}:{:?}",
        info.name,
        info.vendor,
        info.device,
        info.device_type,
        info.driver,
        info.driver_info,
        info.backend
    )
}

pub fn adapter_limits_report(label: &str) -> String {
    let Some(context) = context::try_init() else {
        return format!("gpu adapter probe [{label}]: no adapter available");
    };
    let info = &context.adapter_info;
    let limits = &context.limits;
    format!(
        "gpu adapter probe [{label}]: adapter={} backend={:?} type={:?} driver={} {} | \
max_storage_buffers_per_shader_stage={} \
max_dynamic_storage_buffers_per_pipeline_layout={} \
max_compute_workgroup_storage_size={}",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info,
        limits.max_storage_buffers_per_shader_stage,
        limits.max_dynamic_storage_buffers_per_pipeline_layout,
        limits.max_compute_workgroup_storage_size,
    )
}
