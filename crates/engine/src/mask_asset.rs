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
// On-disk form of weight rasters the XMP sidecar cannot carry.
//
// Invariant: the weights written are the weights read back, bit for bit, so
// the content address ([`RasterId`], blake3 of width/height/weights) survives
// save→reopen. The sidecar can then carry a reference, and save→reopen→save
// converges instead of leaving an orphan asset per cycle.
//
// Click selections are 8-bit grayscale PNG: mask alpha is 8-bit anyway
// (feather, density and resampling run later in f32), PNG opens in any
// viewer, and it compresses flat runs without an extra dependency.
//
// Semantic rasters are snapped to the 16-bit grid by their producers
// ([`quantize_u16`]) and stored as 16-bit PNG (1-2 MB for the Subject at
// 40 MP vs 160 MB as F32LE); off-grid rasters go to versioned F32LE. Clicks
// are snapped by [`quantize`] before upload, so the store never holds a value
// the file cannot reproduce; quantizing after would put RAM and disk one
// rounding step apart.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use redlnx_common::mask_asset_path::{
    MaskAssetEncoding, mask_asset_path_for, valid_mask_asset_key,
};

use crate::raster_store::RasterEntry;

pub use redlnx_common::mask_asset_path::mask_asset_path as asset_path;

/// Refuse a raster whose dimensions are implausible for a mask before
/// allocating for it.
const MAX_ASSET_PIXELS: usize = 64 * 1024 * 1024;
const F32_MAGIC: &[u8; 8] = b"RLXF32\0\x01";
const F32_HEADER_BYTES: usize = F32_MAGIC.len() + 8;

/// Snap soft weights to the 8-bit grid the asset stores, so the uploaded
/// raster and the persisted one are the same numbers. Idempotent.
pub fn quantize(weights: Vec<f32>) -> Vec<f32> {
    weights
        .into_iter()
        .map(|weight| (weight.clamp(0.0, 1.0) * 255.0).round() / 255.0)
        .collect()
}

/// Write `entry` as the content-addressed asset for `key`, creating `dir`.
/// An existing file for the same key is already correct and is left alone.
pub fn write_asset(dir: &Path, key: &str, entry: &RasterEntry) -> Result<PathBuf, String> {
    if !valid_mask_asset_key(key) {
        return Err("mask asset key is not a content hash".into());
    }
    let path = asset_path(dir, key);
    if path.exists() {
        return Ok(path);
    }
    let expected = (entry.width as usize).saturating_mul(entry.height as usize);
    if expected == 0 || entry.weights.len() != expected {
        return Err(format!(
            "mask asset {key} is {}x{} but carries {} weights",
            entry.width,
            entry.height,
            entry.weights.len()
        ));
    }
    let bytes: Vec<u8> = entry
        .weights
        .iter()
        .map(|weight| (weight.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    let image = image::GrayImage::from_raw(entry.width, entry.height, bytes)
        .ok_or_else(|| format!("mask asset {key} could not be framed as an image"))?;
    std::fs::create_dir_all(dir).map_err(|error| {
        format!(
            "could not create the mask asset directory {}: {error}",
            dir.display()
        )
    })?;
    image
        .save(&path)
        .map_err(|error| format!("could not write mask asset {}: {error}", path.display()))?;
    Ok(path)
}

/// Snap weights to the 16-bit grid of [`write_png16_asset`], as [`quantize`]
/// does for the 8-bit one, so the asset is a 16-bit PNG, not F32LE.
pub fn quantize_u16(weights: Vec<f32>) -> Vec<f32> {
    weights.into_iter().map(on_u16_grid_value).collect()
}

fn on_u16_grid_value(weight: f32) -> f32 {
    f32::from(to_u16(weight)) / 65535.0
}

fn to_u16(weight: f32) -> u16 {
    (weight.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// Write a semantic raster in the smallest form that reopens it bit for bit:
/// a 16-bit PNG when every weight lies on that grid, versioned F32LE
/// otherwise. Returns the encoding written.
pub fn write_semantic_asset(
    dir: &Path,
    key: &str,
    entry: &RasterEntry,
) -> Result<MaskAssetEncoding, String> {
    if entry
        .weights
        .iter()
        .all(|weight| on_u16_grid_value(*weight).to_bits() == weight.to_bits())
    {
        write_png16_asset(dir, key, entry)?;
        Ok(MaskAssetEncoding::Png16)
    } else {
        write_f32_asset(dir, key, entry)?;
        Ok(MaskAssetEncoding::F32Le)
    }
}

/// A raster on the 16-bit grid as a 16-bit grayscale PNG.
pub fn write_png16_asset(dir: &Path, key: &str, entry: &RasterEntry) -> Result<PathBuf, String> {
    if !valid_mask_asset_key(key) {
        return Err("mask asset key is not a content hash".into());
    }
    let pixels = checked_pixels(entry.width, entry.height)?;
    if entry.weights.len() != pixels {
        return Err(format!(
            "mask asset {key} has {} weights, expected {pixels}",
            entry.weights.len()
        ));
    }
    let path = mask_asset_path_for(dir, key, MaskAssetEncoding::Png16);
    if path.exists() {
        return Ok(path);
    }
    let values: Vec<u16> = entry.weights.iter().map(|weight| to_u16(*weight)).collect();
    let image =
        image::ImageBuffer::<image::Luma<u16>, _>::from_raw(entry.width, entry.height, values)
            .ok_or_else(|| format!("mask asset {key} could not be framed as an image"))?;
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("mask asset directory {}: {error}", dir.display()))?;
    // Published by rename: a reader never sees half a PNG under the key.
    let temp = dir.join(format!(".{key}.{}.png16.tmp", std::process::id()));
    if let Err(error) = image.save_with_format(&temp, image::ImageFormat::Png) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("write mask asset {}: {error}", temp.display()));
    }
    if let Err(error) = std::fs::rename(&temp, &path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("publish mask asset {}: {error}", path.display()));
    }
    Ok(path)
}

pub fn read_png16_asset(path: &Path) -> Result<RasterEntry, String> {
    let decoded = image::open(path)
        .map_err(|error| format!("could not read mask asset {}: {error}", path.display()))?;
    if !matches!(decoded, image::DynamicImage::ImageLuma16(_)) {
        return Err(format!("mask asset {} is not 16-bit gray", path.display()));
    }
    let decoded = decoded.into_luma16();
    let (width, height) = decoded.dimensions();
    checked_pixels(width, height)?;
    Ok(RasterEntry {
        width,
        height,
        weights: decoded
            .into_raw()
            .into_iter()
            .map(|value| f32::from(value) / 65535.0)
            .collect(),
    })
}

/// Store unquantized semantic weights. The header versions the format; the
/// content key still hashes the original f32 bits, not the file container.
pub fn write_f32_asset(dir: &Path, key: &str, entry: &RasterEntry) -> Result<PathBuf, String> {
    if !valid_mask_asset_key(key) {
        return Err("mask asset key is not a content hash".into());
    }
    let pixels = checked_pixels(entry.width, entry.height)?;
    if entry.weights.len() != pixels {
        return Err(format!(
            "mask asset {key} has {} weights, expected {pixels}",
            entry.weights.len()
        ));
    }
    if entry.weights.iter().any(|weight| !valid_weight(*weight)) {
        return Err(format!("mask asset {key} has a weight outside 0..1"));
    }
    let path = mask_asset_path_for(dir, key, MaskAssetEncoding::F32Le);
    if path.exists() {
        let existing = read_f32_asset(&path)?;
        if existing.width != entry.width
            || existing.height != entry.height
            || existing
                .weights
                .iter()
                .map(|weight| weight.to_bits())
                .ne(entry.weights.iter().map(|weight| weight.to_bits()))
        {
            return Err(format!(
                "existing mask asset {} differs from its content key",
                path.display()
            ));
        }
        return Ok(path);
    }
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("mask asset directory {}: {error}", dir.display()))?;
    static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = dir.join(format!(
        ".{key}.{}.{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&temp)?);
        file.write_all(F32_MAGIC)?;
        file.write_all(&entry.width.to_le_bytes())?;
        file.write_all(&entry.height.to_le_bytes())?;
        let mut block = Vec::with_capacity(4 * 16 * 1024);
        for chunk in entry.weights.chunks(16 * 1024) {
            block.clear();
            for weight in chunk {
                block.extend_from_slice(&weight.to_bits().to_le_bytes());
            }
            file.write_all(&block)?;
        }
        file.flush()
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("write mask asset {}: {error}", temp.display()));
    }
    if let Err(error) = std::fs::rename(&temp, &path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("publish mask asset {}: {error}", path.display()));
    }
    Ok(path)
}

/// Read the asset back into the exact weights [`quantize`] produced.
pub fn read_asset(path: &Path) -> Result<RasterEntry, String> {
    let decoded = image::open(path)
        .map_err(|error| format!("could not read mask asset {}: {error}", path.display()))?
        .into_luma8();
    let (width, height) = decoded.dimensions();
    let pixels = (width as usize).saturating_mul(height as usize);
    if pixels == 0 || pixels > MAX_ASSET_PIXELS {
        return Err(format!(
            "mask asset {} has implausible dimensions {width}x{height}",
            path.display()
        ));
    }
    Ok(RasterEntry {
        width,
        height,
        weights: decoded
            .into_raw()
            .into_iter()
            .map(|value| f32::from(value) / 255.0)
            .collect(),
    })
}

pub fn read_f32_asset(path: &Path) -> Result<RasterEntry, String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("open mask asset {}: {error}", path.display()))?;
    let mut file = std::io::BufReader::new(file);
    let mut header = [0_u8; F32_HEADER_BYTES];
    file.read_exact(&mut header)
        .map_err(|error| format!("read mask asset {} header: {error}", path.display()))?;
    if &header[..8] != F32_MAGIC {
        return Err(format!(
            "mask asset {} has an invalid f32 header",
            path.display()
        ));
    }
    let width = u32::from_le_bytes(header[8..12].try_into().expect("four bytes"));
    let height = u32::from_le_bytes(header[12..16].try_into().expect("four bytes"));
    let pixels = checked_pixels(width, height)?;
    let mut weights = Vec::with_capacity(pixels);
    let mut block = [0_u8; 4 * 16 * 1024];
    for chunk_pixels in (0..pixels).step_by(16 * 1024) {
        let count = (pixels - chunk_pixels).min(16 * 1024);
        file.read_exact(&mut block[..count * 4])
            .map_err(|error| format!("read mask asset {} payload: {error}", path.display()))?;
        for chunk in block[..count * 4].as_chunks::<4>().0 {
            let weight = f32::from_bits(u32::from_le_bytes(*chunk));
            if !valid_weight(weight) {
                return Err(format!(
                    "mask asset {} has a weight outside 0..1",
                    path.display()
                ));
            }
            weights.push(weight);
        }
    }
    let mut extra = [0_u8; 1];
    if file
        .read(&mut extra)
        .map_err(|error| format!("read mask asset {} tail: {error}", path.display()))?
        != 0
    {
        return Err(format!(
            "mask asset {} has trailing f32 data",
            path.display()
        ));
    }
    Ok(RasterEntry {
        width,
        height,
        weights,
    })
}

fn checked_pixels(width: u32, height: u32) -> Result<usize, String> {
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or("mask asset dimensions overflow")?;
    if pixels == 0 || pixels > MAX_ASSET_PIXELS {
        return Err(format!(
            "mask asset has implausible dimensions {width}x{height}"
        ));
    }
    Ok(pixels)
}

fn valid_weight(weight: f32) -> bool {
    weight.is_finite() && (0.0..=1.0).contains(&weight)
}

#[cfg(test)]
#[path = "mask_asset_tests.rs"]
mod tests;
