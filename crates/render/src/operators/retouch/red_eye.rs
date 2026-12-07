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
// Red-pupil predicate and replacement follow GEGL
// operations/common-gpl3+/red-eye-removal.c (GPL-3.0-or-later; Robert Merkel,
// Andreas Røsdal, Robert Sasu) at revision
// 07596dd2d0654e2fcfa9a0e5a5be99a53d0cdc72. RedLnx code remains AGPL-3.0-only.

use image::RgbImage;
use rayon::prelude::*;
use redlnx_common::{RetouchPoint, TransformSettings};

use crate::color::{LIN_REC2020_TO_LIN_SRGB, mat3_mul_vec3, srgb_decode};
use crate::operators::detail::DetailScale;
use crate::operators::geometry::transform::{
    display_to_pre_geometry_normalized_oriented, final_display_dimensions,
};

const RED_FACTOR: f32 = 0.513_333_3;
const BLUE_FACTOR: f32 = 0.193_333_3;
/// GEGL's default threshold (0.4) is a hard cut at zero margin. The cut is
/// spread over this band of R'G'B' margin so a pupil rim does not alias; the
/// half-strength point stays on GEGL's threshold.
const SOFT_BAND: f32 = 0.02;
/// Column 0 of inv(LIN_REC2020_TO_LIN_SRGB): the linear sRGB red primary in
/// the linear Rec.2020 working space. Mirrored in `shaders/retouch.wgsl`.
const SRGB_RED_IN_REC2020: [f32; 3] = [0.627_403_9, 0.069_097_29, 0.016_391_44];
/// Display pixels between exact samples of the inverse geometry in `display_view`.
const GRID_STEP: u32 = 8;

/// Extended sRGB OETF: GEGL works on R'G'B', and scene-linear HDR values above
/// 1 keep the same curve instead of clipping.
fn encode(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// GEGL's red margin on sRGB-encoded channels: positive = a red pupil.
pub fn red_margin(encoded: [f32; 3]) -> f32 {
    RED_FACTOR * encoded[0] - encoded[1].max(BLUE_FACTOR * encoded[2])
}

/// A linear Rec.2020 pixel with its red pupil component removed. Only the
/// sRGB red channel changes, so catchlights, skin and non-red irises (negative
/// margin) are returned bit-exact.
pub(crate) fn correct(pixel: [f32; 3]) -> [f32; 3] {
    let srgb = mat3_mul_vec3(&LIN_REC2020_TO_LIN_SRGB, pixel);
    let encoded = srgb.map(encode);
    let t = ((red_margin(encoded) + SOFT_BAND) / (2.0 * SOFT_BAND)).clamp(0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    if weight <= 0.0 {
        return pixel;
    }
    // GEGL: R' <- (G' + 0.1933 B') / (2 * 0.5133). The minimum keeps the
    // soft band from ever adding red.
    let target = ((encoded[1] + BLUE_FACTOR * encoded[2]) / (2.0 * RED_FACTOR)).min(encoded[0]);
    let delta = srgb_decode(encoded[0] + (target - encoded[0]) * weight) - srgb_decode(encoded[0]);
    [
        pixel[0] + SRGB_RED_IN_REC2020[0] * delta,
        pixel[1] + SRGB_RED_IN_REC2020[1] * delta,
        pixel[2] + SRGB_RED_IN_REC2020[2] * delta,
    ]
}

/// A red pupil near a detected eye, on the display: normalized center and
/// radius as a fraction of the shorter display side. The UI moves it onto the
/// canvas the spots are stored on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RedEyeCandidate {
    pub center: RetouchPoint,
    pub radius: f32,
}

/// Resample a pre-geometry `rgb` (the frame retouch executes in) into the final
/// display geometry through the same inverse the spots use, so detections are
/// display points under crop, rotation, perspective and EXIF orientation.
/// `scale` is the detail scale of `rgb` against the native frame.
pub fn display_view(
    rgb: &RgbImage,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> RgbImage {
    let (width, height) = rgb.dimensions();
    let (display_width, display_height) =
        final_display_dimensions(width, height, transform, scale, exif_orientation);
    let mut out = RgbImage::new(display_width, display_height);
    if width == 0 || height == 0 || display_width < 2 || display_height < 2 {
        return out;
    }
    // The inverse is exact on a coarse grid and bilinear in between: over a
    // few pixels a projective map is linear far below one source pixel, and
    // resolving the geometry per pixel costs seconds on a preview.
    let (grid_w, grid_h) = (
        (display_width - 1).div_ceil(GRID_STEP) + 1,
        (display_height - 1).div_ceil(GRID_STEP) + 1,
    );
    let grid = (0..grid_w * grid_h)
        .into_par_iter()
        .map(|index| {
            let x = ((index % grid_w) * GRID_STEP).min(display_width - 1);
            let y = ((index / grid_w) * GRID_STEP).min(display_height - 1);
            display_to_pre_geometry_normalized_oriented(
                x as f32 / display_width.saturating_sub(1).max(1) as f32,
                y as f32 / display_height.saturating_sub(1).max(1) as f32,
                width,
                height,
                transform,
                exif_orientation,
            )
        })
        .collect::<Vec<_>>();
    let row_bytes = display_width as usize * 3;
    out.par_chunks_mut(row_bytes)
        .enumerate()
        .for_each(|(y, row)| {
            let (gy, fy) = cell(y as u32, display_height);
            for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let (gx, fx) = cell(x as u32, display_width);
                let corner = |dx: u32, dy: u32| grid[((gy + dy) * grid_w + gx + dx) as usize];
                let (Some(a), Some(b), Some(c), Some(d)) =
                    (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1))
                else {
                    continue;
                };
                let lerp = |p: f32, q: f32, t: f32| p + (q - p) * t;
                let sx = lerp(lerp(a.0, b.0, fx), lerp(c.0, d.0, fx), fy);
                let sy = lerp(lerp(a.1, b.1, fx), lerp(c.1, d.1, fx), fy);
                let source = rgb.get_pixel(
                    (sx * (width - 1) as f32).round() as u32,
                    (sy * (height - 1) as f32).round() as u32,
                );
                pixel.copy_from_slice(&source.0);
            }
        });
    out
}

/// The grid cell of display coordinate `v` and its fraction; the last cell is
/// shorter when the extent is not a multiple of the step.
fn cell(v: u32, extent: u32) -> (u32, f32) {
    let last = extent - 1;
    let index = (v / GRID_STEP).min(last.saturating_sub(1) / GRID_STEP);
    let start = index * GRID_STEP;
    let end = (start + GRID_STEP).min(last).max(start + 1);
    (index, (v - start) as f32 / (end - start) as f32)
}

/// Red pupils around detected eyes of a display-geometry `view`. `eyes` holds
/// each face's two eye landmarks, normalized to `view`. The landmarks only
/// bound the search: an eye yields a candidate when a clearly red seed grows,
/// by the GEGL margin the correction uses, into a compact pupil-sized blob.
/// Dim reddish skin and lid shadows stay below the seed and growth levels.
pub fn find_red_eyes(view: &RgbImage, eyes: &[[[f32; 2]; 2]]) -> Vec<RedEyeCandidate> {
    const SEED_MARGIN: f32 = 0.1;
    let (width, height) = view.dimensions();
    if width < 2 || height < 2 {
        return Vec::new();
    }
    let margin = |x: u32, y: u32| {
        let encoded = view.get_pixel(x, y).0.map(|c| f32::from(c) / 255.0);
        if encoded[0] > 0.1 {
            red_margin(encoded)
        } else {
            f32::NEG_INFINITY
        }
    };
    let to_pixels = |p: [f32; 2]| (p[0] * (width - 1) as f32, p[1] * (height - 1) as f32);
    let mut candidates = Vec::new();
    for pair in eyes {
        let (left, right) = (to_pixels(pair[0]), to_pixels(pair[1]));
        let interocular = (left.0 - right.0).hypot(left.1 - right.1);
        if !interocular.is_finite() || interocular < 6.0 {
            continue;
        }
        for (ex, ey) in [left, right] {
            // Iris radius is about 0.1 of the interocular distance; the window
            // absorbs landmark error without reaching the other eye or the lips.
            let window = 0.25 * interocular;
            let inside = |x: u32, y: u32| {
                (x as f32 - ex).powi(2) + (y as f32 - ey).powi(2) <= window * window
            };
            let y0 = (ey - window).floor().max(0.0) as u32;
            let y1 = (ey + window).ceil().min((height - 1) as f32) as u32;
            let x0 = (ex - window).floor().max(0.0) as u32;
            let x1 = (ex + window).ceil().min((width - 1) as f32) as u32;
            let Some((seed, seed_margin)) = (y0..=y1)
                .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
                .filter(|&(x, y)| inside(x, y))
                .map(|(x, y)| ((x, y), margin(x, y)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
            else {
                continue;
            };
            if seed_margin < SEED_MARGIN {
                continue;
            }
            // 4-connected growth over the pupil, relative to its own seed so a
            // dim pupil and a bright one keep the same share of their rim.
            let grow = (0.4 * seed_margin).max(SOFT_BAND);
            let columns = (x1 - x0 + 1) as usize;
            let mut visited = vec![false; columns * (y1 - y0 + 1) as usize];
            let mut stack = vec![seed];
            let (mut count, mut sx, mut sy, mut sxx) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
            while let Some((x, y)) = stack.pop() {
                let index = (y - y0) as usize * columns + (x - x0) as usize;
                if visited[index] || !inside(x, y) || margin(x, y) < grow {
                    continue;
                }
                visited[index] = true;
                count += 1.0;
                // Seed-relative sums keep the variance exact in f32.
                let (dx, dy) = (x as f32 - seed.0 as f32, y as f32 - seed.1 as f32);
                sx += dx;
                sy += dy;
                sxx += dx * dx + dy * dy;
                if x > x0 {
                    stack.push((x - 1, y));
                }
                if x < x1 {
                    stack.push((x + 1, y));
                }
                if y > y0 {
                    stack.push((x, y - 1));
                }
                if y < y1 {
                    stack.push((x, y + 1));
                }
            }
            let (mx, my) = (sx / count, sy / count);
            let blob = (count / std::f32::consts::PI).sqrt();
            // A disk of radius `blob` has mean squared distance blob^2 / 2 about
            // its centre; a smear along a lid or vein spreads much further.
            let spread = sxx / count - mx * mx - my * my;
            if count < 4.0 || blob > 0.15 * interocular || spread > 2.25 * blob * blob / 2.0 {
                continue;
            }
            // The grown blob stops short of the pupil's soft red rim; the iris
            // around it is not red, so reach it and let the margin decide.
            let radius = (blob * 2.0 + 1.0).clamp(1.5, 0.12 * interocular);
            candidates.push(RedEyeCandidate {
                center: RetouchPoint {
                    x: (seed.0 as f32 + mx) / (width - 1) as f32,
                    y: (seed.1 as f32 + my) / (height - 1) as f32,
                },
                radius: radius / width.min(height) as f32,
            });
        }
    }
    candidates
}

#[cfg(test)]
#[path = "red_eye_tests.rs"]
mod tests;
