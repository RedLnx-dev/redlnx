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
// AI mask edges on the photo's own edges, in two stages. The device runs both
// (`gpu::spatial::ops::masks::edge_refine`); these are the CPU twins, with the
// same tiles, windows, edge replication and unorm16 results.
//
// Both stages filter against the log of the scene-linear frame: it keeps the
// contrast a display rendering compresses in the highlights (haze on snow),
// and leaves the filter blind to exposure and white balance.
//
// Placement, once per producer run, on the producer frame scaled to at most
// `PLACEMENT_LONG_SIDE`: a colour guided filter (He, Sun, Tang, "Guided Image
// Filtering", TPAMI 2013) of the model plane, a model decision cell and a half
// wide, moves the edge onto the photo's within a band around the model's
// edge. A component the model does not select on its side is dropped, so the
// filter adds no island and eats no crest; a smoothstep narrows the
// transition the filter widens. A narrow pass of the render stage's snap, on
// the same frame, then sets the edge on that frame's pixels.
//
// Render, wherever a render is finer than the raster: a narrow guided filter
// of the resampled raster against the frame being rendered, kept within the
// raster's own range around each pixel. The edge lands on the frame's pixels
// and moves at most about a raster pixel; where the photo draws it within a
// few pixels it is steepened, where the photo has no edge (haze, a glow) it
// keeps its width, and the filter's shallow tails beside it settle on their
// side.
//
// Colour, after the render stage and at every render size, for the mask types
// `edge_stage` names: the edge drawn from the photo's colours. In a band
// around the selection's 0.5 contour, the local mean colours of the sure
// inside and the sure outside
// (window sums over the display-encoded frame) give each pixel an alpha, its
// projection on the line between them. Where the two means stand clearly apart
// from the local noise the alpha replaces the selection, ramping in from the
// band's sides; elsewhere the selection stays.
//
// The filters run on tiles: a tile's window carries the halo its windows
// reach, so the tiles give the whole image's filter, one tile of memory at a
// time; a tile around which the plane is flat keeps it as it is.

use redlnx_common::utils::smoothstep;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use rayon::prelude::*;
use redlnx_common::{LandscapeRegion, Mask, SubjectSelection};

use crate::operators::masks_refinement::{dilate_weight_map, erode_weight_map};
use crate::operators::masks_semantic::RasterRef;
use crate::pipeline::LinearImage;

/// Longest side of the frame the placement runs on.
pub const PLACEMENT_LONG_SIDE: u32 = 2048;
/// Blur of the placement guide, in its pixels: the decision follows edges,
/// not noise.
pub const PLACEMENT_GUIDE_SIGMA: f32 = 1.0;
/// Placement regularisation, in squared stops.
pub const PLACEMENT_EPSILON: f32 = 1e-3;
/// Guided-filter radius of the placement, in model cells.
const PLACEMENT_RADIUS_CELLS: f32 = 1.5;
/// Half-width of the band the placement moves the edge in, in model cells.
const PLACEMENT_BAND_CELLS: f32 = 1.5;
/// A segmentation model decides at a quarter of its input.
const MODEL_STRIDE: f32 = 4.0;
/// The filtered probability band spread over 0..1.
pub const SHARPEN_LOW: f32 = 0.3;
pub const SHARPEN_HIGH: f32 = 0.7;

/// Render-stage window radius, in render pixels.
pub const FINE_RADIUS: u32 = 6;
/// Render-stage regularisation, in squared stops.
pub const FINE_EPSILON: f32 = 1e-3;
/// Blur of the render-stage guide, in render pixels.
pub const FINE_GUIDE_SIGMA: f32 = 1.5;
/// Floor of the log guide: 14 stops under the white point.
pub const LOG_FLOOR: f32 = 1.0 / 16384.0;
/// How far the render stage may move an edge, in raster pixels, and at most
/// in render pixels.
const FINE_REACH_RASTER_PX: f32 = 1.5;
const FINE_MAX_REACH: u32 = 12;
/// A render-stage transition narrower than `FINE_STEEP_PX` takes the
/// smoothstep over `FINE_SHARPEN_LOW..FINE_SHARPEN_HIGH`; one wider than
/// `FINE_GENTLE_PX` keeps its width; between, a blend. A weight farther than
/// `FINE_TAIL_LOW..FINE_TAIL_HIGH` from 0.5 takes the smoothstep whatever its
/// slope: the filter's shallow tails, not a transition.
pub const FINE_STEEP_PX: f32 = 8.0;
pub const FINE_GENTLE_PX: f32 = 16.0;
pub const FINE_SHARPEN_LOW: f32 = 0.2;
pub const FINE_SHARPEN_HIGH: f32 = 0.8;
pub const FINE_TAIL_LOW: f32 = 0.25;
pub const FINE_TAIL_HIGH: f32 = 0.4;
/// The placement's closing snap: window radius and reach, producer pixels.
pub const SNAP_RADIUS: u32 = 8;
pub const SNAP_REACH: u32 = 4;

/// Side of a tile, even so a packed word never spans two tiles.
pub const TILE: u32 = 512;
/// Spread of a plane around a tile under which the tile keeps the plane: no
/// filter there could move a weight by more.
const FLAT: f32 = 1.0 / 1024.0;
/// Render-stage results kept for later renders of the same raster and canvas.
const FINE_CACHE_CAP_BYTES: usize = 128 * 1024 * 1024;

/// Half-width of the colour band around the 0.5 contour, as a fraction of the
/// canvas long side.
const COLOUR_BAND: f32 = 0.005;
/// Radius of the inside/outside statistics window, in band half-widths.
const COLOUR_WINDOW_BANDS: u32 = 3;
/// Separation-to-noise ramp of the confidence.
pub const COLOUR_SNR_LOW: f32 = 2.0;
pub const COLOUR_SNR_HIGH: f32 = 4.0;
/// Noise floor, display-encoded units.
pub const COLOUR_NOISE_FLOOR: f32 = 1e-3;
/// Guard of the projection on a vanishing separation.
pub const COLOUR_SEPARATION_GUARD: f32 = 1e-6;
/// Width of the confidence ramp from the band's sides, in band half-widths.
const COLOUR_SEAM_BANDS: f32 = 0.3;
/// Box sums per colour tile: inside and outside counts, colour sums and
/// squared-norm sums.
pub const COLOUR_SUMS: u32 = 10;

/// The edge stage of an AI mask type: the render stage's snap, or the snap
/// and the colour edge. The one place the policy per mask type lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeStage {
    Snap,
    Colour,
}

/// Sky and click (object) selections take the colour edge; the Subject's hair
/// (July matting) and the face parts keep the snap, which measured better
/// there.
pub fn edge_stage(mask: &Mask) -> EdgeStage {
    match mask {
        Mask::Sky(sky) if sky.region == LandscapeRegion::Sky => EdgeStage::Colour,
        Mask::Subject(subject) if matches!(subject.selection, SubjectSelection::Object(_)) => {
            EdgeStage::Colour
        }
        _ => EdgeStage::Snap,
    }
}

/// The colour edge's windows on a canvas, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColourBand {
    /// Half-width of the band.
    pub band: u32,
}

impl ColourBand {
    pub fn new(canvas: (u32, u32)) -> Self {
        let long = canvas.0.max(canvas.1) as f32;
        Self {
            band: ((COLOUR_BAND * long).round() as u32).max(1),
        }
    }

    /// Radius of the statistics window.
    pub fn window(&self) -> u32 {
        COLOUR_WINDOW_BANDS * self.band
    }

    /// How far the contour distance looks: past it a pixel is sure.
    pub fn reach(&self) -> u32 {
        self.band + 1
    }

    /// Pixels a tile reaches past its interior: the statistics window over
    /// pixels whose side reads the selection a reach away.
    pub fn halo(&self) -> u32 {
        self.window() + self.reach()
    }

    /// Width of the confidence ramp from the band's sides.
    pub fn seam(&self) -> f32 {
        COLOUR_SEAM_BANDS * self.band as f32
    }
}

/// The placement's windows on a guide `guide_long` pixels long that carries
/// a model plane `model_long` pixels long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Guided-filter radius.
    pub radius: u32,
    /// Half-width of the band around the model's edge.
    pub band: u32,
    /// Steps a component may run from the model's side of it.
    pub reach: u32,
}

impl Placement {
    pub fn new(guide_long: u32, model_long: u32) -> Self {
        let cell = MODEL_STRIDE * guide_long as f32 / model_long.max(1) as f32;
        let band = (PLACEMENT_BAND_CELLS * cell).round().max(1.0) as u32;
        Self {
            radius: (PLACEMENT_RADIUS_CELLS * cell).round().max(1.0) as u32,
            band,
            reach: 4 * band,
        }
    }

    /// Pixels a placement tile reaches past its interior: the filter's two
    /// windows, the band, or the closing snap's windows and slope.
    pub fn halo(&self) -> u32 {
        (2 * self.radius).max(self.band).max(2 * SNAP_RADIUS + 1)
    }
}

/// A 0..1 weight as unorm16, rounded as `pack2x16unorm` rounds.
pub fn unorm16(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16
}

pub fn from_unorm16(value: u16) -> f32 {
    f32::from(value) / 65535.0
}

/// A tile, in image pixels: the pixels it writes and the window it is
/// developed on (the interior and its halo, within the image), as
/// `[x0, y0, x1, y1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FineTile {
    pub interior: [u32; 4],
    pub window: [u32; 4],
}

/// The [`TILE`] tiles of a `dims` image a filter develops: those around which
/// `spread` (a plane's maximum minus minimum over a rectangle) reaches
/// [`FLAT`] within `reach`, each with a `halo`.
pub fn tiles(
    dims: (u32, u32),
    halo: u32,
    reach: u32,
    spread: impl Fn([u32; 4]) -> f32,
) -> Vec<FineTile> {
    tiles_where(dims, halo, reach, |near| spread(near) >= FLAT)
}

/// The [`TILE`] tiles of a `dims` image for which `develop` holds on the
/// tile grown by `reach`, each with a `halo`.
fn tiles_where(
    dims: (u32, u32),
    halo: u32,
    reach: u32,
    develop: impl Fn([u32; 4]) -> bool,
) -> Vec<FineTile> {
    let (w, h) = dims;
    let mut tiles = Vec::new();
    for y0 in (0..h).step_by(TILE as usize) {
        for x0 in (0..w).step_by(TILE as usize) {
            let (x1, y1) = ((x0 + TILE).min(w), (y0 + TILE).min(h));
            let near = [
                x0.saturating_sub(reach),
                y0.saturating_sub(reach),
                (x1 + reach).min(w),
                (y1 + reach).min(h),
            ];
            if !develop(near) {
                continue;
            }
            tiles.push(FineTile {
                interior: [x0, y0, x1, y1],
                window: [
                    x0.saturating_sub(halo),
                    y0.saturating_sub(halo),
                    (x1 + halo).min(w),
                    (y1 + halo).min(h),
                ],
            });
        }
    }
    tiles
}

/// The spread of a row-major plane `width` wide over `rect`.
pub fn plane_spread(plane: &[f32], width: u32, rect: [u32; 4]) -> f32 {
    let [x0, y0, x1, y1] = rect.map(|v| v as usize);
    let width = width as usize;
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for y in y0..y1 {
        for value in &plane[y * width + x0..y * width + x1] {
            low = low.min(*value);
            high = high.max(*value);
        }
    }
    (high - low).max(0.0)
}

/// The spread a raster resampled onto a buffer at `origin` of `canvas` can
/// have over `rect` of the buffer: that of the raster texels its bilinear
/// taps there read.
pub fn raster_spread(
    raster: RasterRef<'_>,
    canvas: (u32, u32),
    origin: (u32, u32),
    rect: [u32; 4],
) -> f32 {
    raster_range(raster, canvas, origin, rect).map_or(0.0, |(low, high)| (high - low).max(0.0))
}

/// The lowest and highest values the raster's bilinear taps over `rect` of
/// the buffer read, as in [`raster_spread`].
fn raster_range(
    raster: RasterRef<'_>,
    canvas: (u32, u32),
    origin: (u32, u32),
    rect: [u32; 4],
) -> Option<(f32, f32)> {
    if raster.width == 0 || raster.height == 0 || rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    let texels = |start: u32, end: u32, offset: u32, size: u32, full: u32| {
        let at =
            |pixel: u32| ((pixel + offset) as f32 + 0.5) * size as f32 / full.max(1) as f32 - 0.5;
        let low = (at(start).floor().max(0.0) as u32).min(size - 1);
        let high = (at(end - 1).ceil().max(0.0) as u32 + 1).min(size - 1);
        (low, high)
    };
    let (tx0, tx1) = texels(rect[0], rect[2], origin.0, raster.width, canvas.0);
    let (ty0, ty1) = texels(rect[1], rect[3], origin.1, raster.height, canvas.1);
    let width = raster.width as usize;
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for y in ty0 as usize..=ty1 as usize {
        for value in &raster.weights[y * width + tx0 as usize..=y * width + tx1 as usize] {
            let value = value.clamp(0.0, 1.0);
            low = low.min(value);
            high = high.max(value);
        }
    }
    Some((low, high))
}

/// The colour edge's tiles of a `dims` buffer at `origin` of `canvas`
/// carrying `raster`: those within the band of a 0.5 crossing the render
/// stage may have moved by up to its largest reach.
pub fn colour_tiles(
    raster: RasterRef<'_>,
    canvas: (u32, u32),
    origin: (u32, u32),
    dims: (u32, u32),
    band: ColourBand,
) -> Vec<FineTile> {
    tiles_where(dims, band.halo(), band.reach() + FINE_MAX_REACH, |near| {
        raster_range(raster, canvas, origin, near)
            .is_some_and(|(low, high)| low < 0.5 && high >= 0.5)
    })
}

/// The window of a row-major plane `width` wide.
fn window_of<T: Copy + Send + Sync>(plane: &[T], width: u32, window: [u32; 4]) -> Vec<T> {
    let [x0, y0, x1, y1] = window.map(|v| v as usize);
    let width = width as usize;
    (y0..y1)
        .flat_map(|y| plane[y * width + x0..y * width + x1].iter().copied())
        .collect()
}

/// Write `values`, the `interior` of a window starting at `window`, into a
/// row-major image `width` wide.
fn write_interior<T: Copy>(
    image: &mut [T],
    width: u32,
    tile: &FineTile,
    values: &[T],
    window_width: usize,
) {
    let [x0, y0, x1, y1] = tile.interior.map(|v| v as usize);
    let [wx0, wy0, ..] = tile.window.map(|v| v as usize);
    let width = width as usize;
    for y in y0..y1 {
        let from = (y - wy0) * window_width + (x0 - wx0);
        image[y * width + x0..y * width + x1].copy_from_slice(&values[from..from + x1 - x0]);
    }
}

/// A colour guide's window statistics, shared by every plane filtered on it.
pub struct GuideStats<'a> {
    width: usize,
    height: usize,
    radius: usize,
    image: &'a [[f32; 3]],
    mean: Vec<[f32; 3]>,
    /// Inverse of the regularised colour covariance: `rr rg rb gg gb bb`.
    inverse: Vec<[f32; 6]>,
}

impl<'a> GuideStats<'a> {
    pub fn new(
        image: &'a [[f32; 3]],
        width: usize,
        height: usize,
        radius: usize,
        epsilon: f32,
    ) -> Self {
        let channel = |c: usize| image.iter().map(|pixel| pixel[c]).collect::<Vec<_>>();
        let means: [Vec<f32>; 3] =
            std::array::from_fn(|c| box_mean(&channel(c), width, height, radius));
        let products = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)].map(|(i, j)| {
            let product = image
                .iter()
                .map(|pixel| pixel[i] * pixel[j])
                .collect::<Vec<_>>();
            box_mean(&product, width, height, radius)
        });
        let (mean, inverse) = (0..width * height)
            .map(|n| {
                let m = [means[0][n], means[1][n], means[2][n]];
                let cov = |k: usize, i: usize, j: usize| products[k][n] - m[i] * m[j];
                let (rr, rg, rb) = (cov(0, 0, 0) + epsilon, cov(1, 0, 1), cov(2, 0, 2));
                let (gg, gb, bb) = (cov(3, 1, 1) + epsilon, cov(4, 1, 2), cov(5, 2, 2) + epsilon);
                let c00 = gg * bb - gb * gb;
                let c01 = rb * gb - rg * bb;
                let c02 = rg * gb - rb * gg;
                let det = rr * c00 + rg * c01 + rb * c02;
                let inverse = if det.abs() > 1e-30 {
                    [
                        c00 / det,
                        c01 / det,
                        c02 / det,
                        (rr * bb - rb * rb) / det,
                        (rb * rg - rr * gb) / det,
                        (rr * gg - rg * rg) / det,
                    ]
                } else {
                    [0.0; 6]
                };
                (m, inverse)
            })
            .unzip();
        Self {
            width,
            height,
            radius,
            image,
            mean,
            inverse,
        }
    }

    /// `mean_a · I + mean_b`: the guided filter of `p`, unclamped.
    pub fn filter(&self, p: &[f32]) -> Vec<f32> {
        let (w, h, r) = (self.width, self.height, self.radius);
        let mean_p = box_mean(p, w, h, r);
        let cross: [Vec<f32>; 3] = std::array::from_fn(|c| {
            let product = self
                .image
                .iter()
                .zip(p)
                .map(|(pixel, weight)| pixel[c] * weight)
                .collect::<Vec<_>>();
            box_mean(&product, w, h, r)
        });
        let (a, b): (Vec<[f32; 3]>, Vec<f32>) = (0..w * h)
            .map(|n| {
                let m = self.mean[n];
                let v = [0, 1, 2].map(|c| cross[c][n] - m[c] * mean_p[n]);
                let [rr, rg, rb, gg, gb, bb] = self.inverse[n];
                let a = [
                    rr * v[0] + rg * v[1] + rb * v[2],
                    rg * v[0] + gg * v[1] + gb * v[2],
                    rb * v[0] + gb * v[1] + bb * v[2],
                ];
                (a, mean_p[n] - (a[0] * m[0] + a[1] * m[1] + a[2] * m[2]))
            })
            .unzip();
        let mean_a: [Vec<f32>; 3] = std::array::from_fn(|c| {
            box_mean(&a.iter().map(|value| value[c]).collect::<Vec<_>>(), w, h, r)
        });
        let mean_b = box_mean(&b, w, h, r);
        (0..w * h)
            .map(|n| {
                let pixel = self.image[n];
                mean_a[0][n] * pixel[0]
                    + mean_a[1][n] * pixel[1]
                    + mean_a[2][n] * pixel[2]
                    + mean_b[n]
            })
            .collect()
    }
}

/// The placement of `plane`, a model plane resampled to `guide` (the
/// blurred log guide, `dims`).
pub fn place(
    guide: &[[f32; 3]],
    dims: (u32, u32),
    plane: &[f32],
    placement: Placement,
) -> Vec<f32> {
    let (width, height) = dims;
    let (w, h) = (width as usize, height as usize);
    let halo = placement.halo();
    let tiles = tiles(dims, halo, halo, |rect| plane_spread(plane, width, rect));
    let developed = tiles
        .par_iter()
        .map(|tile| {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let (ww, wh) = ((wx1 - wx0) as usize, (wy1 - wy0) as usize);
            let image = window_of(guide, width, tile.window);
            let local = window_of(plane, width, tile.window);
            let q = GuideStats::new(&image, ww, wh, placement.radius as usize, PLACEMENT_EPSILON)
                .filter(&local)
                .into_iter()
                .map(unorm16)
                .collect::<Vec<_>>();
            let model = local
                .iter()
                .map(|p| if *p >= 0.5 { 1.0 } else { 0.0 })
                .collect::<Vec<f32>>();
            let band_radius = placement.band as usize;
            let grown = dilate_weight_map(&model, ww, wh, band_radius);
            let shrunk = erode_weight_map(&model, ww, wh, band_radius);
            let band = grown
                .iter()
                .zip(&shrunk)
                .map(|(grown, shrunk)| grown != shrunk)
                .collect::<Vec<bool>>();
            (q, band, ww)
        })
        .collect::<Vec<_>>();
    // Off the tiles the filter is the plane and there is no band.
    let mut filtered = plane.iter().map(|p| unorm16(*p)).collect::<Vec<u16>>();
    let mut band = vec![false; w * h];
    for (tile, (q, tile_band, ww)) in tiles.iter().zip(developed) {
        write_interior(&mut filtered, width, tile, &q, ww);
        write_interior(&mut band, width, tile, &tile_band, ww);
    }
    let above = |n: usize| from_unorm16(filtered[n]) >= 0.5;
    let decide = (0..w * h)
        .map(|n| if band[n] { above(n) } else { plane[n] >= 0.5 })
        .collect::<Vec<bool>>();
    let steps = placement.reach as usize;
    let inside = reach(w, h, steps, |n| decide[n], |n| plane[n] >= 0.5);
    let outside = reach(w, h, steps, |n| !decide[n], |n| plane[n] < 0.5);
    let placed = (0..w * h)
        .map(|n| {
            let value = if !band[n] {
                plane[n]
            } else {
                let q = from_unorm16(filtered[n]);
                let clean = inside[n] || (!outside[n] && plane[n] >= 0.5);
                if clean == (q >= 0.5) {
                    smoothstep(SHARPEN_LOW, SHARPEN_HIGH, q)
                } else if clean {
                    1.0
                } else {
                    0.0
                }
            };
            from_unorm16(unorm16(value))
        })
        .collect::<Vec<f32>>();
    // Off the tiles the placement left the model plane, flat there.
    let snapped = tiles
        .par_iter()
        .map(|tile| {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let (ww, wh) = ((wx1 - wx0) as usize, (wy1 - wy0) as usize);
            let values = snap(
                &window_of(guide, width, tile.window),
                &window_of(&placed, width, tile.window),
                (ww, wh),
                (SNAP_RADIUS, PLACEMENT_EPSILON),
                SNAP_REACH,
            );
            (values.into_iter().map(unorm16).collect::<Vec<u16>>(), ww)
        })
        .collect::<Vec<_>>();
    let mut out = placed
        .iter()
        .map(|value| unorm16(*value))
        .collect::<Vec<u16>>();
    for (tile, (values, ww)) in tiles.iter().zip(snapped) {
        write_interior(&mut out, width, tile, &values, ww);
    }
    out.into_iter().map(from_unorm16).collect()
}

/// The guided filter of `p` on `guide` (both a `dims` window), kept within
/// `p`'s range `reach` pixels around, steepened where it crosses fast.
fn snap(
    guide: &[[f32; 3]],
    p: &[f32],
    (ww, wh): (usize, usize),
    (radius, epsilon): (u32, f32),
    reach: u32,
) -> Vec<f32> {
    let q = GuideStats::new(guide, ww, wh, radius as usize, epsilon).filter(p);
    let low = erode_weight_map(p, ww, wh, reach as usize);
    let high = dilate_weight_map(p, ww, wh, reach as usize);
    let clamped = (0..ww * wh)
        .map(|n| q[n].clamp(low[n], high[n]))
        .collect::<Vec<f32>>();
    steepen(&clamped, ww, wh)
}

/// Pixels of `allowed` within `steps` 8-connected moves of a `seed` pixel of
/// `allowed`: what `steps` 3x3 dilations confined to `allowed` reach.
fn reach(
    width: usize,
    height: usize,
    steps: usize,
    allowed: impl Fn(usize) -> bool,
    seed: impl Fn(usize) -> bool,
) -> Vec<bool> {
    let mut distance = vec![u32::MAX; width * height];
    let mut queue = VecDeque::new();
    for (n, distance) in distance.iter_mut().enumerate() {
        if allowed(n) && seed(n) {
            *distance = 0;
            queue.push_back(n);
        }
    }
    while let Some(n) = queue.pop_front() {
        let next = distance[n] + 1;
        if next as usize > steps {
            continue;
        }
        let (x, y) = ((n % width) as isize, (n / width) as isize);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                    continue;
                }
                let m = ny as usize * width + nx as usize;
                if distance[m] == u32::MAX && allowed(m) {
                    distance[m] = next;
                    queue.push_back(m);
                }
            }
        }
    }
    distance.into_iter().map(|d| d != u32::MAX).collect()
}

/// The render stage's scale when a canvas is finer than its raster.
pub fn fine_scale(canvas: (u32, u32), raster: (u32, u32)) -> Option<f32> {
    let scale = canvas.0.max(canvas.1) as f32 / raster.0.max(raster.1).max(1) as f32;
    (scale > 1.0).then_some(scale)
}

/// Render pixels the render stage may move an edge at `scale`.
pub fn fine_reach(scale: f32) -> u32 {
    ((FINE_REACH_RASTER_PX * scale).ceil() as u32).clamp(1, FINE_MAX_REACH)
}

/// Canvas pixels a region must be developed with around it for its render
/// stage to be the whole canvas's there: the guide blur, two windows and the
/// slope's neighbour, or the reach.
pub fn fine_halo() -> u32 {
    let blur = crate::filters::gaussian_kernel_for_sigma(FINE_GUIDE_SIGMA).1 as u32;
    (blur + 2 * FINE_RADIUS + 1).max(FINE_MAX_REACH)
}

/// The render stage's edge steepened where it already crosses fast: `q` is a
/// `width` x `height` window.
fn steepen(q: &[f32], width: usize, height: usize) -> Vec<f32> {
    let at = |x: isize, y: isize| {
        q[y.clamp(0, height as isize - 1) as usize * width
            + x.clamp(0, width as isize - 1) as usize]
    };
    (0..width * height)
        .map(|n| {
            let (x, y) = ((n % width) as isize, (n / width) as isize);
            let gx = (at(x + 1, y) - at(x - 1, y)) * 0.5;
            let gy = (at(x, y + 1) - at(x, y - 1)) * 0.5;
            let slope = (gx * gx + gy * gy).sqrt();
            let value = q[n];
            let blend = smoothstep(1.0 / FINE_GENTLE_PX, 1.0 / FINE_STEEP_PX, slope).max(
                smoothstep(FINE_TAIL_LOW, FINE_TAIL_HIGH, (value - 0.5).abs()),
            );
            value + blend * (smoothstep(FINE_SHARPEN_LOW, FINE_SHARPEN_HIGH, value) - value)
        })
        .collect()
}

/// The guide value of one scene-linear channel (NaN takes the floor).
pub fn guide_log(value: f32) -> f32 {
    value.max(LOG_FLOOR).log2()
}

/// `p`, `raster` resampled to `frame`, snapped to the frame's edges where the
/// frame is finer than the raster (`scale`), then given the colour edge for
/// [`EdgeStage::Colour`], as unorm16.
pub fn fine(
    frame: &LinearImage,
    p: &[f32],
    raster: RasterRef<'_>,
    scale: Option<f32>,
    stage: EdgeStage,
) -> Vec<u16> {
    let (width, height) = (frame.width, frame.height);
    let out = p.iter().map(|value| unorm16(*value)).collect::<Vec<u16>>();
    if width == 0 || height == 0 || p.len() != width as usize * height as usize {
        return out;
    }
    let out = match scale {
        Some(scale) => snap_frame(frame, p, raster, scale, out),
        None => out,
    };
    if stage == EdgeStage::Snap {
        return out;
    }
    let band = ColourBand::new((width, height));
    let tiles = colour_tiles(raster, (width, height), (0, 0), (width, height), band);
    colour(frame, &out, band, &tiles)
}

/// The render stage's snap of `p` on `frame` into `out`, the unorm16 `p`.
fn snap_frame(
    frame: &LinearImage,
    p: &[f32],
    raster: RasterRef<'_>,
    scale: f32,
    mut out: Vec<u16>,
) -> Vec<u16> {
    let (width, height) = (frame.width, frame.height);
    let reach = fine_reach(scale);
    let tiles = tiles((width, height), fine_halo(), reach, |rect| {
        raster_spread(raster, (width, height), (0, 0), rect)
    });
    let developed = tiles
        .par_iter()
        .map(|tile| {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let (ww, wh) = ((wx1 - wx0) as usize, (wy1 - wy0) as usize);
            let pixels = window_of(&frame.pixels, width, tile.window);
            let channels: [Vec<f32>; 3] = std::array::from_fn(|c| {
                crate::filters::gaussian_blur(
                    &pixels
                        .iter()
                        .map(|pixel| guide_log(pixel[c]))
                        .collect::<Vec<_>>(),
                    ww,
                    wh,
                    FINE_GUIDE_SIGMA,
                )
            });
            let image = (0..ww * wh)
                .map(|n| [channels[0][n], channels[1][n], channels[2][n]])
                .collect::<Vec<_>>();
            let values = snap(
                &image,
                &window_of(p, width, tile.window),
                (ww, wh),
                (FINE_RADIUS, FINE_EPSILON),
                reach,
            )
            .into_iter()
            .map(unorm16)
            .collect::<Vec<u16>>();
            (values, ww)
        })
        .collect::<Vec<_>>();
    for (tile, (values, ww)) in tiles.iter().zip(developed) {
        write_interior(&mut out, width, tile, &values, ww);
    }
    out
}

/// The colour edge of `plane`, a unorm16 selection on `frame`, on `tiles`.
pub fn colour(
    frame: &LinearImage,
    plane: &[u16],
    band: ColourBand,
    tiles: &[FineTile],
) -> Vec<u16> {
    let width = frame.width;
    let developed = tiles
        .par_iter()
        .map(|tile| {
            let [wx0, wy0, wx1, wy1] = tile.window;
            let (ww, wh) = ((wx1 - wx0) as usize, (wy1 - wy0) as usize);
            let guide = window_of(&frame.pixels, width, tile.window)
                .into_iter()
                .map(crate::color::srgb_encode_rgb)
                .collect::<Vec<_>>();
            let selection = window_of(plane, width, tile.window)
                .into_iter()
                .map(from_unorm16)
                .collect::<Vec<_>>();
            let contour = contour_distance(&selection, ww, wh, band.reach());
            let sums = colour_sums(&guide, &selection, &contour, (ww, wh), band);
            let [x0, y0, x1, y1] = tile.interior.map(|v| v as usize);
            let (wx0, wy0) = (wx0 as usize, wy0 as usize);
            let values = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (y - wy0) * ww + x - wx0))
                .map(|n| {
                    unorm16(colour_weight(
                        guide[n],
                        selection[n],
                        contour[n],
                        std::array::from_fn(|k| sums[k][n]),
                        band,
                    ))
                })
                .collect::<Vec<u16>>();
            (values, x1 - x0)
        })
        .collect::<Vec<_>>();
    let mut out = plane.to_vec();
    for (tile, (values, iw)) in tiles.iter().zip(developed) {
        let [x0, y0, x1, y1] = tile.interior.map(|v| v as usize);
        for (y, row) in (y0..y1).zip(values.chunks(iw)) {
            let at = y * width as usize;
            out[at + x0..at + x1].copy_from_slice(row);
        }
    }
    out
}

/// Each pixel's distance to the nearest pixel on the other side of the 0.5
/// contour of `selection` (`width` x `height`), exact up to `reach`, `reach +
/// 1` past it. Pixels off the window are on neither side.
fn contour_distance(selection: &[f32], width: usize, height: usize, reach: u32) -> Vec<f32> {
    let far = (reach + 1) as f32;
    let side = |n: usize| selection[n] >= 0.5;
    // Per column, the nearest pixel of each side, inside first.
    let column = (0..width * height)
        .map(|n| {
            let (x, y) = (n % width, n / width);
            let nearest = |inside: bool| {
                if side(n) == inside {
                    return 0.0;
                }
                (1..=reach as usize)
                    .find(|&d| {
                        (y >= d && side((y - d) * width + x) == inside)
                            || (y + d < height && side((y + d) * width + x) == inside)
                    })
                    .map_or(far, |d| d as f32)
            };
            [nearest(true), nearest(false)]
        })
        .collect::<Vec<_>>();
    (0..width * height)
        .map(|n| {
            let (x, y) = (n % width, n / width);
            let other = usize::from(side(n));
            let r = reach as isize;
            let mut best = far * far;
            for dx in -r..=r {
                let sx = x as isize + dx;
                if sx < 0 || sx >= width as isize {
                    continue;
                }
                let g = column[y * width + sx as usize][other];
                best = best.min((dx * dx) as f32 + g * g);
            }
            best.sqrt()
        })
        .collect()
}

/// The colour edge's window sums: sure-inside count, sure-outside count, the
/// inside's then the outside's colour sums, the inside's then the outside's
/// squared-norm sums, each zero past the window.
fn colour_sums(
    guide: &[[f32; 3]],
    selection: &[f32],
    contour: &[f32],
    (width, height): (usize, usize),
    band: ColourBand,
) -> Vec<Vec<f32>> {
    let edge = band.band as f32;
    let terms = (0..width * height)
        .map(|n| {
            let sure = contour[n] > edge;
            let inside = f32::from(u8::from(sure && selection[n] >= 0.5));
            let outside = f32::from(u8::from(sure && selection[n] < 0.5));
            let [r, g, b] = guide[n];
            let norm = r * r + g * g + b * b;
            [
                inside,
                outside,
                r * inside,
                g * inside,
                b * inside,
                r * outside,
                g * outside,
                b * outside,
                norm * inside,
                norm * outside,
            ]
        })
        .collect::<Vec<[f32; COLOUR_SUMS as usize]>>();
    let radius = band.window() as usize;
    (0..COLOUR_SUMS as usize)
        .into_par_iter()
        .map(|k| {
            let plane = terms.iter().map(|term| term[k]).collect::<Vec<_>>();
            let rows = running_rows(&plane, width, radius);
            let columns = running_rows(&transpose(&rows, width, height), height, radius);
            transpose(&columns, height, width)
        })
        .collect()
}

/// Window sums along each row `width` long, zero past its ends, as a running
/// sum in f32 (the device's order).
fn running_rows(source: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0; source.len()];
    for (row_out, row) in out.chunks_mut(width).zip(source.chunks(width)) {
        let mut sum = 0.0_f32;
        for value in &row[..(radius + 1).min(width)] {
            sum += *value;
        }
        for x in 0..width {
            row_out[x] = sum;
            if x + radius + 1 < width {
                sum += row[x + radius + 1];
            }
            if x >= radius {
                sum -= row[x - radius];
            }
        }
    }
    out
}

/// One pixel's colour edge: `guide` its display-encoded colour, `selection`
/// its weight, `contour` its distance to the other side, `sums` the window
/// sums of [`colour_sums`] around it.
pub fn colour_weight(
    guide: [f32; 3],
    selection: f32,
    contour: f32,
    sums: [f32; COLOUR_SUMS as usize],
    band: ColourBand,
) -> f32 {
    let edge = band.band as f32;
    let (inside, outside) = (sums[0], sums[1]);
    if contour > edge || inside <= 0.0 || outside <= 0.0 {
        return selection;
    }
    let f = [sums[2] / inside, sums[3] / inside, sums[4] / inside];
    let b = [sums[5] / outside, sums[6] / outside, sums[7] / outside];
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let variance = 0.5 * (sums[8] / inside - dot(f, f) + sums[9] / outside - dot(b, b));
    let fb = [f[0] - b[0], f[1] - b[1], f[2] - b[2]];
    let ib = [guide[0] - b[0], guide[1] - b[1], guide[2] - b[2]];
    let separation = dot(fb, fb);
    let alpha = (dot(ib, fb) / (separation + COLOUR_SEPARATION_GUARD)).clamp(0.0, 1.0);
    let snr = separation.sqrt() / (variance.max(0.0).sqrt() + COLOUR_NOISE_FLOOR);
    // The band's sides are `edge + 1` from the contour: the distance to them.
    let confidence = smoothstep(COLOUR_SNR_LOW, COLOUR_SNR_HIGH, snr)
        * smoothstep(0.0, band.seam(), edge + 1.0 - contour);
    confidence * alpha + (1.0 - confidence) * selection
}

/// What a render-stage result is for: the raster's content and size, the
/// canvas it was refined on, the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FineKey {
    pub content_id: String,
    pub raster: (u32, u32),
    pub canvas: (u32, u32),
    pub stage: EdgeStage,
}

struct FineEntry {
    key: FineKey,
    plane: Arc<Vec<u16>>,
    last_used: u64,
}

struct FineCache {
    entries: Vec<FineEntry>,
    clock: u64,
}

static FINE_CACHE: Mutex<FineCache> = Mutex::new(FineCache {
    entries: Vec::new(),
    clock: 0,
});

/// [`fine`], refined once per key: a render keeps the edge the first render
/// of that raster on that canvas found, so the sliders never run it again.
pub fn fine_cached(
    key: Option<FineKey>,
    frame: &LinearImage,
    p: &[f32],
    raster: RasterRef<'_>,
    scale: Option<f32>,
    stage: EdgeStage,
) -> Arc<Vec<u16>> {
    let Some(key) = key else {
        return Arc::new(fine(frame, p, raster, scale, stage));
    };
    {
        let mut cache = FINE_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        cache.clock += 1;
        let clock = cache.clock;
        if let Some(entry) = cache.entries.iter_mut().find(|entry| entry.key == key) {
            entry.last_used = clock;
            return entry.plane.clone();
        }
    }
    let started = std::time::Instant::now();
    let plane = Arc::new(fine(frame, p, raster, scale, stage));
    redlnx_common::trace_event!(
        "semantic_mask_edge_snapped",
        "width={} height={} stage={:?} elapsed_ms={}",
        frame.width,
        frame.height,
        stage,
        started.elapsed().as_millis() as u64
    );
    let bytes = plane.len() * std::mem::size_of::<u16>();
    if bytes > FINE_CACHE_CAP_BYTES {
        return plane;
    }
    let mut cache = FINE_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let held = |cache: &FineCache| {
        cache
            .entries
            .iter()
            .map(|entry| entry.plane.len() * std::mem::size_of::<u16>())
            .sum::<usize>()
    };
    while held(&cache) + bytes > FINE_CACHE_CAP_BYTES {
        let Some(oldest) = (0..cache.entries.len()).min_by_key(|&i| cache.entries[i].last_used)
        else {
            break;
        };
        cache.entries.swap_remove(oldest);
    }
    cache.clock += 1;
    let last_used = cache.clock;
    cache.entries.retain(|entry| entry.key != key);
    cache.entries.push(FineEntry {
        key,
        plane: plane.clone(),
        last_used,
    });
    plane
}

/// Mean over a `(2r+1)²` window, the edge pixel replicated past the border,
/// as two running-sum passes.
fn box_mean(source: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    let rows = box_rows(source, width, radius);
    let transposed = transpose(&rows, width, height);
    let columns = box_rows(&transposed, height, radius);
    transpose(&columns, height, width)
}

fn box_rows(source: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0; source.len()];
    let span = (2 * radius + 1) as f64;
    for (row_out, row) in out.chunks_mut(width).zip(source.chunks(width)) {
        let at = |x: isize| f64::from(row[x.clamp(0, width as isize - 1) as usize]);
        let r = radius as isize;
        let mut sum: f64 = (-r..=r).map(at).sum();
        for x in 0..width as isize {
            row_out[x as usize] = (sum / span) as f32;
            sum += at(x + r + 1) - at(x - r);
        }
    }
    out
}

fn transpose(source: &[f32], width: usize, height: usize) -> Vec<f32> {
    let mut out = vec![0.0; source.len()];
    for (x, column) in out.chunks_mut(height).enumerate() {
        for (y, value) in column.iter_mut().enumerate() {
            *value = source[y * width + x];
        }
    }
    out
}
