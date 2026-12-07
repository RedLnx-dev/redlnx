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
//! Bounded illuminant statistics in the pre-develop, camera-neutral Rec.2020 base.
//!
//! Neutral-patch, shades-of-gray and gray-edge evidence (Minkowski p=6);
//! working RGB is never interpreted as encoded sRGB.
//! Statistics are reduced per tile on the selected backend; only the small
//! consensus and CAT16 inverse solve run on the host. This is an illuminant
//! heuristic, not a guarantee that a gray-looking subject is physically neutral.

use rayon::prelude::*;

use crate::pipeline::LinearImage;

pub const TILE_AXIS: u32 = 16;
const SAMPLES: u32 = 8;
/// Three RGB sums and their support: shades, edges, neutral, counts.
pub type TileStatistics = [[f32; 3]; 4];

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Auto,
    Pro,
}

impl Method {
    pub fn estimate(self, stats: &[TileStatistics]) -> Option<NeutralEstimate> {
        match self {
            Self::Auto => estimate_neutral_patches(stats),
            Self::Pro => estimate_from_statistics(stats),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NeutralEstimate {
    pub sample_rgb: [f32; 3],
    /// Agreement/support score, not a calibrated probability.
    pub confidence: f32,
    pub supporting_tiles: usize,
}

#[derive(Debug)]
pub struct Analysis {
    pub estimate: Option<NeutralEstimate>,
    /// Pro's weak-evidence step from the same tile readback (not a second raster pass).
    pub fallback: Option<NeutralEstimate>,
    pub backend: &'static str,
}

fn from_stats(stats: &[TileStatistics], method: Method, backend: &'static str) -> Analysis {
    Analysis {
        estimate: method.estimate(stats),
        fallback: matches!(method, Method::Pro)
            .then(|| estimate_neutral_patches(stats).or_else(|| estimate_sparse_patches(stats)))
            .flatten(),
        backend,
    }
}

pub fn analyze(image: &LinearImage, workers: usize, method: Method) -> Result<Analysis, String> {
    validate(image)?;
    #[cfg(feature = "gpu")]
    {
        use crate::gpu::context;
        if let Some(ctx) = context::current() {
            let stats = crate::gpu::spatial::ops::auto_white_balance::statistics(&ctx, image)?;
            return Ok(from_stats(&stats, method, "gpu"));
        }
        // A temporarily unavailable GPU is not a request to change backends.
        // Do not initialize a device here; startup owns adapter selection.
        if context::is_initialized() && context::try_init().is_some() {
            return Err("GPU is temporarily busy; retry white balance analysis".into());
        }
    }
    Ok(from_stats(&statistics_cpu(image, workers)?, method, "cpu"))
}

pub(crate) fn validate(image: &LinearImage) -> Result<(), String> {
    if image.width < TILE_AXIS * SAMPLES
        || image.height < TILE_AXIS * SAMPLES
        || u64::from(image.width) * u64::from(image.height) != image.pixels.len() as u64
    {
        return Err("Auto WB requires a valid preview at least 128 × 128 pixels".into());
    }
    Ok(())
}

fn valid(p: [f32; 3]) -> bool {
    p.iter().all(|&v| v > 0.00001 && v < 0.98)
}

fn sixth(v: f32) -> f32 {
    let cube = v * v * v;
    cube * cube
}

fn tile(image: &LinearImage, index: usize) -> TileStatistics {
    let tx = index as u32 % TILE_AXIS;
    let ty = index as u32 / TILE_AXIS;
    let sample = |x: u32, y: u32| {
        let sx = ((2 * (tx * SAMPLES + x) + 1) * image.width / (2 * TILE_AXIS * SAMPLES))
            .min(image.width - 1);
        let sy = ((2 * (ty * SAMPLES + y) + 1) * image.height / (2 * TILE_AXIS * SAMPLES))
            .min(image.height - 1);
        image.pixels[(sy * image.width + sx) as usize]
    };
    let mut out = [[0.0; 3]; 4];
    for y in 0..SAMPLES {
        for x in 0..SAMPLES {
            let p = sample(x, y);
            if !valid(p) {
                continue;
            }
            out[3][0] += 1.0;
            for (sum, value) in out[0].iter_mut().zip(p) {
                *sum += sixth(value);
            }
            let hi = p[0].max(p[1]).max(p[2]);
            let lo = p[0].min(p[1]).min(p[2]);
            let chroma = (hi - lo) / hi;
            if chroma < 0.5 {
                let weight = 1.0 / (chroma * chroma + 0.01);
                for (sum, value) in out[2].iter_mut().zip(p) {
                    *sum += value * weight;
                }
                out[3][2] += 1.0;
            }
            // Both directions, with no edge connecting unrelated tile borders.
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx >= SAMPLES || ny >= SAMPLES {
                    continue;
                }
                let q = sample(nx, ny);
                if !valid(q) {
                    continue;
                }
                let d = [
                    (p[0] - q[0]).abs(),
                    (p[1] - q[1]).abs(),
                    (p[2] - q[2]).abs(),
                ];
                if d[0].max(d[1]).max(d[2]) < hi * 0.01 {
                    continue;
                }
                for (sum, value) in out[1].iter_mut().zip(d) {
                    *sum += sixth(value);
                }
                out[3][1] += 1.0;
            }
        }
    }
    out
}

/// Indexed collection preserves reduction order regardless of the Rayon pool.
/// At most `workers` chunks execute concurrently; no per-photo pool is created.
pub fn statistics_cpu(image: &LinearImage, workers: usize) -> Result<Vec<TileStatistics>, String> {
    validate(image)?;
    let mut stats = vec![[[0.0; 3]; 4]; (TILE_AXIS * TILE_AXIS) as usize];
    let chunk = stats.len().div_ceil(workers.max(1));
    stats
        .par_chunks_mut(chunk)
        .enumerate()
        .for_each(|(i, tiles)| {
            for (j, output) in tiles.iter_mut().enumerate() {
                *output = tile(image, i * chunk + j);
            }
        });
    Ok(stats)
}

fn log_chroma(rgb: [f32; 3]) -> Option<[f32; 2]> {
    if rgb.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    Some([(rgb[0] / rgb[1]).ln(), (rgb[2] / rgb[1]).ln()])
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Basic Auto uses the weighted neutral-patch mean. Pro additionally requires
/// shades/edge agreement within each tile and spatial consensus between tiles.
fn estimate_neutral_patches(stats: &[TileStatistics]) -> Option<NeutralEstimate> {
    let mut sum = [0.0_f64; 3];
    let mut tiles = 0;
    let mut neutral = 0.0;
    let mut valid = 0.0;
    for s in stats {
        valid += s[3][0];
        if s[3][2] < 16.0 {
            continue;
        }
        tiles += 1;
        neutral += s[3][2];
        for (total, value) in sum.iter_mut().zip(s[2]) {
            *total += f64::from(value);
        }
    }
    if tiles < 16 || sum[1] <= 0.0 {
        return None;
    }
    let sample_rgb = [(sum[0] / sum[1]) as f32, 1.0, (sum[2] / sum[1]) as f32];
    log_chroma(sample_rgb)?;
    Some(NeutralEstimate {
        sample_rgb,
        supporting_tiles: tiles,
        confidence: (neutral / valid.max(1.0)) * (tiles as f32 / 64.0).min(1.0),
    })
}

/// A sparse photographic hint when even basic Auto's coverage gate fails.
/// Only existing bounded-chroma tile sums are read; saturated subjects alone
/// cannot be used to infer an illuminant.
fn estimate_sparse_patches(stats: &[TileStatistics]) -> Option<NeutralEstimate> {
    let mut sum = [0.0_f64; 3];
    let mut tiles = 0;
    for s in stats {
        if s[3][2] < 8.0 || s[2].iter().any(|v| !v.is_finite() || *v <= 0.0) {
            continue;
        }
        tiles += 1;
        for (total, value) in sum.iter_mut().zip(s[2]) {
            *total += f64::from(value);
        }
    }
    if tiles < 8 || sum[1] <= 0.0 {
        return None;
    }
    let sample_rgb = [(sum[0] / sum[1]) as f32, 1.0, (sum[2] / sum[1]) as f32];
    let chroma = log_chroma(sample_rgb)?;
    if chroma.iter().any(|v| v.abs() > 0.4) {
        return None;
    }
    Some(NeutralEstimate {
        sample_rgb,
        confidence: (tiles as f32 / 256.0).min(0.25),
        supporting_tiles: tiles,
    })
}

pub fn estimate_from_statistics(stats: &[TileStatistics]) -> Option<NeutralEstimate> {
    let mut candidates = Vec::new();
    for s in stats {
        if s[3][0] < 16.0 || s[3][1] < 8.0 || s[3][2] < 16.0 {
            continue;
        }
        let Some(neutral) = log_chroma(s[2]) else {
            continue;
        };
        let Some(shades) = log_chroma(s[0].map(|v| v.powf(1.0 / 6.0))) else {
            continue;
        };
        let Some(edges) = log_chroma(s[1].map(|v| v.powf(1.0 / 6.0))) else {
            continue;
        };
        if distance(neutral, shades) > 0.15 || distance(neutral, edges) > 0.15 {
            continue;
        }
        candidates.push(neutral);
    }
    // Sparse isolated highlights and smooth monochromatic frames are not evidence.
    if candidates.len() < 16 {
        return None;
    }
    let median = |axis: usize| {
        let mut values: Vec<_> = candidates.iter().map(|v| v[axis]).collect();
        values.sort_by(f32::total_cmp);
        values[values.len() / 2]
    };
    let center = [median(0), median(1)];
    let inliers: Vec<_> = candidates
        .iter()
        .filter(|&&v| distance(v, center) < 0.10)
        .collect();
    let agreement = inliers.len() as f32 / candidates.len() as f32;
    if agreement < 0.6 || inliers.len() < 16 {
        return None;
    }
    let mut mean = [0.0_f64; 2];
    for p in &inliers {
        for c in 0..2 {
            mean[c] += f64::from(p[c]);
        }
    }
    let n = inliers.len() as f64;
    Some(NeutralEstimate {
        sample_rgb: [(mean[0] / n).exp() as f32, 1.0, (mean[1] / n).exp() as f32],
        confidence: agreement * (inliers.len() as f32 / 64.0).min(1.0),
        supporting_tiles: inliers.len(),
    })
}

#[cfg(test)]
#[path = "auto_white_balance_tests.rs"]
mod tests;
