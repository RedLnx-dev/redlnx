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
// Final selection planes are immutable and may outlive one middle-tail run.
// The cache compares the complete Mask value, so newly-added mask fields
// invalidate entries without a parallel revision counter. Frame-dependent
// selections are deliberately excluded: their source pixels are not part of
// this key.

use crate::gpu::{
    context::{GpuContext, ResidentSlot},
    spatial::GpuImage,
};
use crate::operators::masks_semantic::{ImmutableMaskRaster, OwnedMaskRaster, SemanticMaskKind};
use redlnx_common::Mask;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

type Rasters = HashMap<(String, SemanticMaskKind), Result<OwnedMaskRaster, String>>;

/// At most two 24 MP f32 planes plus room for preview tiers are retained.
pub(super) const CACHE_CAP_BYTES: u64 = 256 * 1024 * 1024;

struct RasterIdentity {
    content_id: String,
    dims: (u32, u32),
    owner: Weak<dyn ImmutableMaskRaster>,
}

struct Entry {
    mask: Mask,
    dims: (u32, u32),
    orientation: Option<u16>,
    device: Arc<wgpu::Device>,
    rasters: Vec<RasterIdentity>,
    plane: Arc<wgpu::Buffer>,
    bytes: u64,
    last_used: u64,
}

struct Retired {
    plane: Weak<wgpu::Buffer>,
    bytes: u64,
}

#[derive(Default)]
struct Cache {
    entries: Vec<Entry>,
    retired: Vec<Retired>,
    clock: u64,
}

static CACHE: OnceLock<ResidentSlot<Mutex<Cache>>> = OnceLock::new();

fn cache_slot() -> &'static ResidentSlot<Mutex<Cache>> {
    CACHE.get_or_init(ResidentSlot::new)
}

fn with_cache<R>(f: impl FnOnce(&mut Cache) -> R) -> Option<R> {
    let slot = cache_slot();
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
    let _ = slot.replace_or_keep(Mutex::new(Cache::default()), |_, _| true);
    slot.map(|cache| {
        let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        f.take().expect("cache closure is available")(&mut cache)
    })
}

fn reusable(mask: &Mask) -> bool {
    match mask {
        // Range reads Point Color's output or the pre-mask frame through its
        // colour and luminance bands, Auto Mask the pre-mask frame through the
        // colour affinity under each dab. Neither plane is a function of this
        // key alone.
        Mask::Range(_) => false,
        Mask::Brush(mask) => !mask.auto_mask,
        Mask::Combined(mask) => mask.components.iter().all(reusable),
        _ => true,
    }
}

fn raster_identities(mask: &Mask, rasters: &Rasters) -> Option<Vec<RasterIdentity>> {
    fn collect(mask: &Mask, rasters: &Rasters, out: &mut Vec<RasterIdentity>) -> Option<()> {
        let key = match mask {
            Mask::Subject(mask) => Some((&mask.id, SemanticMaskKind::Subject)),
            Mask::Sky(mask) => Some((&mask.id, SemanticMaskKind::landscape(mask.region))),
            Mask::Background(mask) => Some((&mask.id, SemanticMaskKind::Background)),
            Mask::DepthRange(mask) => Some((&mask.depth_ref, SemanticMaskKind::Depth)),
            Mask::Combined(mask) => {
                for component in &mask.components {
                    collect(component, rasters, out)?;
                }
                None
            }
            _ => None,
        };
        if let Some((id, kind)) = key {
            let raster = rasters.get(&(id.clone(), kind))?.as_ref().ok()?;
            // The planes the sky's colour edge reads beside its own: the
            // sky's and the vegetation's masks both draw it. The matted sky
            // stands in for the Sky's.
            let beside: &[SemanticMaskKind] = match kind {
                SemanticMaskKind::Sky => &[
                    SemanticMaskKind::Vegetation,
                    SemanticMaskKind::Mountains,
                    SemanticMaskKind::SkyEdge,
                ],
                SemanticMaskKind::Vegetation => {
                    &[SemanticMaskKind::Sky, SemanticMaskKind::Mountains]
                }
                _ => &[],
            };
            let beside = beside
                .iter()
                .filter_map(|beside| rasters.get(&(id.clone(), *beside))?.as_ref().ok());
            for raster in std::iter::once(raster).chain(beside) {
                let view = raster.data.view();
                out.push(RasterIdentity {
                    content_id: raster.content_id.clone(),
                    dims: (view.width, view.height),
                    owner: Arc::downgrade(&raster.data),
                });
            }
        }
        Some(())
    }

    let mut identities = Vec::new();
    collect(mask, rasters, &mut identities)?;
    Some(identities)
}

fn same_rasters(left: &[RasterIdentity], right: &[RasterIdentity]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.content_id == right.content_id
                && left.dims == right.dims
                && Weak::ptr_eq(&left.owner, &right.owner)
        })
}

fn retire(entry: Entry, retired: &mut Vec<Retired>) {
    if Arc::strong_count(&entry.plane) > 1 {
        retired.push(Retired {
            plane: Arc::downgrade(&entry.plane),
            bytes: entry.bytes,
        });
    }
}

fn prune(cache: &mut Cache, device: Option<&Arc<wgpu::Device>>) {
    cache.retired.retain(|entry| entry.plane.strong_count() > 0);
    let mut kept = Vec::with_capacity(cache.entries.len());
    for entry in cache.entries.drain(..) {
        let owner_alive = entry
            .rasters
            .iter()
            .all(|raster| raster.owner.strong_count() > 0);
        let device_matches = device.is_none_or(|device| Arc::ptr_eq(device, &entry.device));
        if owner_alive && device_matches {
            kept.push(entry);
        } else {
            retire(entry, &mut cache.retired);
        }
    }
    cache.entries = kept;
}

fn resident_bytes_locked(cache: &Cache) -> u64 {
    cache.entries.iter().map(|entry| entry.bytes).sum::<u64>()
        + cache
            .retired
            .iter()
            .filter(|entry| entry.plane.strong_count() > 0)
            .map(|entry| entry.bytes)
            .sum::<u64>()
}

pub(super) fn get(
    ctx: &GpuContext,
    frame: &GpuImage,
    mask: &Mask,
    orientation: Option<u16>,
    rasters: &Rasters,
) -> Result<Option<Arc<wgpu::Buffer>>, String> {
    if !reusable(mask) {
        return Ok(None);
    }
    let Some(identities) = raster_identities(mask, rasters) else {
        return Ok(None);
    };
    Ok(with_cache(|cache| {
        prune(cache, Some(&ctx.device));
        cache.clock = cache.clock.wrapping_add(1);
        let stamp = cache.clock;
        let dims = (frame.width, frame.height);
        cache
            .entries
            .iter_mut()
            .find(|entry| {
                entry.mask == *mask
                    && entry.dims == dims
                    && entry.orientation == orientation
                    && same_rasters(&entry.rasters, &identities)
            })
            .map(|entry| {
                entry.last_used = stamp;
                entry.plane.clone()
            })
    })
    .flatten())
}

pub(super) fn insert(
    ctx: &GpuContext,
    frame: &GpuImage,
    mask: &Mask,
    orientation: Option<u16>,
    rasters: &Rasters,
    plane: Arc<wgpu::Buffer>,
) -> Result<(), String> {
    if !reusable(mask) {
        return Ok(());
    }
    let Some(identities) = raster_identities(mask, rasters) else {
        return Ok(());
    };
    let bytes = u64::from(frame.width) * u64::from(frame.height) * 4;
    if bytes > CACHE_CAP_BYTES {
        return Ok(());
    }
    let _ = with_cache(|cache| {
        prune(cache, Some(&ctx.device));
        let dims = (frame.width, frame.height);
        if cache.entries.iter().any(|entry| {
            entry.mask == *mask
                && entry.dims == dims
                && entry.orientation == orientation
                && same_rasters(&entry.rasters, &identities)
        }) {
            return;
        }
        while resident_bytes_locked(cache).saturating_add(bytes) > CACHE_CAP_BYTES {
            let Some((oldest, _)) = cache
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            else {
                // Live handles retained by an in-flight consumer still count
                // against the cap, so a new entry waits for their release.
                return;
            };
            let entry = cache.entries.swap_remove(oldest);
            retire(entry, &mut cache.retired);
        }
        cache.clock = cache.clock.wrapping_add(1);
        let last_used = cache.clock;
        cache.entries.push(Entry {
            mask: mask.clone(),
            dims,
            orientation,
            device: ctx.device.clone(),
            rasters: identities,
            plane,
            bytes,
            last_used,
        });
    });
    Ok(())
}
