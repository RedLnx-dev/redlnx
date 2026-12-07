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

//! The subject's uncertain band and the sky's edge matted by ViTMatte, one
//! 512 px tile at a time: the subject's trimap is its solid part eroded and
//! dilated by a radius of 0.005 of the long side (measured on the matting
//! bench), and only a tile that holds unknown pixels reaches the model.

use crate::mask_distance::squared_distance_to_background;
use redlnx_ml::{VITMATTE_TILE, VitMatteRefiner};

/// The band's half width as a share of the long side.
const BAND_RADIUS: f32 = 0.005;
/// Tile overlap, blended linearly.
const OVERLAP: usize = 64;
/// A tile of the image-matting graph recognized the subject unless its
/// matte is under `RECOGNIZED_MISS` over more than half the band's pixels
/// the subject holds at `RECOGNIZED_WHOLE` or more (at least
/// `RECOGNIZED_MIN_PIXELS` of them): BiRefNet HR-matting sees no subject in
/// a tree, a ridge or leaves (alpha 0 on whole tiles).
const RECOGNIZED_WHOLE: f32 = 0.9;
const RECOGNIZED_MISS: f32 = 0.2;
const RECOGNIZED_MIN_PIXELS: usize = 256;

/// The matted subject and the tiles it took; `None` for a frame smaller than
/// one tile. `between_tiles` false stops the pass.
pub(crate) fn matte_band(
    refiner: &VitMatteRefiner,
    rgb: &[u8],
    width: usize,
    height: usize,
    subject: &[f32],
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<(Vec<f32>, usize)>, String> {
    if width < VITMATTE_TILE || height < VITMATTE_TILE || subject.len() != width * height {
        return Ok(None);
    }
    let radius = (BAND_RADIUS * width.max(height) as f32).round().max(1.0);
    let solid: Vec<bool> = subject.iter().map(|weight| *weight >= 0.5).collect();
    let inside = squared_distance_to_background(&solid, width, height);
    let open: Vec<bool> = solid.iter().map(|solid| !solid).collect();
    let outside = squared_distance_to_background(&open, width, height);
    let trimap: Vec<f32> = (0..width * height)
        .map(|index| {
            let distance = if solid[index] {
                inside[index]
            } else {
                outside[index]
            };
            match (distance <= radius * radius, solid[index]) {
                (true, _) => 0.5,
                (false, true) => 1.0,
                (false, false) => 0.0,
            }
        })
        .collect();
    matte_trimap(refiner, rgb, width, height, &trimap, between_tiles).map(Some)
}

/// How near the vegetation, as a share of the long side, the sky is left to
/// the render's leaves band (`REACH` in `sky_colour.rs`).
const LEAVES_REACH: f32 = 0.05;

/// The sky with its edge band matted by ViTMatte away from the leaves:
/// within a square window of half side 0.005 of the long side a pixel that
/// sees both solid sky (0.5 and up) and not is on the band, and the band
/// within [`LEAVES_REACH`] of `vegetation` (0.5 and up) is left out. The
/// band is unknown to the matte, the solid sky 1, the rest 0; every pixel
/// off the band keeps `sky`, so the render's colour and leaves bands read
/// the landscape model's planes there. Crowns are not matted: on bare
/// branches and firs the matte came out inverted and replaced the leaves
/// band. The windows are clipped at the frame. `None` for a frame smaller
/// than one tile.
pub(crate) fn matte_sky_edge(
    refiner: &VitMatteRefiner,
    rgb: &[u8],
    width: usize,
    height: usize,
    sky: &[f32],
    vegetation: Option<&[f32]>,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<(Vec<f32>, usize)>, String> {
    if width < VITMATTE_TILE || height < VITMATTE_TILE || sky.len() != width * height {
        return Ok(None);
    }
    let vegetation = vegetation.filter(|plane| plane.len() == width * height);
    let long = width.max(height) as f32;
    let solid: Vec<bool> = sky.iter().map(|weight| *weight >= 0.5).collect();
    let band = (BAND_RADIUS * long).round().max(1.0) as usize;
    let near_band = box_counts(&solid, width, height, band);
    let near_leaves = vegetation.map(|plane| {
        let leaves: Vec<bool> = plane.iter().map(|weight| *weight >= 0.5).collect();
        box_counts(
            &leaves,
            width,
            height,
            (LEAVES_REACH * long).round() as usize,
        )
    });
    // Each window's own size, clipped at the frame like the counts; against
    // the full square, pixels within `band` of the frame's edge would read as
    // half sky.
    let area = box_counts(&vec![true; width * height], width, height, band);
    let unknown: Vec<bool> = (0..width * height)
        .map(|index| {
            near_band[index] > 0
                && near_band[index] < area[index]
                && near_leaves.as_ref().is_none_or(|near| near[index] == 0)
        })
        .collect();
    let trimap: Vec<f32> = (0..width * height)
        .map(|index| match (unknown[index], solid[index]) {
            (true, _) => 0.5,
            (false, true) => 1.0,
            (false, false) => 0.0,
        })
        .collect();
    let (mut matted, tiles) = matte_trimap(refiner, rgb, width, height, &trimap, between_tiles)?;
    for ((weight, unknown), sky) in matted.iter_mut().zip(&unknown).zip(sky) {
        if !unknown {
            *weight = *sky;
        }
    }
    Ok(Some((matted, tiles)))
}

/// The pixels of `set` in each pixel's square window of half side `radius`,
/// clipped at the frame, from a summed-area table.
fn box_counts(set: &[bool], width: usize, height: usize, radius: usize) -> Vec<u32> {
    let mut table = vec![0_u32; (width + 1) * (height + 1)];
    for y in 0..height {
        let mut row = 0;
        for x in 0..width {
            row += u32::from(set[y * width + x]);
            table[(y + 1) * (width + 1) + x + 1] = table[y * (width + 1) + x + 1] + row;
        }
    }
    let mut counts = vec![0_u32; width * height];
    for y in 0..height {
        let (y0, y1) = (y.saturating_sub(radius), (y + radius + 1).min(height));
        for x in 0..width {
            let (x0, x1) = (x.saturating_sub(radius), (x + radius + 1).min(width));
            counts[y * width + x] = table[y1 * (width + 1) + x1] + table[y0 * (width + 1) + x0]
                - table[y0 * (width + 1) + x1]
                - table[y1 * (width + 1) + x0];
        }
    }
    counts
}

/// `trimap` (0, 0.5 unknown, 1) matted by ViTMatte on the [`VITMATTE_TILE`]
/// tiles that hold unknown pixels, overlapping by [`OVERLAP`] and blended
/// linearly; the known pixels keep the trimap. The frame is at least one tile
/// on each side. Returns the matte and the tiles it took.
fn matte_trimap(
    refiner: &VitMatteRefiner,
    rgb: &[u8],
    width: usize,
    height: usize,
    trimap: &[f32],
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<(Vec<f32>, usize), String> {
    let starts = |size: usize| {
        let mut starts: Vec<usize> = (0..size)
            .step_by(VITMATTE_TILE - OVERLAP)
            .map(|start| start.min(size - VITMATTE_TILE))
            .collect();
        starts.dedup();
        starts
    };
    let ramp =
        |index: usize| ((index + 1).min(VITMATTE_TILE - index) as f32 / OVERLAP as f32).min(1.0);
    let mut accumulated = vec![0.0_f32; width * height];
    let mut weight = vec![0.0_f32; width * height];
    let mut tile_rgb = vec![0_u8; VITMATTE_TILE * VITMATTE_TILE * 3];
    let mut tile_trimap = vec![0.0_f32; VITMATTE_TILE * VITMATTE_TILE];
    let mut tiles = 0;
    for y0 in starts(height) {
        for x0 in starts(width) {
            let rows = y0..y0 + VITMATTE_TILE;
            if !rows
                .clone()
                .any(|y| trimap[y * width + x0..y * width + x0 + VITMATTE_TILE].contains(&0.5))
            {
                continue;
            }
            if !between_tiles() {
                return Err(crate::mask_producer::SUBJECT_PRODUCER_CANCELLED.to_string());
            }
            for (row, y) in rows.clone().enumerate() {
                let source = y * width + x0;
                tile_rgb[row * VITMATTE_TILE * 3..(row + 1) * VITMATTE_TILE * 3]
                    .copy_from_slice(&rgb[source * 3..(source + VITMATTE_TILE) * 3]);
                tile_trimap[row * VITMATTE_TILE..(row + 1) * VITMATTE_TILE]
                    .copy_from_slice(&trimap[source..source + VITMATTE_TILE]);
            }
            let alpha = refiner
                .predict_tile(&tile_rgb, &tile_trimap)
                .map_err(|error| format!("ViTMatte inference failed: {error}"))?;
            for (row, y) in rows.enumerate() {
                for column in 0..VITMATTE_TILE {
                    let k = ramp(row).min(ramp(column));
                    let index = y * width + x0 + column;
                    accumulated[index] += alpha[row * VITMATTE_TILE + column] * k;
                    weight[index] += k;
                }
            }
            tiles += 1;
        }
    }
    let matted = trimap
        .iter()
        .zip(accumulated.iter().zip(&weight))
        .map(|(&trimap, (&sum, &weight))| {
            if trimap == 0.5 && weight > 0.0 {
                sum / weight
            } else {
                trimap
            }
        })
        .collect();
    Ok((matted, tiles))
}

/// The subject's band matted at the photo's own size by an image-matting
/// graph that takes `tile` px squares (BiRefNet HR-matting at 1024): tiles at
/// 1:1 over the band within `BAND_RADIUS` of the long side of the subject's
/// 0.5 contour, a `tile / 8` overlap blended linearly. The subject stands
/// inside and outside the band and eases into the tiles' over its outer half.
/// A tile whose matte calls background most of the band the subject holds
/// whole did not recognize the subject (e.g. a tree) and is left out, the
/// subject standing there. `predict` maps a tile's RGB8 to its weights;
/// `None` for a frame smaller than one tile.
pub(crate) fn matte_band_tiles(
    predict: &mut TilePredict<'_>,
    rgb: &[u8],
    (width, height): (usize, usize),
    subject: &[f32],
    tile: usize,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<BandMatte>, String> {
    if width < tile || height < tile || subject.len() != width * height {
        return Ok(None);
    }
    let overlap = tile / 8;
    let radius = (BAND_RADIUS * width.max(height) as f32).round().max(2.0);
    let solid: Vec<bool> = subject.iter().map(|weight| *weight >= 0.5).collect();
    let inside = squared_distance_to_background(&solid, width, height);
    let open: Vec<bool> = solid.iter().map(|solid| !solid).collect();
    let outside = squared_distance_to_background(&open, width, height);
    // 1 within half the radius of the contour, 0 past the radius.
    let blend: Vec<f32> = (0..width * height)
        .map(|index| {
            let squared = if solid[index] {
                inside[index]
            } else {
                outside[index]
            };
            ((radius - squared.sqrt()) / (radius * 0.5)).clamp(0.0, 1.0)
        })
        .collect();
    let starts = |size: usize| {
        let mut starts: Vec<usize> = (0..size)
            .step_by(tile - overlap)
            .map(|start| start.min(size - tile))
            .collect();
        starts.dedup();
        starts
    };
    let ramp = |index: usize| ((index + 1).min(tile - index) as f32 / overlap as f32).min(1.0);
    let mut accumulated = vec![0.0_f32; width * height];
    let mut weight = vec![0.0_f32; width * height];
    let mut tile_rgb = vec![0_u8; tile * tile * 3];
    let mut tiles = 0;
    let mut unrecognized = 0;
    for y0 in starts(height) {
        for x0 in starts(width) {
            let rows = y0..y0 + tile;
            if !rows.clone().any(|y| {
                blend[y * width + x0..y * width + x0 + tile]
                    .iter()
                    .any(|b| *b > 0.0)
            }) {
                continue;
            }
            if !between_tiles() {
                return Err(crate::mask_producer::SUBJECT_PRODUCER_CANCELLED.to_string());
            }
            for (row, y) in rows.clone().enumerate() {
                let source = y * width + x0;
                tile_rgb[row * tile * 3..(row + 1) * tile * 3]
                    .copy_from_slice(&rgb[source * 3..(source + tile) * 3]);
            }
            let alpha = predict(&tile_rgb, tile as u32)?;
            if alpha.len() != tile * tile {
                return Err(format!(
                    "matting tile size {} != {}",
                    alpha.len(),
                    tile * tile
                ));
            }
            tiles += 1;
            // Over the band where the subject is whole, the share the matte
            // calls background.
            let (mut whole, mut missed) = (0_usize, 0_usize);
            for (row, y) in rows.clone().enumerate() {
                for column in 0..tile {
                    let index = y * width + x0 + column;
                    if blend[index] > 0.0 && subject[index] >= RECOGNIZED_WHOLE {
                        whole += 1;
                        missed += usize::from(alpha[row * tile + column] < RECOGNIZED_MISS);
                    }
                }
            }
            if whole >= RECOGNIZED_MIN_PIXELS && missed * 2 > whole {
                unrecognized += 1;
                continue;
            }
            for (row, y) in rows.enumerate() {
                for column in 0..tile {
                    let k = ramp(row).min(ramp(column));
                    let index = y * width + x0 + column;
                    accumulated[index] += alpha[row * tile + column] * k;
                    weight[index] += k;
                }
            }
        }
    }
    let matted = (0..width * height)
        .map(|index| {
            if weight[index] > 0.0 {
                let b = blend[index];
                b * accumulated[index] / weight[index] + (1.0 - b) * subject[index]
            } else {
                subject[index]
            }
        })
        .collect();
    let recognized = (0..width * height)
        .map(|index| {
            if weight[index] > 0.0 {
                accumulated[index] / weight[index]
            } else {
                0.0
            }
        })
        .collect();
    Ok(Some(BandMatte {
        matted,
        recognized,
        tiles,
        unrecognized,
    }))
}

/// A tile's RGB8 and side to the matting graph's weights.
pub(crate) type TilePredict<'a> = dyn FnMut(&[u8], u32) -> Result<Vec<f32>, String> + 'a;

/// [`matte_band_tiles`]' result.
pub(crate) struct BandMatte {
    /// The subject with its band matted.
    pub matted: Vec<f32>,
    /// The matte of the tiles that recognized the subject alone, 0 elsewhere.
    pub recognized: Vec<f32>,
    /// Tiles run, and of them left out.
    pub tiles: usize,
    pub unrecognized: usize,
}
