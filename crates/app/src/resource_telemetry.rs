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
// Last-gasp memory evidence for Linux: an OOM kill is SIGKILL, so no hook can
// explain it. One flushed record per second from four views:
//
// - /proc/self/status: memory owned by the RedLnx process;
// - the process cgroup: RedLnx plus WebKit/Postgres children;
// - DRM fdinfo: memory the GPU driver attributes to RedLnx;
// - spatial allocation deltas: which labeled wgpu buffers were just created.
//
// Allocation counters are cumulative, not live VRAM; DRM fdinfo is live. Both
// together tell churn from resident allocations.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

#[cfg(feature = "gpu")]
use redlnx_render::gpu::spatial::BufferAllocationSnapshot;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const TOP_ALLOCATION_LABELS: usize = 4;

pub(crate) fn spawn() {
    match thread::Builder::new()
        .name("resource-telemetry".to_string())
        .spawn(run)
    {
        Ok(_) => redlnx_common::trace_event!(
            "resource_telemetry",
            "interval_ms={}",
            SAMPLE_INTERVAL.as_millis() as u64
        ),
        Err(error) => tracing::warn!(
            target: "redlnx_app::resource_telemetry",
            %error,
            "resource telemetry unavailable"
        ),
    }
}

fn run() {
    let cgroup = cgroup_directory();
    #[cfg(feature = "gpu")]
    let mut previous_allocations = BufferAllocationSnapshot::default();
    let mut sequence = 0_u64;

    loop {
        let process = process_status();
        let cgroup = cgroup.as_deref().map(cgroup_status).unwrap_or_default();
        let drm = redlnx_common::system_memory::drm_memory();
        let system_available =
            redlnx_app_support::system_memory::available_system_memory_bytes().unwrap_or(0);

        #[cfg(feature = "gpu")]
        let (
            gpu_created_buffers_total,
            gpu_created_bytes_total,
            gpu_created_buffers_delta,
            gpu_created_bytes_delta,
            gpu_created_top_delta,
        ) = {
            let current = redlnx_render::gpu::spatial::buffer_allocation_snapshot();
            let delta = allocation_delta(&current, &previous_allocations);
            let values = (
                current.allocations,
                current.bytes,
                delta.allocations,
                delta.bytes,
                delta.top_labels,
            );
            previous_allocations = current;
            values
        };

        #[cfg(not(feature = "gpu"))]
        let (
            gpu_created_buffers_total,
            gpu_created_bytes_total,
            gpu_created_buffers_delta,
            gpu_created_bytes_delta,
            gpu_created_top_delta,
        ) = (0_u64, 0_u64, 0_u64, 0_u64, String::new());

        #[cfg(feature = "gpu")]
        let gpu_device_memory = match redlnx_render::gpu::context::current() {
            Some(ctx) => {
                let memory = redlnx_render::gpu::memory::snapshot(&ctx);
                format!(
                    "live_bytes={} reserved_bytes={} \
                     high_water_bytes={} reference_pixels={} live_bpx={:.3} high_water_bpx={:.3} \
                     alloc_count={} alloc_p50_bytes={} alloc_p95_bytes={} \
                     runs_completed={} runs_in_flight={}",
                    memory.live_bytes,
                    memory.reserved_bytes,
                    memory.high_water_bytes,
                    memory.reference_pixels,
                    memory.live_bytes_per_pixel,
                    memory.high_water_bytes_per_pixel,
                    memory.allocation.count,
                    memory.allocation.p50_bytes,
                    memory.allocation.p95_bytes,
                    memory.runs_completed,
                    memory.runs_in_flight,
                )
            }
            None => "no-context".to_string(),
        };

        #[cfg(not(feature = "gpu"))]
        let gpu_device_memory = "disabled".to_string();

        redlnx_common::trace_event!(
            "resource_telemetry",
            "sample={} process_rss_bytes={} process_rss_anon_bytes={} process_rss_file_bytes={} process_swap_bytes={} process_virtual_bytes={} process_rss_high_water_bytes={} process_threads={} cgroup_memory_bytes={} cgroup_memory_peak_bytes={} cgroup_swap_bytes={} cgroup_swap_peak_bytes={} cgroup_oom_events={} cgroup_oom_kill_events={} system_available_bytes={} drm_clients={} drm_vram_bytes={} drm_gtt_bytes={} drm_cpu_bytes={} gpu_created_buffers_total={} gpu_created_bytes_total={} gpu_created_buffers_delta={} gpu_created_bytes_delta={} gpu_created_top_delta={} gpu_device_memory={}",
            sequence,
            process.rss,
            process.rss_anon,
            process.rss_file,
            process.swap,
            process.virtual_size,
            process.rss_high_water,
            process.threads,
            cgroup.memory,
            cgroup.memory_peak,
            cgroup.swap,
            cgroup.swap_peak,
            cgroup.oom,
            cgroup.oom_kill,
            system_available,
            drm.clients,
            drm.vram,
            drm.gtt,
            drm.cpu,
            gpu_created_buffers_total,
            gpu_created_bytes_total,
            gpu_created_buffers_delta,
            gpu_created_bytes_delta,
            gpu_created_top_delta,
            gpu_device_memory
        );

        sequence = sequence.saturating_add(1);
        thread::sleep(SAMPLE_INTERVAL);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ProcessStatus {
    rss: u64,
    rss_anon: u64,
    rss_file: u64,
    swap: u64,
    virtual_size: u64,
    rss_high_water: u64,
    threads: u64,
}

fn process_status() -> ProcessStatus {
    let Ok(text) = fs::read_to_string("/proc/self/status") else {
        return ProcessStatus::default();
    };
    ProcessStatus {
        rss: kib_field(&text, "VmRSS:").unwrap_or(0),
        rss_anon: kib_field(&text, "RssAnon:").unwrap_or(0),
        rss_file: kib_field(&text, "RssFile:").unwrap_or(0),
        swap: kib_field(&text, "VmSwap:").unwrap_or(0),
        virtual_size: kib_field(&text, "VmSize:").unwrap_or(0),
        rss_high_water: kib_field(&text, "VmHWM:").unwrap_or(0),
        threads: plain_field(&text, "Threads:").unwrap_or(0),
    }
}

fn kib_field(text: &str, field: &str) -> Option<u64> {
    plain_field(text, field)?.checked_mul(1024)
}

fn plain_field(text: &str, field: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        line.strip_prefix(field)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CgroupStatus {
    memory: u64,
    memory_peak: u64,
    swap: u64,
    swap_peak: u64,
    oom: u64,
    oom_kill: u64,
}

fn cgroup_directory() -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    cgroup_directory_from(&text)
}

fn cgroup_directory_from(text: &str) -> Option<PathBuf> {
    let relative = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    Some(Path::new("/sys/fs/cgroup").join(relative.trim_start_matches('/')))
}

fn cgroup_status(directory: &Path) -> CgroupStatus {
    let events = read_text(directory.join("memory.events"));
    CgroupStatus {
        memory: read_number(directory.join("memory.current")).unwrap_or(0),
        memory_peak: read_number(directory.join("memory.peak")).unwrap_or(0),
        swap: read_number(directory.join("memory.swap.current")).unwrap_or(0),
        swap_peak: read_number(directory.join("memory.swap.peak")).unwrap_or(0),
        oom: plain_field(&events, "oom ").unwrap_or(0),
        oom_kill: plain_field(&events, "oom_kill ").unwrap_or(0),
    }
}

fn read_text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn read_number(path: impl AsRef<Path>) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(feature = "gpu")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct AllocationDelta {
    allocations: u64,
    bytes: u64,
    top_labels: String,
}

#[cfg(feature = "gpu")]
fn allocation_delta(
    current: &BufferAllocationSnapshot,
    previous: &BufferAllocationSnapshot,
) -> AllocationDelta {
    let previous_labels: HashMap<_, _> = previous
        .by_label
        .iter()
        .map(|entry| (entry.label.as_str(), (entry.allocations, entry.bytes)))
        .collect();
    let mut changed: Vec<_> = current
        .by_label
        .iter()
        .filter_map(|entry| {
            let (old_allocations, old_bytes) = previous_labels
                .get(entry.label.as_str())
                .copied()
                .unwrap_or_default();
            let allocations = entry.allocations.saturating_sub(old_allocations);
            let bytes = entry.bytes.saturating_sub(old_bytes);
            (allocations != 0 || bytes != 0).then_some((entry.label.as_str(), allocations, bytes))
        })
        .collect();
    changed.sort_unstable_by(|left, right| {
        right
            .2
            .cmp(&left.2)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.0.cmp(right.0))
    });
    let top_labels = changed
        .into_iter()
        .take(TOP_ALLOCATION_LABELS)
        .map(|(label, allocations, bytes)| format!("{label}:{allocations}/{bytes}"))
        .collect::<Vec<_>>()
        .join(",");

    AllocationDelta {
        allocations: current.allocations.saturating_sub(previous.allocations),
        bytes: current.bytes.saturating_sub(previous.bytes),
        top_labels,
    }
}
