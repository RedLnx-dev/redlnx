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
// Immutable raster uploads are cached by content, dimensions and device.
// Each lookup drops entries whose immutable owner is gone or device changed.
// Live snapshots keep replaced contents valid without host raster copies.

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing;
use crate::operators::masks_semantic::{ImmutableMaskRaster, OwnedMaskRaster};
use std::sync::{Arc, Mutex, OnceLock, Weak};

struct Entry {
    id: String,
    dims: (u32, u32),
    device: Arc<wgpu::Device>,
    owner: Weak<dyn ImmutableMaskRaster>,
    buffer: Arc<wgpu::Buffer>,
}
static CACHE: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();

pub(super) fn upload(
    ctx: &GpuContext,
    raster: &OwnedMaskRaster,
) -> Result<Arc<wgpu::Buffer>, String> {
    let view = raster.data.view();
    if view.width == 0
        || view.height == 0
        || view.weights.len() != view.width as usize * view.height as usize
    {
        return Err("invalid immutable mask raster dimensions".into());
    }
    let mut cache = CACHE
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| "mask raster cache poisoned")?;
    cache.retain(|entry| entry.owner.strong_count() > 0 && Arc::ptr_eq(&entry.device, &ctx.device));
    if let Some(entry) = cache
        .iter()
        .find(|entry| entry.id == raster.content_id && entry.dims == (view.width, view.height))
    {
        return Ok(entry.buffer.clone());
    }
    let buffer = Arc::new(plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("mask-raster-upload"),
            contents: bytemuck::cast_slice(view.weights),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?);
    cache.push(Entry {
        id: raster.content_id.clone(),
        dims: (view.width, view.height),
        device: ctx.device.clone(),
        owner: Arc::downgrade(&raster.data),
        buffer: buffer.clone(),
    });
    Ok(buffer)
}
