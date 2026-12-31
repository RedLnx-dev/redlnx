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
// How many photos an export may hold in flight: the Governor's core grant,
// lowered to how many photos' declared cost the RAM render part holds.
// Per-photo admission then waits for that cost in the same part. A full-res
// develop is gigabytes per worker (a 14-core grant would ask ~24 GB). A
// ceiling only: the grant is never raised, and nothing here waits.

use std::path::Path;

use redlnx_common::resource_budget::{Part, need, ram};

/// Photos whose geometry is read before the batch starts. Bounded so a
/// 2000-photo export does not pay 2000 header reads, and strided so any body
/// group larger than a 32nd of the batch is still seen.
const GEOMETRY_PROBES: usize = 32;

/// What the batch may spend, and the numbers it was decided against.
#[derive(Debug, Clone, Copy)]
pub struct ExportBudget {
    /// Photos in flight the batch runs with: the count the worker loop takes.
    pub workers: usize,
    /// The Governor's grant, kept for the log line that says why `workers` is lower.
    pub core_quota: usize,
    /// Cost of one in-flight photo. `0` = no source geometry could be read.
    pub photo_cost_bytes: u64,
    /// Largest source frame in the batch, which the GPU arm line reports against.
    pub source_dimensions: Option<(u32, u32)>,
}

/// Size the batch: probe the largest source geometry, cost one photo against the
/// targets, and lower the Governor's grant to what the render part holds.
pub fn plan<P: AsRef<Path>>(
    photos: &[P],
    target_caps: &[Option<u32>],
    core_quota: usize,
) -> ExportBudget {
    let source_dimensions = largest_source(photos);
    let cost = source_dimensions.map_or(0, |(width, height)| {
        photo_cost_bytes(
            u64::from(width) * u64::from(height),
            target_pixels_total(width, height, target_caps),
        )
    });
    ExportBudget {
        workers: admitted_workers(core_quota, ram(Part::Render).capacity_bytes(), cost),
        core_quota,
        photo_cost_bytes: cost,
        source_dimensions,
    }
}

/// Workers the render part admits: `core_quota` lowered to how many photos'
/// declared cost fit in `part_bytes`. One photo at a time is the floor.
pub fn admitted_workers(core_quota: usize, part_bytes: u64, photo_cost_bytes: u64) -> usize {
    // Unknown geometry cannot justify parallel decodes.
    if photo_cost_bytes == 0 {
        return 1;
    }
    core_quota
        .min(usize::try_from(part_bytes / photo_cost_bytes).unwrap_or(usize::MAX))
        .max(1)
}

pub fn estimate_photo(path: &Path, caps: &[Option<u32>]) -> Option<u64> {
    estimate_photo_memory(path, caps).map(|memory| memory.host)
}

/// One photo's declared memory for its whole develop.
#[derive(Debug, Clone, Copy, Default)]
pub struct PhotoMemory {
    /// [`photo_cost_bytes`] over its targets.
    pub host: u64,
    /// The CFA stage at the source size or a chain run at the largest target,
    /// whichever is larger: the targets develop one at a time on the device.
    pub device: u64,
}

pub fn estimate_photo_memory(path: &Path, caps: &[Option<u32>]) -> Option<PhotoMemory> {
    let (width, height) = source_size(path)?;
    Some(photo_memory(width, height, caps))
}

/// [`estimate_photo_memory`] for an export, whose `caps` hold after the crop:
/// a cropped photo develops at a larger size than the file it writes.
pub fn estimate_export_memory(
    path: &Path,
    transform: &redlnx_common::TransformSettings,
    caps: &[Option<u32>],
) -> Option<PhotoMemory> {
    let (width, height) = source_size(path)?;
    let orientation = transform
        .orientation
        .or_else(|| redlnx_core::previews::container_orientation(path));
    let caps: Vec<Option<u32>> = caps
        .iter()
        .map(|cap| {
            cap.map(|cap| {
                redlnx_render::operators::geometry::transform::max_dimension_before_crop(
                    width,
                    height,
                    transform,
                    orientation,
                    cap,
                )
            })
        })
        .collect();
    Some(photo_memory(width, height, &caps))
}

fn source_size(path: &Path) -> Option<(u32, u32)> {
    let (width, height) = redlnx_core::image_dimensions::probe_dimensions(path)?;
    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
}

fn photo_memory(width: u32, height: u32, caps: &[Option<u32>]) -> PhotoMemory {
    let source = u64::from(width) * u64::from(height);
    let largest_target = caps
        .iter()
        .map(|cap| target_pixels(width, height, *cap))
        .max()
        .unwrap_or(source);
    PhotoMemory {
        host: photo_cost_bytes(source, target_pixels_total(width, height, caps)),
        device: source
            .saturating_mul(need::CFA_STAGE)
            .max(largest_target.saturating_mul(need::CHAIN)),
    }
}

/// Peak of one preview-tier decode (grid, cull and embedding inputs). Rendered
/// formats decode whole; a RAW decodes its embedded JPEG, with the 16-bit
/// fallback decode as its bound. Never the export develop priced above.
/// `catalog_size` is the frame size the catalog already holds: probing a RAW
/// parses its container (~90 ms, ~700 ms on 7 workers at once), more than the
/// embedded-JPEG decode this admission guards.
pub fn estimate_preview_decode(
    path: &Path,
    catalog_size: (Option<i32>, Option<i32>),
) -> Option<u64> {
    let (width, height) = match catalog_size {
        (Some(width), Some(height)) if width > 0 && height > 0 => (width, height),
        _ => redlnx_core::image_dimensions::probe_dimensions(path)?,
    };
    let pixels = u64::try_from(width)
        .ok()?
        .saturating_mul(u64::try_from(height).ok()?);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let bytes_per_pixel = match extension.as_str() {
        "jpg" | "jpeg" | "webp" => 4,
        "png" => 8,
        "tif" | "tiff" | "heic" | "heif" => 12,
        _ => 6,
    };
    let file = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
    Some(pixels.saturating_mul(bytes_per_pixel).saturating_add(file))
}

pub fn photo_cost_bytes(source_pixels: u64, target_pixels: u64) -> u64 {
    source_pixels
        .saturating_mul(need::EXPORT_SOURCE)
        .saturating_add(target_pixels.saturating_mul(need::EXPORT_TARGET))
}

/// Geometry never comes from a decode: `probe_dimensions` walks the container to
/// the frame size and allocates nothing. A file no probe can read is a file no
/// render can decode either, so the batch is left on the Governor's grant.
fn largest_source<P: AsRef<Path>>(photos: &[P]) -> Option<(u32, u32)> {
    if photos.is_empty() {
        return None;
    }
    let stride = photos.len().div_ceil(GEOMETRY_PROBES).max(1);
    photos
        .iter()
        .step_by(stride)
        .filter_map(|path| redlnx_core::image_dimensions::probe_dimensions(path.as_ref()))
        .filter_map(|(width, height)| {
            Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
        })
        .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
}

/// One develop master per distinct cap is live at once for a photo
/// (`recipe_master::DevelopMasterCache`), so their target pixels add.
fn target_pixels_total(width: u32, height: u32, caps: &[Option<u32>]) -> u64 {
    let mut distinct: Vec<Option<u32>> = Vec::new();
    for cap in caps {
        let cap = cap.filter(|value| *value > 0);
        if !distinct.contains(&cap) {
            distinct.push(cap);
        }
    }
    if distinct.is_empty() {
        distinct.push(None);
    }
    distinct
        .iter()
        .map(|cap| target_pixels(width, height, *cap))
        .sum()
}

fn target_pixels(width: u32, height: u32, cap: Option<u32>) -> u64 {
    let pixels = u64::from(width) * u64::from(height);
    let long_side = u64::from(width.max(height));
    match cap.map(u64::from) {
        Some(cap) if cap > 0 && cap < long_side => pixels * cap * cap / (long_side * long_side),
        _ => pixels,
    }
}
