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
// Adapted from darktable retouch.c and common/heal.c (GPL-3.0+).

use rayon::prelude::*;
use redlnx_common::{RetouchMode, RetouchPoint, RetouchSpot, TransformSettings};

use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

pub(crate) mod brush;
pub(crate) mod membrane;
pub mod red_eye;
pub(crate) mod source_transform;
use source_transform::SourceTransform;

pub fn apply(image: &mut LinearImage, spots: &[RetouchSpot], transform: &TransformSettings) {
    apply_scaled(image, spots, transform, DetailScale::NATIVE);
}

pub fn apply_scaled(
    image: &mut LinearImage,
    spots: &[RetouchSpot],
    transform: &TransformSettings,
    scale: DetailScale,
) {
    apply_scaled_oriented(image, spots, transform, scale, None);
}

pub(crate) fn apply_scaled_oriented(
    image: &mut LinearImage,
    spots: &[RetouchSpot],
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) {
    for spot in spots
        .iter()
        .filter(|spot| spot.enabled && spot.opacity > 0.0)
    {
        let Some(spot) = crate::operators::geometry::transform::spot_on_display(
            &spot.sanitized(),
            image.width,
            image.height,
            transform,
            scale,
            exif_orientation,
        ) else {
            continue;
        };
        apply_spot(image, &spot, transform, scale, exif_orientation);
    }
}

/// Unclamped: a spot outside the crop still sits on its own canvas pixels.
fn source_point(
    point: RetouchPoint,
    image: &LinearImage,
    transform: &TransformSettings,
    exif_orientation: Option<u16>,
) -> Option<(f32, f32)> {
    crate::operators::geometry::transform::display_to_pre_geometry_normalized_oriented_unclamped(
        point.x,
        point.y,
        image.width,
        image.height,
        transform,
        exif_orientation,
    )
}

fn apply_spot(
    image: &mut LinearImage,
    spot: &RetouchSpot,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) {
    let red_eye = spot.mode == RetouchMode::RedEye;
    let Some(target) = source_point(spot.center, image, transform, exif_orientation) else {
        return;
    };
    let Some(source) = source_point(spot.source_point, image, transform, exif_orientation) else {
        return;
    };
    let Some(source_transform) = SourceTransform::resolve(
        spot,
        image.width,
        image.height,
        transform,
        scale,
        exif_orientation,
    ) else {
        return;
    };
    let tx = target.0 * (image.width - 1) as f32;
    let ty = target.1 * (image.height - 1) as f32;
    let sx = source.0 * (image.width - 1) as f32;
    let sy = source.1 * (image.height - 1) as f32;
    let mut dabs = brush::resolve_dabs(
        spot,
        image.width,
        image.height,
        transform,
        scale,
        exif_orientation,
    );
    if dabs.is_empty() {
        let Some(dab) = brush::resolve_target_dab(
            spot,
            image.width,
            image.height,
            transform,
            scale,
            exif_orientation,
        ) else {
            return;
        };
        dabs.push(dab);
    }
    let (min_x, min_y, max_x, max_y) = dabs.iter().fold(
        (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ),
        |(min_x, min_y, max_x, max_y), &dab| {
            let bounds = dab.bounds();
            (
                min_x.min(bounds.0),
                min_y.min(bounds.1),
                max_x.max(bounds.2),
                max_y.max(bounds.3),
            )
        },
    );
    let x0 = min_x.floor().max(0.0) as usize;
    let y0 = min_y.floor().max(0.0) as usize;
    let x1 = max_x.ceil().min((image.width - 1) as f32) as usize + 1;
    let y1 = max_y.ceil().min((image.height - 1) as f32) as usize + 1;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let source_transform = source_transform.validated_for_bounds(
        x0 as f32,
        y0 as f32,
        (x1 - 1) as f32,
        (y1 - 1) as f32,
    );
    let (pw, ph) = (x1 - x0, y1 - y0);
    let mut sampled = vec![[0.0; 3]; pw * ph];
    let mut mask = vec![0.0; pw * ph];
    for py in 0..ph {
        for px in 0..pw {
            let dx = x0 as f32 + px as f32 - tx;
            let dy = y0 as f32 + py as f32 - ty;
            let (sample_x, sample_y) = source_transform
                .sample(x0 as f32 + px as f32, y0 as f32 + py as f32)
                .unwrap_or((sx + dx, sy + dy));
            sampled[py * pw + px] = if red_eye {
                red_eye::correct(image.pixels[(y0 + py) * image.width as usize + x0 + px])
            } else {
                sample(image, sample_x, sample_y)
            };
            mask[py * pw + px] = dabs.iter().fold(0.0, |coverage, &dab| {
                let profile = dab_profile(
                    dab.normalized_distance(x0 as f32 + px as f32, y0 as f32 + py as f32),
                    spot.feather,
                );
                let alpha = dab.alpha * profile;
                coverage + alpha * (1.0 - coverage)
            });
        }
    }
    match spot.mode {
        RetouchMode::Heal => heal_patch(image, x0, y0, pw, ph, &mask, &mut sampled),
        // Without the GPU a removal fills from the spot's border alone, the
        // membrane over the frame's own pixels; the content-aware fill is the
        // GPU's.
        RetouchMode::Remove => membrane::solve(&mut sampled, &mask, pw as u32, ph as u32),
        RetouchMode::Clone | RetouchMode::RedEye => {}
    }
    let width = image.width as usize;
    image.pixels[y0 * width..y1 * width]
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(py, row)| {
            for px in 0..pw {
                let alpha = mask[py * pw + px] * spot.opacity;
                if alpha <= 0.0 {
                    continue;
                }
                let dst = &mut row[x0 + px];
                let src = sampled[py * pw + px];
                for channel in 0..3 {
                    dst[channel] += (src[channel] - dst[channel]) * alpha;
                }
            }
        });
}

fn dab_profile(distance: f32, feather: f32) -> f32 {
    if distance >= 1.0 {
        return 0.0;
    }
    let feather_start = (1.0 - feather).clamp(0.0, 1.0);
    if distance <= feather_start {
        return 1.0;
    }
    let t = ((1.0 - distance) / (1.0 - feather_start).max(1.0e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn heal_patch(
    image: &LinearImage,
    x0: usize,
    y0: usize,
    pw: usize,
    ph: usize,
    mask: &[f32],
    source: &mut [[f32; 3]],
) {
    let width = image.width as usize;
    let mut field = vec![[0.0; 3]; pw * ph];
    for y in 0..ph {
        for x in 0..pw {
            let target = image.pixels[(y0 + y) * width + x0 + x];
            for c in 0..3 {
                field[y * pw + x][c] = target[c] - source[y * pw + x][c];
            }
        }
    }
    if !mask.iter().any(|&value| value > 0.0) {
        return;
    }
    membrane::solve(&mut field, mask, pw as u32, ph as u32);
    for (pixel, correction) in source.iter_mut().zip(field) {
        for c in 0..3 {
            pixel[c] += correction[c];
        }
    }
}

fn sample(image: &LinearImage, x: f32, y: f32) -> [f32; 3] {
    let w = image.width as usize;
    let h = image.height as usize;
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let mut out = [0.0; 3];
    for (c, channel) in out.iter_mut().enumerate() {
        let top = image.pixels[y0 * w + x0][c] * (1.0 - fx) + image.pixels[y0 * w + x1][c] * fx;
        let bottom = image.pixels[y1 * w + x0][c] * (1.0 - fx) + image.pixels[y1 * w + x1][c] * fx;
        *channel = top * (1.0 - fy) + bottom * fy;
    }
    out
}

/// The spot's radius in search cells: the search costs the same at any brush size.
const SEARCH_RADIUS_CELLS: i32 = 8;

/// The source whose surroundings best match the spot's: the ring of known pixels
/// around the target is compared with the ring around each candidate, never the
/// defect itself, which would draw the source towards what is being removed.
pub fn suggest_source_scaled_oriented(
    image: &LinearImage,
    center: RetouchPoint,
    radius: f32,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> RetouchPoint {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 {
        return center;
    }
    let (display_width, display_height) =
        crate::operators::geometry::transform::final_display_dimensions(
            image.width,
            image.height,
            transform,
            scale,
            exif_orientation,
        );
    let max_x = display_width.saturating_sub(1).max(1) as f32;
    let max_y = display_height.saturating_sub(1).max(1) as f32;
    let r = (radius.clamp(0.001, 0.5) * display_width.min(display_height) as f32).max(2.0);
    // In cells: the target disc's radius, the ring around it and the search reach.
    let (k, ring, reach) = (
        SEARCH_RADIUS_CELLS,
        SEARCH_RADIUS_CELLS / 2,
        4 * SEARCH_RADIUS_CELLS,
    );
    let cell = r / k as f32;
    let (cx, cy) = (
        center.x.clamp(0.0, 1.0) * max_x,
        center.y.clamp(0.0, 1.0) * max_y,
    );
    let half = reach + k + ring;
    let side = 2 * half + 1;
    // The neighbourhood resampled once on display-aligned cells, cube-root encoded
    // (as CIE L*) so a shadow's texture weighs like a highlight's; `None` off the frame.
    let grid: Vec<Option<[f32; 3]>> = (0..side * side)
        .map(|i| {
            let x = cx + (i % side - half) as f32 * cell;
            let y = cy + (i / side - half) as f32 * cell;
            if !(0.0..=max_x).contains(&x) || !(0.0..=max_y).contains(&y) {
                return None;
            }
            let point = RetouchPoint {
                x: x / max_x,
                y: y / max_y,
            };
            let (sx, sy) = source_point(point, image, transform, exif_orientation)?;
            Some(sample(image, sx * (w - 1) as f32, sy * (h - 1) as f32).map(f32::cbrt))
        })
        .collect();
    let at = |x: i32, y: i32| grid[((y + half) * side + x + half) as usize];
    let outer = (k + ring).pow(2);
    let ring_cells: Vec<(i32, i32)> = (-k - ring..=k + ring)
        .flat_map(|y| (-k - ring..=k + ring).map(move |x| (x, y)))
        .filter(|&(x, y)| (k * k + 1..=outer).contains(&(x * x + y * y)))
        .collect();
    // A source disc cut by the frame heals from clamped edge pixels: last resort.
    let clipped = |dx: i32, dy: i32| {
        let (x, y) = (cx + dx as f32 * cell, cy + dy as f32 * cell);
        x < r || y < r || x > max_x - r || y > max_y - r
    };
    // (clipped, mean squared difference, squared distance, offset): the first
    // in scan order of the least wins, so the suggestion is deterministic.
    let mut best: Option<(bool, f32, i32, i32, i32)> = None;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let distance = dx * dx + dy * dy;
            // The source disc never overlaps the target: what heals is never the defect.
            if distance < 4 * k * k {
                continue;
            }
            let (mut sum, mut pairs) = (0.0f32, 0u32);
            for &(x, y) in &ring_cells {
                let (sx, sy) = (x + dx, y + dy);
                if sx * sx + sy * sy <= k * k {
                    continue;
                }
                if let (Some(t), Some(s)) = (at(x, y), at(sx, sy)) {
                    sum += (t[0] - s[0]).powi(2) + (t[1] - s[1]).powi(2) + (t[2] - s[2]).powi(2);
                    pairs += 1;
                }
            }
            if pairs == 0 {
                continue;
            }
            let key = (clipped(dx, dy), sum / pairs as f32, distance, dx, dy);
            if best.is_none_or(|b| {
                key.0
                    .cmp(&b.0)
                    .then(key.1.total_cmp(&b.1))
                    .then(key.2.cmp(&b.2))
                    .is_lt()
            }) {
                best = Some(key);
            }
        }
    }
    let Some((.., dx, dy)) = best else {
        // Nothing around the spot to compare: the far side, never the target itself.
        return RetouchPoint {
            x: if center.x < 0.5 { 1.0 } else { 0.0 },
            y: center.y.clamp(0.0, 1.0),
        };
    };
    RetouchPoint {
        x: ((cx + dx as f32 * cell) / max_x).clamp(0.0, 1.0),
        y: ((cy + dy as f32 * cell) / max_y).clamp(0.0, 1.0),
    }
}

#[cfg(test)]
#[path = "spot_retouch_tests.rs"]
mod tests;
