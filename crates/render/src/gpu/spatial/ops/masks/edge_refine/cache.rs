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

use super::{fine, packed_bytes};
use crate::gpu::context::{GpuContext, ResidentSlot};
use crate::gpu::spatial::GpuImage;
use crate::operators::masks_edge::{ColourBand, EdgeStage, FineTile};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What a render-stage plane on the device is for: the raster's content and
/// size, where the buffer sits on which canvas, the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FineKey {
    pub content_id: String,
    pub raster: (u32, u32),
    pub canvas: (u32, u32),
    pub origin: (u32, u32),
    pub dims: (u32, u32),
    pub stage: EdgeStage,
}

struct FineEntry {
    key: FineKey,
    device: Arc<wgpu::Device>,
    plane: Arc<wgpu::Buffer>,
    last_used: u64,
}

#[derive(Default)]
struct FineCache {
    entries: Vec<FineEntry>,
    clock: u64,
}

/// Packed render-stage planes kept on the device for later renders of the
/// same raster and window.
pub(crate) const FINE_CACHE_CAP_BYTES: u64 = 64 * 1024 * 1024;

static FINE_CACHE: OnceLock<ResidentSlot<Mutex<FineCache>>> = OnceLock::new();

fn with_fine_cache<R>(f: impl FnOnce(&mut FineCache) -> R) -> Option<R> {
    let slot = FINE_CACHE.get_or_init(ResidentSlot::new);
    let mut f = Some(f);
    if let Some(result) = slot.map(|cache| {
        let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        f.take().expect("cache closure is available")(&mut cache)
    }) {
        return Some(result);
    }
    if crate::gpu::context::external_compute_paused() {
        return None;
    }
    let _ = slot.replace_or_keep(Mutex::new(FineCache::default()), |_, _| true);
    slot.map(|cache| {
        let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        f.take().expect("cache closure is available")(&mut cache)
    })
}

/// [`super::fine`], run once per key: a render keeps the edge the first render of
/// that raster on that window found, so the sliders never run it again.
pub(crate) fn fine_cached(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: &wgpu::Buffer,
    key: FineKey,
    snap: (&[FineTile], u32),
    colour: Option<(ColourBand, &[FineTile])>,
) -> Result<Arc<wgpu::Buffer>, String> {
    let (dims, stage) = (key.dims, key.stage);
    cached_plane(ctx, key, || {
        // Once per raster and window: the waits bound the stage's own device time.
        crate::gpu::context::wait_for_device(&ctx.device)?;
        let started = std::time::Instant::now();
        let plane = fine(ctx, frame, p, snap, colour)?;
        crate::gpu::context::wait_for_device(&ctx.device)?;
        redlnx_common::trace_event!(
            "semantic_mask_edge_snapped",
            "width={} height={} tiles={} colour_tiles={} stage={:?} elapsed_ms={}",
            dims.0,
            dims.1,
            snap.0.len(),
            colour.map_or(0, |(_, tiles)| tiles.len()),
            stage,
            started.elapsed().as_millis() as u64
        );
        Ok(plane)
    })
}

/// The packed plane of `key`, from the render-stage cache or `compute`d and
/// kept there.
pub(crate) fn cached_plane(
    ctx: &GpuContext,
    key: FineKey,
    compute: impl FnOnce() -> Result<wgpu::Buffer, String>,
) -> Result<Arc<wgpu::Buffer>, String> {
    let hit = with_fine_cache(|cache| {
        cache
            .entries
            .retain(|entry| Arc::ptr_eq(&entry.device, &ctx.device));
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        cache
            .entries
            .iter_mut()
            .find(|entry| entry.key == key)
            .map(|entry| {
                entry.last_used = clock;
                entry.plane.clone()
            })
    })
    .flatten();
    if let Some(plane) = hit {
        return Ok(plane);
    }
    let plane = Arc::new(compute()?);
    let bytes = packed_bytes(key.dims);
    if bytes <= FINE_CACHE_CAP_BYTES {
        let _ = with_fine_cache(|cache| {
            while cache
                .entries
                .iter()
                .map(|entry| packed_bytes(entry.key.dims))
                .sum::<u64>()
                + bytes
                > FINE_CACHE_CAP_BYTES
            {
                let Some(oldest) =
                    (0..cache.entries.len()).min_by_key(|&index| cache.entries[index].last_used)
                else {
                    break;
                };
                cache.entries.swap_remove(oldest);
            }
            cache.clock = cache.clock.wrapping_add(1);
            let last_used = cache.clock;
            cache.entries.retain(|entry| entry.key != key);
            cache.entries.push(FineEntry {
                key,
                device: ctx.device.clone(),
                plane: plane.clone(),
                last_used,
            });
        });
    }
    Ok(plane)
}
