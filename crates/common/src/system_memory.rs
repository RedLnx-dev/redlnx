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

//! Physical memory, including container limits. Swap is never counted.

#[derive(Clone, Copy, Debug, Default)]
pub struct MemorySnapshot {
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

pub fn snapshot() -> MemorySnapshot {
    platform_snapshot()
}

#[cfg(target_os = "linux")]
fn field_bytes(text: &str, field: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        line.strip_prefix(field)?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    })
}

#[cfg(target_os = "linux")]
fn cgroup_path() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let membership = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let group = membership
        .lines()
        .find_map(|line| line.strip_prefix("0::"))?;
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    for line in mounts.lines() {
        let Some((mount, _)) = line.split_once(" - cgroup2 ") else {
            continue;
        };
        let fields: Vec<_> = mount.split_whitespace().collect();
        let unescape = |s: &str| {
            s.replace("\\040", " ")
                .replace("\\011", "\t")
                .replace("\\134", "\\")
        };
        let root = std::path::PathBuf::from(unescape(fields.get(3)?));
        let mount = std::path::PathBuf::from(unescape(fields.get(4)?));
        let relative = std::path::Path::new(group).strip_prefix(&root).ok()?;
        return Some((mount.join(relative), mount));
    }
    None
}

#[cfg(target_os = "linux")]
fn constrain_group(sample: &mut MemorySnapshot, path: &std::path::Path) {
    let read = |name: &str| {
        std::fs::read_to_string(path.join(name))
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
    };
    let Some(current) = read("memory.current") else {
        return;
    };
    if let Some(maximum) = read("memory.max") {
        sample.total_bytes = Some(
            sample
                .total_bytes
                .map_or(maximum, |total| total.min(maximum)),
        );
    }
    for limit in [read("memory.high"), read("memory.max")]
        .into_iter()
        .flatten()
    {
        let available = limit.saturating_sub(current);
        sample.available_bytes = Some(
            sample
                .available_bytes
                .map_or(available, |old| old.min(available)),
        );
    }
}

#[cfg(target_os = "linux")]
fn platform_snapshot() -> MemorySnapshot {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut sample = MemorySnapshot {
        total_bytes: field_bytes(&text, "MemTotal:"),
        available_bytes: field_bytes(&text, "MemAvailable:"),
    };
    if let Some((path, mount)) = cgroup_path() {
        for ancestor in path.ancestors().take_while(|path| path.starts_with(&mount)) {
            constrain_group(&mut sample, ancestor);
        }
    }
    sample
}

#[cfg(windows)]
fn platform_snapshot() -> MemorySnapshot {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the API writes a size-tagged, initialized C integer structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return MemorySnapshot::default();
    }
    MemorySnapshot {
        total_bytes: Some(status.ullTotalPhys),
        available_bytes: Some(status.ullAvailPhys),
    }
}

#[cfg(target_os = "macos")]
fn sysctl_value<T: Default>(name: &std::ffi::CStr) -> Option<T> {
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>();
    // SAFETY: only integer T is used; the buffer and its size match the requested sysctl.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut T).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && size == std::mem::size_of::<T>()).then_some(value)
}

#[cfg(target_os = "macos")]
fn platform_snapshot() -> MemorySnapshot {
    // `libc` deprecates its mach bindings (they live in the `mach2` crate)
    // and dropped `mach_port_deallocate`; declare the three we call instead of
    // taking on a dependency. `mach_task_self()` is this global in the SDK.
    unsafe extern "C" {
        static mach_task_self_: libc::mach_port_t;
        fn mach_host_self() -> libc::mach_port_t;
        fn mach_port_deallocate(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
        ) -> libc::kern_return_t;
    }
    let total = sysctl_value::<u64>(c"hw.memsize");
    // SAFETY: host_statistics64 receives the matching flavor, count and C structure.
    let available = unsafe {
        let mut info: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let host = mach_host_self();
        let result = libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            (&mut info as *mut libc::vm_statistics64).cast(),
            &mut count,
        );
        mach_port_deallocate(mach_task_self_, host);
        // speculative_count is already part of free_count; compressor pages are not free.
        (result == libc::KERN_SUCCESS).then(|| {
            (u64::from(info.free_count) + u64::from(info.inactive_count))
                * libc::vm_page_size as u64
        })
    };
    MemorySnapshot {
        total_bytes: total,
        available_bytes: available,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn platform_snapshot() -> MemorySnapshot {
    MemorySnapshot::default()
}

/// This process's resident memory and its peak so far, for measuring what a
/// model run actually allocates. The peak never decreases.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMemory {
    pub resident_bytes: Option<u64>,
    pub peak_bytes: Option<u64>,
}

#[cfg(target_os = "linux")]
pub fn process_memory() -> ProcessMemory {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    ProcessMemory {
        resident_bytes: field_bytes(&status, "VmRSS:"),
        peak_bytes: field_bytes(&status, "VmHWM:"),
    }
}

#[cfg(windows)]
pub fn process_memory() -> ProcessMemory {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the API fills a size-tagged counter structure for the
    // pseudo-handle of the current process, which needs no closing.
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } == 0 {
        return ProcessMemory::default();
    }
    ProcessMemory {
        resident_bytes: Some(counters.WorkingSetSize as u64),
        peak_bytes: Some(counters.PeakWorkingSetSize as u64),
    }
}

#[cfg(target_os = "macos")]
pub fn process_memory() -> ProcessMemory {
    // SAFETY: getrusage fills a plain C structure for the calling process.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let peak = (unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } == 0)
        .then(|| u64::try_from(usage.ru_maxrss).ok())
        .flatten();
    ProcessMemory {
        resident_bytes: None,
        peak_bytes: peak,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn process_memory() -> ProcessMemory {
    ProcessMemory::default()
}

/// The GPU memory the DRM drivers attribute to this process, every engine's
/// allocations included (wgpu, the ONNX providers, the webview), from
/// `/proc/self/fdinfo`. Linux only; zero elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrmMemory {
    pub clients: u64,
    pub vram: u64,
    pub gtt: u64,
    pub cpu: u64,
}

/// One DRM client is reachable through several file descriptors: each is
/// counted once, at the largest figure its descriptors report.
pub fn drm_memory() -> DrmMemory {
    let Ok(entries) = std::fs::read_dir("/proc/self/fdinfo") else {
        return DrmMemory::default();
    };
    let mut clients = std::collections::HashMap::<String, DrmMemory>::new();
    for entry in entries.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let fallback = entry.file_name().to_string_lossy().into_owned();
        let Some((client_id, memory)) = drm_client_memory(&text, fallback) else {
            continue;
        };
        clients
            .entry(client_id)
            .and_modify(|current| {
                current.vram = current.vram.max(memory.vram);
                current.gtt = current.gtt.max(memory.gtt);
                current.cpu = current.cpu.max(memory.cpu);
            })
            .or_insert(memory);
    }
    clients.values().fold(
        DrmMemory {
            clients: clients.len() as u64,
            ..DrmMemory::default()
        },
        |mut total, client| {
            total.vram = total.vram.saturating_add(client.vram);
            total.gtt = total.gtt.saturating_add(client.gtt);
            total.cpu = total.cpu.saturating_add(client.cpu);
            total
        },
    )
}

fn drm_client_memory(text: &str, fallback_id: String) -> Option<(String, DrmMemory)> {
    if !text.lines().any(|line| line.starts_with("drm-driver:")) {
        return None;
    }
    let client_id = text
        .lines()
        .find_map(|line| line.strip_prefix("drm-client-id:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(&fallback_id)
        .to_string();
    Some((
        client_id,
        DrmMemory {
            clients: 1,
            vram: scaled_field(text, "drm-memory-vram:").unwrap_or(0),
            gtt: scaled_field(text, "drm-memory-gtt:").unwrap_or(0),
            cpu: scaled_field(text, "drm-memory-cpu:").unwrap_or(0),
        },
    ))
}

fn scaled_field(text: &str, field: &str) -> Option<u64> {
    let rest = text.lines().find_map(|line| line.strip_prefix(field))?;
    let mut parts = rest.split_whitespace();
    let value: u64 = parts.next()?.parse().ok()?;
    let multiplier = match parts.next().unwrap_or("B") {
        "B" => 1,
        "KiB" | "kB" => 1024,
        "MiB" => 1024 * 1024,
        "GiB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    value.checked_mul(multiplier)
}
