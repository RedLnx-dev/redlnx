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
// Full-frame geometry for the fixed RawNIND Bayer graph. Coordinates are
// shifted into an RGGB-canonical lattice; every virtual tile origin is even,
// while phase-preserving reflect-101 padding keeps all four CFA lanes intact.

use redlnx_core::BayerModelSource;

use crate::pipeline::LinearImage;

pub const SENSOR_TILE: usize = 1024;
pub const PLANE_TILE: usize = SENSOR_TILE / 2;
pub const CHANNELS: usize = 4;
pub const OVERLAP: usize = 96;
pub const CORE: usize = SENSOR_TILE - 2 * OVERLAP;
pub const PACKER_VERSION: u32 = 1;
pub const PADDING_POLICY: &str = "canonical-rggb-reflect101-phase-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileOrigin {
    pub x: isize,
    pub y: isize,
}

pub fn validate_source(source: &BayerModelSource) -> Result<(), String> {
    if source.width() < 2 || source.height() < 2 {
        return Err(format!(
            "Bayer model source is too small: {}x{}",
            source.width(),
            source.height()
        ));
    }
    let expected = source
        .width()
        .checked_mul(source.height())
        .ok_or_else(|| "Bayer model source dimensions overflow".to_string())?;
    if source.samples().len() != expected {
        return Err(format!(
            "Bayer model source has {} samples, expected {expected}",
            source.samples().len()
        ));
    }
    if let Some(index) = source.samples().iter().position(|value| !value.is_finite()) {
        return Err(format!(
            "Bayer model source contains a non-finite sample at index {index}"
        ));
    }
    Ok(())
}

pub fn tile_origins(source: &BayerModelSource) -> Result<Vec<TileOrigin>, String> {
    validate_source(source)?;
    debug_assert!(SENSOR_TILE.is_multiple_of(2));
    debug_assert!(OVERLAP.is_multiple_of(2));
    debug_assert!(CORE.is_multiple_of(2));
    let (red_x, red_y) = source.cfa().red_offset();
    let xs = axis_origins(source.width(), red_x);
    let ys = axis_origins(source.height(), red_y);
    let mut origins = Vec::with_capacity(xs.len().saturating_mul(ys.len()));
    for y in ys {
        for &x in &xs {
            origins.push(TileOrigin { x, y });
        }
    }
    Ok(origins)
}

fn axis_origins(length: usize, red_offset: usize) -> Vec<isize> {
    let max_canonical = length as isize - 1 - red_offset as isize;
    let mut origins = Vec::new();
    let mut core_start = 0isize;
    loop {
        origins.push(core_start - OVERLAP as isize);
        if core_start + CORE as isize > max_canonical {
            break;
        }
        core_start += CORE as isize;
    }
    origins
}

/// Pack one virtual 1024x1024 sensor tile into R/G-row-R/G-row-B/B NCHW.
pub fn pack_tile(
    source: &BayerModelSource,
    origin: TileOrigin,
    output: &mut [f32],
) -> Result<(), String> {
    let plane = PLANE_TILE * PLANE_TILE;
    if output.len() != CHANNELS * plane {
        return Err(format!(
            "Bayer input buffer has {} values, expected {}",
            output.len(),
            CHANNELS * plane
        ));
    }
    if origin.x.rem_euclid(2) != 0 || origin.y.rem_euclid(2) != 0 {
        return Err(format!(
            "Bayer virtual origin must be even, got ({},{})",
            origin.x, origin.y
        ));
    }
    let (red_x, red_y) = source.cfa().red_offset();
    let offsets = [(0isize, 0isize), (1, 0), (0, 1), (1, 1)];
    for plane_index in 0..CHANNELS {
        let (dx, dy) = offsets[plane_index];
        let target = &mut output[plane_index * plane..(plane_index + 1) * plane];
        for plane_y in 0..PLANE_TILE {
            let canonical_y = origin.y + (2 * plane_y) as isize + dy;
            let active_y = canonical_y + red_y as isize;
            let source_y = reflect101(active_y, source.height());
            for plane_x in 0..PLANE_TILE {
                let canonical_x = origin.x + (2 * plane_x) as isize + dx;
                let active_x = canonical_x + red_x as isize;
                let source_x = reflect101(active_x, source.width());
                let value = source.samples()[source_y * source.width() + source_x];
                if !value.is_finite() {
                    return Err(format!(
                        "non-finite Bayer input at active ({source_x},{source_y})"
                    ));
                }
                target[plane_y * PLANE_TILE + plane_x] = value;
            }
        }
    }
    Ok(())
}

fn reflect101(position: isize, length: usize) -> usize {
    if length <= 1 {
        return 0;
    }
    let period = 2 * (length - 1) as isize;
    let folded = position.rem_euclid(period);
    if folded < length as isize {
        folded as usize
    } else {
        (period - folded) as usize
    }
}

#[cfg(any(test, feature = "ai-denoise"))]
pub struct Stitcher {
    width: usize,
    height: usize,
    red_offset: (usize, usize),
    accumulated: Vec<[f32; 3]>,
    weights: Vec<f32>,
}

#[cfg(any(test, feature = "ai-denoise"))]
impl Stitcher {
    pub fn new(source: &BayerModelSource) -> Self {
        let count = source.width().saturating_mul(source.height());
        Self {
            width: source.width(),
            height: source.height(),
            red_offset: source.cfa().red_offset(),
            accumulated: vec![[0.0; 3]; count],
            weights: vec![0.0; count],
        }
    }

    pub fn add_tile(&mut self, origin: TileOrigin, nchw: &[f32]) -> Result<(), String> {
        let plane = SENSOR_TILE * SENSOR_TILE;
        if nchw.len() != 3 * plane {
            return Err(format!(
                "Bayer output buffer has {} values, expected {}",
                nchw.len(),
                3 * plane
            ));
        }
        for local_y in 0..SENSOR_TILE {
            let active_y = origin.y + local_y as isize + self.red_offset.1 as isize;
            if !(0..self.height as isize).contains(&active_y) {
                continue;
            }
            let wy = feather(local_y);
            for local_x in 0..SENSOR_TILE {
                let active_x = origin.x + local_x as isize + self.red_offset.0 as isize;
                if !(0..self.width as isize).contains(&active_x) {
                    continue;
                }
                let wx = feather(local_x);
                let weight = wx * wy;
                let source_index = local_y * SENSOR_TILE + local_x;
                let pixel = [
                    nchw[source_index],
                    nchw[plane + source_index],
                    nchw[2 * plane + source_index],
                ];
                if pixel.iter().any(|value| !value.is_finite()) {
                    return Err(format!(
                        "non-finite Bayer output at tile ({},{}) local ({local_x},{local_y})",
                        origin.x, origin.y
                    ));
                }
                let target_index = active_y as usize * self.width + active_x as usize;
                for (accumulated, value) in self.accumulated[target_index].iter_mut().zip(pixel) {
                    *accumulated += value * weight;
                }
                self.weights[target_index] += weight;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<LinearImage, String> {
        for (index, (pixel, weight)) in self.accumulated.iter_mut().zip(&self.weights).enumerate() {
            if !weight.is_finite() || *weight <= 0.0 {
                return Err(format!("Bayer stitch left a hole at pixel {index}"));
            }
            let inverse = 1.0 / *weight;
            for value in pixel.iter_mut() {
                *value *= inverse;
                if !value.is_finite() {
                    return Err(format!("Bayer stitch produced non-finite pixel {index}"));
                }
            }
        }
        Ok(LinearImage {
            width: self.width as u32,
            height: self.height as u32,
            pixels: self.accumulated,
        })
    }
}

#[cfg(any(test, feature = "ai-denoise"))]
fn feather(index: usize) -> f32 {
    if index < OVERLAP {
        (index + 1) as f32 / (OVERLAP + 1) as f32
    } else if index >= SENSOR_TILE - OVERLAP {
        (SENSOR_TILE - index) as f32 / (OVERLAP + 1) as f32
    } else {
        1.0
    }
}

pub fn apply_global_match_gain(
    source: &BayerModelSource,
    output: &mut LinearImage,
) -> Result<(f64, f64, f32), String> {
    if output.width as usize != source.width()
        || output.height as usize != source.height()
        || output.pixels.len() != source.samples().len()
    {
        return Err("Bayer match_gain geometry mismatch".to_string());
    }
    let source_mean = source
        .samples()
        .iter()
        .map(|value| f64::from(*value))
        .sum::<f64>()
        / source.samples().len() as f64;
    let output_mean = output
        .pixels
        .iter()
        .flat_map(|pixel| pixel.iter())
        .map(|value| f64::from(*value))
        .sum::<f64>()
        / (output.pixels.len() * 3) as f64;
    if !source_mean.is_finite() || !output_mean.is_finite() || output_mean.abs() <= 1.0e-12 {
        return Err(format!(
            "Bayer match_gain received degenerate means {source_mean}/{output_mean}"
        ));
    }
    let scale = (source_mean / output_mean) as f32;
    if !scale.is_finite() {
        return Err("Bayer match_gain scale is non-finite".to_string());
    }
    for pixel in &mut output.pixels {
        for value in pixel {
            *value *= scale;
        }
    }
    Ok((source_mean, output_mean, scale))
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;
