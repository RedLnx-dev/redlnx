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

//! The device's own memory, the base of the fixed VRAM quota; binding limits
//! are not capacity.

use super::context::GpuContext;

pub fn unified(ctx: &GpuContext) -> bool {
    #[cfg(target_os = "macos")]
    if let Some(adapter) = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Metal>() } {
        use objc2_metal::MTLDevice;
        return adapter.raw_device().hasUnifiedMemory();
    }
    ctx.adapter_info.device_type == wgpu::DeviceType::IntegratedGpu
}

/// Device-local bytes the driver reports for the adapter, other users
/// included. `None` when the backend states no figure.
pub fn total_bytes(ctx: &GpuContext) -> Option<u64> {
    #[cfg(any(target_os = "linux", windows))]
    if let Some(adapter) = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Vulkan>() } {
        use ash::vk;
        // SAFETY: read-only query on the adapter owned by wgpu; no handle
        // escapes the guard and no resource/queue state is changed.
        let memory = unsafe {
            adapter
                .shared_instance()
                .raw_instance()
                .get_physical_device_memory_properties(adapter.raw_physical_device())
        };
        return Some(
            memory.memory_heaps[..memory.memory_heap_count as usize]
                .iter()
                .filter(|heap| heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
                .map(|heap| heap.size)
                .sum(),
        );
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_metal::MTLDevice;
        // SAFETY: only query the Metal device, retained by the wgpu adapter.
        let adapter = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Metal>() }?;
        Some(adapter.raw_device().recommendedMaxWorkingSetSize())
    }
    #[cfg(windows)]
    {
        // SAFETY: read-only DXGI query through the adapter retained by wgpu.
        // The local segment's budget is the share of video memory the OS
        // grants this process.
        let adapter = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Dx12>() }?;
        let info = adapter
            .raw_adapter()
            .query_video_memory_info(Default::default())
            .ok()?;
        Some(info.Budget)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = ctx;
        None
    }
}

/// This process's device-local usage and the budget the driver grants it,
/// every engine's allocations included (wgpu, the ONNX providers): past the
/// budget the OS pages. `None` when the backend states no figure.
pub fn process_usage(ctx: &GpuContext) -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    if unified(ctx)
        && let Some(usage) = amdgpu_shared_usage(ctx)
    {
        return Some(usage);
    }
    #[cfg(any(target_os = "linux", windows))]
    if let Some(adapter) = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Vulkan>() } {
        use ash::vk;
        let instance = adapter.shared_instance().raw_instance();
        let device = adapter.raw_physical_device();
        // SAFETY: read-only queries on the adapter owned by wgpu; the budget
        // structure is chained only when the device supports the extension.
        let supported = unsafe { instance.enumerate_device_extension_properties(device) }
            .ok()?
            .iter()
            .any(|extension| {
                extension.extension_name_as_c_str() == Ok(ash::ext::memory_budget::NAME)
            });
        if !supported {
            return None;
        }
        let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let mut properties = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
        unsafe { instance.get_physical_device_memory_properties2(device, &mut properties) };
        let memory = properties.memory_properties;
        let local = (0..memory.memory_heap_count as usize)
            .filter(|&heap| {
                memory.memory_heaps[heap]
                    .flags
                    .contains(vk::MemoryHeapFlags::DEVICE_LOCAL)
            })
            .collect::<Vec<_>>();
        return Some((
            local.iter().map(|&heap| budget.heap_usage[heap]).sum(),
            local.iter().map(|&heap| budget.heap_budget[heap]).sum(),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_metal::MTLDevice;
        // SAFETY: only query the Metal device, retained by the wgpu adapter.
        let adapter = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Metal>() }?;
        let device = adapter.raw_device();
        Some((
            device.currentAllocatedSize() as u64,
            device.recommendedMaxWorkingSetSize(),
        ))
    }
    #[cfg(windows)]
    {
        // SAFETY: read-only DXGI query through the adapter retained by wgpu.
        let adapter = unsafe { ctx.adapter.as_hal::<wgpu::hal::api::Dx12>() }?;
        let info = adapter
            .raw_adapter()
            .query_video_memory_info(Default::default())
            .ok()?;
        Some((info.CurrentUsage, info.Budget))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = ctx;
        None
    }
}

/// An AMD integrated GPU under Linux holds its carve-out plus the GTT, RAM the
/// kernel maps for it, both shared with every process. VK_EXT_memory_budget
/// reports only the carve-out: past the GTT the kernel refuses submissions
/// and radeonsi aborts the app. Usage is this process's carve-out and GTT
/// (DRM fdinfo); the budget, this usage plus the GTT left free, no more than
/// the RAM the machine has available. The carve-out's free part is not
/// counted: past it buffers land in the GTT, whose margin the compositor
/// needs; GTT pages are host RAM, which the other processes take below the
/// GTT cap.
#[cfg(target_os = "linux")]
fn amdgpu_shared_usage(ctx: &GpuContext) -> Option<(u64, u64)> {
    let number = |path: std::path::PathBuf| -> Option<u64> {
        let text = std::fs::read_to_string(path).ok()?;
        let text = text.trim();
        match text.strip_prefix("0x") {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => text.parse().ok(),
        }
    };
    let info = &ctx.adapter_info;
    let device = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("device"))
        .find(|device| {
            number(device.join("vendor")) == Some(u64::from(info.vendor))
                && number(device.join("device")) == Some(u64::from(info.device))
                && device.join("mem_info_gtt_total").is_file()
        })?;
    let mut free = number(device.join("mem_info_gtt_total"))?
        .saturating_sub(number(device.join("mem_info_gtt_used"))?);
    if let Some(available) = redlnx_common::system_memory::snapshot().available_bytes {
        free = free.min(available);
    }
    let own = redlnx_common::system_memory::drm_memory();
    let mine = own.vram.saturating_add(own.gtt);
    Some((mine, mine.saturating_add(free)))
}
