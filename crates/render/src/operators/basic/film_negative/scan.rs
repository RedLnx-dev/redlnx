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
// What a frame says about the film in it, read on a coarse grid.
//
// The neutral highlight read on one set of cells and the flat groups of the
// film border adapt NegPy (`negpy_core/src/bounds.rs`,
// `negpy_core/src/analysis.rs`, https://github.com/marcinz606/NegPy, GPL-3.0).
// The exponents a neutral falls back to are RawTherapee's Film Negative
// (`rtengine/filmnegativeproc.cc`, copyright 2019 Alberto Romei,
// GPL-3.0-or-later).

use rayon::prelude::*;
use redlnx_common::{FilmNegativeSettings, FilmNegativeStock};
use serde::Serialize;

use super::super::dehaze::quantile_inplace;
use super::{GREY, LUMA, WHITE};
use crate::pipeline::LinearImage;

/// Cells of the measuring grid on the long side of the frame.
const GRID_CELLS: usize = 256;
/// Samples of a cell on each side: their median drops dust and speculars.
const CELL_SAMPLES: usize = 4;
/// Least cells a reading rests on.
const MIN_CELLS: usize = 32;
/// Without a film border to bound it, the picture is read inside a margin of a
/// sixth of the frame on each side.
const MARGIN: usize = 6;
/// Largest spread over mean of a cell of clear film.
const FLAT: f32 = 0.03;
/// Step of light that parts the clear film from the bare light behind it.
const LIGHT_STEP: f32 = 1.1;
/// Light over the clear film's past which no film stands before it.
const BARE_LIGHT: f32 = 1.12;
/// Density of the deepest shadow above the clear film where no border shows it.
const SHADOW_DENSITY: f32 = 0.03;
/// Least density range of a picture.
const MIN_RANGE: f32 = 0.1;
/// Density range a picture on paper reaches and a negative seldom does.
const FLATTEST_PAPER: f32 = 1.4;
/// Light the white of paper or of a screen reaches in a scan. Clear film
/// absorbs more.
const PAPER_WHITE: f32 = 0.55;
/// Longest density range of a film scan. A finished picture holds digital black
/// and goes far past it.
const LONGEST_FILM: f32 = 3.5;
/// Exponent of the green channel, the inverse of the film's own contrast: the
/// positive is scene light, and the tone mapping prints it.
const EXPONENT: f32 = 1.5;
/// Longest print, in decades, before the exponent gives way: a longer density
/// range is a file whose gamma was read wrong, not a film.
const LONGEST_PRINT: f32 = 1.65;
/// Density of each channel over green's on a neutral, where none is found.
const NEUTRAL_DENSITY: [f32; 3] = [1.0 / 1.36, 1.0, 1.0 / 0.86];
/// Long over short side of the film formats: 6x6, 6x7 and 4x5 inch, 6x4.5 and
/// half frame, 24x36 and 6x9, panoramic.
const FORMATS: [f32; 5] = [1.0, 1.25, 1.35, 1.5, 2.7];
/// Steepest turn of the film searched, in degrees.
const MAX_TURN: f32 = 5.0;
/// Cells the crop stays inside the edges it finds: the film gate's edge is soft
/// and seldom straight.
const EDGE_CELLS: f32 = 3.0;
/// How far the levels' scale reaches past the densest film, and its bounds.
const SCOPE_ROOM: f32 = 1.35;
const SCOPE_ENDS: (f32, f32) = (0.6, 4.0);
const SCOPE_BINS: usize = 128;

/// The picture inside the film border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilmFrame {
    /// The sides, as fractions of the uncropped frame, before the rectangle is
    /// turned by `angle` about its own centre.
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Clockwise turn of the picture on the frame, in degrees.
    pub angle: f32,
}

/// What a levels tool draws: how much of the picture lies at each density.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmNegativeScope {
    /// The colour at density zero, read on the frame alone.
    pub origin: [f32; 3],
    /// Densities the histogram spans.
    pub low: f32,
    pub high: f32,
    /// Share of the picture in each bin, per channel; of silver film the one
    /// layer, three times.
    pub bins: [Vec<f32>; 3],
}

/// The settings that print `image`, the uncropped frame the inversion runs on.
/// `None` when it holds no picture: bare light, an opaque holder, unexposed film.
pub fn measure(
    image: &LinearImage,
    current: &FilmNegativeSettings,
) -> Option<FilmNegativeSettings> {
    measure_film(&[FilmReading::new(image)], current).map(|mut levels| levels.remove(0))
}

/// The settings that print each frame of one film. The base and the neutral are the
/// film's; white and grey the frame's, or the usual ones if it has too little range.
pub fn measure_film(
    frames: &[FilmReading],
    current: &FilmNegativeSettings,
) -> Option<Vec<FilmNegativeSettings>> {
    let [base, neutral] = film(frames, current.stock);
    let levels = |[shadow, middle, highlight]: [f32; 3]| {
        // Mid grey sits at a fixed place of the range and follows the picture's own
        // middle by a fifth, so a dark or a bright scene stays one.
        let grey = shadow + 0.48 * (highlight - shadow) + 0.2 * (middle - shadow);
        let read = highlight - shadow >= MIN_RANGE && grey > 0.0;
        let power = EXPONENT.min(LONGEST_PRINT / (highlight - shadow));
        let white = (1.0 + (10.0_f32.powf(power * grey) - 1.0) * WHITE / GREY).log10() / power;
        read.then_some(FilmNegativeSettings {
            base,
            white: neutral.map(|share| share * white),
            grey: grey / white,
            ..*current
        })
    };
    let ends = |frame: &FilmReading| {
        let densities = densities(&frame.picture, base, current.stock);
        [0.01, 0.5, 0.99].map(|q| quantiles(&densities, q)[1])
    };
    let ends: Vec<_> = frames.iter().map(ends).collect();
    let mut read = ends.clone();
    read.retain(|ends| levels(*ends).is_some());
    let usual = levels(quantiles(&read, 0.5))?;
    let own = |ends| levels(ends).unwrap_or(usual);
    Some(ends.into_iter().map(own).collect())
}

/// The picture inside the film border, clear of its soft edges. `None` when no
/// border shows. A side bounded by clear film alone could be a black part of the
/// scene, so it counts only when it completes a film format or cuts a sliver.
pub fn frame(image: &LinearImage) -> Option<FilmFrame> {
    let grid = Grid::read(image);
    grid.frame(&grid.border()?).map(|(frame, ..)| frame)
}

/// The densities of the picture on a scale that stays put while the settings
/// move.
pub fn scope(image: &LinearImage, settings: &FilmNegativeSettings) -> FilmNegativeScope {
    let frame = [FilmReading::new(image)];
    let [origin, _] = film(&frame, settings.stock);
    let densities = densities(&frame[0].picture, origin, settings.stock);
    // The picture fills most of the scale, with room to move its ends out.
    let densest = quantiles(&densities, 0.999).into_iter().fold(0.0, f32::max);
    let high = (SCOPE_ROOM * densest).clamp(SCOPE_ENDS.0, SCOPE_ENDS.1);
    let low = -0.1 * high;
    let mut bins: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; SCOPE_BINS]);
    for density in &densities {
        for c in 0..3 {
            let at = (density[c] - low) / (high - low) * SCOPE_BINS as f32;
            if (0.0..SCOPE_BINS as f32).contains(&at) {
                bins[c][at as usize] += 1.0 / densities.len() as f32;
            }
        }
    }
    FilmNegativeScope {
        origin,
        low,
        high,
        bins,
    }
}

/// The film a scan shows, `None` for a scan of anything else. An orange mask
/// needs one sign of film: the edge of an opaque holder, or clear film around a
/// picture as flat as a negative. Without it, silver film or a mask the scanner
/// balanced away, the holder has to show and the clear film to be darker than
/// paper; layers that part are then a colour film only in a strip.
pub fn detect(image: &LinearImage) -> Option<FilmNegativeStock> {
    let grid = Grid::read(image);
    let border = grid.border()?;
    let base = border
        .clear
        .unwrap_or_else(|| deepest_shadow(&border.picture));
    let densities = densities(&border.picture, base, FilmNegativeStock::Color);
    let [shadow, highlight] = [0.01, 0.99].map(|q| quantiles(&densities, q)[1]);
    let range = highlight - shadow;
    let holder = grid.holder();
    let flat = border.clear.is_some() && range < FLATTEST_PAPER;
    if !(MIN_RANGE..LONGEST_FILM).contains(&range) || !(holder || flat) {
        return None;
    }
    if (1.35..3.2).contains(&(base[0] / base[1])) && (0.2..0.75).contains(&(base[2] / base[1])) {
        return Some(FilmNegativeStock::Color);
    }
    // Paper shows its white, and a border closed on four sides is a print's
    // unless it is a strip's.
    let mut light: Vec<f32> = grid.cells.iter().map(|(colour, _)| colour[1]).collect();
    let (sides, strip) = grid
        .frame(&border)
        .map_or((0, false), |(_, sides, strip)| (sides, strip));
    if !holder || quantile_inplace(&mut light, 0.995) > PAPER_WHITE || sides == 4 && !strip {
        return None;
    }
    let count = densities.len() as f32;
    let one_layer = [0, 2].into_iter().all(|c| {
        let gaps = densities.iter().map(|d| d[c] - d[1]);
        let mean = gaps.clone().sum::<f32>() / count;
        let variance = gaps.map(|gap| (gap - mean).powi(2)).sum::<f32>() / count;
        variance.sqrt() < 0.025 * range
    });
    if one_layer {
        return Some(FilmNegativeStock::BlackAndWhite);
    }
    (strip && flat).then_some(FilmNegativeStock::Color)
}

/// What one frame shows of its film. The frame itself can go.
pub struct FilmReading {
    /// Colour of the clear film, when a border shows it.
    clear: Option<[f32; 3]>,
    /// Cells of the picture.
    picture: Vec<[f32; 3]>,
}

impl FilmReading {
    pub fn new(image: &LinearImage) -> Self {
        let grid = Grid::read(image);
        let nothing = (Some([1.0; 3]), Vec::new());
        let (clear, mut picture) = grid.border().map_or(nothing, |border| {
            let picture = match grid.frame(&border) {
                // One side bounds nothing: the holder can still show on the others.
                Some((frame, 2.., _)) => grid.within(&frame),
                _ => border.picture,
            };
            (border.clear, picture)
        });
        // Past a side the scan cuts, the light beside the film shows.
        picture.retain(|px| clear.is_none_or(|clear| !bare(px, clear)));
        Self { clear, picture }
    }
}

/// The clear film's colour, or the pictures' thinnest film a step clearer, and the
/// density of each channel over green's on a neutral.
fn film(frames: &[FilmReading], stock: FilmNegativeStock) -> [[f32; 3]; 2] {
    let clear: Vec<_> = frames.iter().filter_map(|f| f.clear).collect();
    let mut base = quantiles(&clear, 0.5);
    if clear.is_empty() {
        let cells: Vec<_> = frames.iter().flat_map(|f| f.picture.clone()).collect();
        base = deepest_shadow(&cells);
    }
    let above = frames.iter().map(|f| densities(&f.picture, base, stock));
    let neutral = match stock {
        FilmNegativeStock::BlackAndWhite => [1.0; 3],
        FilmNegativeStock::Color => neutral_highlight(above.filter_map(neutral_cells).collect()),
    };
    if clear.is_empty() {
        base = std::array::from_fn(|c| base[c] * 10.0_f32.powf(SHADOW_DENSITY * neutral[c]));
    }
    [base, neutral]
}

/// Densities of `picture` above `base`; of silver film its one layer's.
fn densities(picture: &[[f32; 3]], base: [f32; 3], stock: FilmNegativeStock) -> Vec<[f32; 3]> {
    let density = |px: &[f32; 3]| {
        let mut light: [f32; 3] = std::array::from_fn(|c| px[c] / base[c]);
        if stock == FilmNegativeStock::BlackAndWhite {
            light = [(0..3).map(|c| LUMA[c] * light[c]).sum(); 3];
        }
        light.map(|light| -light.log10())
    };
    picture.iter().map(density).collect()
}

/// The frame reduced to cells: the median colour and the spread of each.
struct Grid {
    columns: usize,
    rows: usize,
    cells: Vec<([f32; 3], f32)>,
}

/// What surrounds the picture on a [`Grid`].
struct Border {
    /// Cells inside the margin.
    picture: Vec<[f32; 3]>,
    /// Colour of the clear film, when a border shows it.
    clear: Option<[f32; 3]>,
    /// Cells of clear film.
    film: Vec<bool>,
    /// Cells of clear film, bare light or opaque holder.
    around: Vec<bool>,
}

impl Grid {
    fn read(image: &LinearImage) -> Self {
        let (width, height) = (image.width as usize, image.height as usize);
        let side = width.max(height).div_ceil(GRID_CELLS).max(1);
        let (columns, rows) = (width / side, height / side);
        let at =
            |cell: usize, step: usize| cell * side + (2 * step + 1) * side / (2 * CELL_SAMPLES);
        let cells = (0..columns * rows)
            .into_par_iter()
            .map(|cell| {
                let mut samples = [[0.0_f32; CELL_SAMPLES * CELL_SAMPLES]; 3];
                for i in 0..CELL_SAMPLES * CELL_SAMPLES {
                    let row = at(cell / columns, i / CELL_SAMPLES);
                    let px = image.pixels[row * width + at(cell % columns, i % CELL_SAMPLES)];
                    for c in 0..3 {
                        samples[c][i] = px[c].max(1e-6);
                    }
                }
                let count = samples[1].len() as f32;
                let mean = samples[1].iter().sum::<f32>() / count;
                let variance = samples[1].iter().map(|v| (v - mean).powi(2)).sum::<f32>() / count;
                let colour = samples.map(|mut channel| quantile_inplace(&mut channel, 0.5));
                (colour, variance.sqrt() / mean)
            })
            .collect();
        Self {
            columns,
            rows,
            cells,
        }
    }

    fn border(&self) -> Option<Border> {
        let inside = |at: usize, len: usize| (len / MARGIN..len - len / MARGIN).contains(&at);
        let (mut picture, mut flat) = (Vec::new(), Vec::new());
        for (at, (colour, spread)) in self.cells.iter().enumerate() {
            if inside(at % self.columns, self.columns) && inside(at / self.columns, self.rows) {
                picture.push(*colour);
            } else if *spread < FLAT {
                flat.push(*colour);
            }
        }
        if picture.len() < MIN_CELLS {
            return None;
        }
        let thin = quantiles(&picture, 0.99);
        let dense = quantiles(&picture, 0.01);
        let clear = clear_film(flat, thin);
        let reference = clear.unwrap_or(thin);
        let opaque =
            |px: &[f32; 3]| (0..3).all(|c| px[c] < 0.35 * dense[c].min(0.2 * reference[c]));
        let film: Vec<bool> = self
            .cells
            .iter()
            .map(|(px, spread)| {
                clear.is_some()
                    && *spread < 2.0 * FLAT
                    && (0..3).all(|c| (px[c] / reference[c]).log10().abs() < 0.04)
            })
            .collect();
        let around: Vec<bool> = self
            .cells
            .iter()
            .zip(&film)
            .map(|((px, _), film)| *film || bare(px, reference) || opaque(px))
            .collect();
        Some(Border {
            picture,
            clear,
            around: self.spread(&self.spread(&around, true), false),
            film,
        })
    }

    /// `mask` grown by two cells (`grow`) or shrunk by two.
    fn spread(&self, mask: &[bool], grow: bool) -> Vec<bool> {
        let reach = |at: usize, len: usize| at.saturating_sub(2)..(at + 3).min(len);
        (0..mask.len())
            .map(|at| {
                let near = reach(at / self.columns, self.rows)
                    .flat_map(|y| reach(at % self.columns, self.columns).map(move |x| (y, x)))
                    .any(|(y, x)| mask[y * self.columns + x] == grow);
                near == grow
            })
            .collect()
    }

    /// Share of `mask` on each column and each row of the grid turned by
    /// `degrees`, over the middle of its length.
    fn lines(&self, mask: &[bool], degrees: f32) -> [Vec<f32>; 2] {
        let size = [self.columns, self.rows];
        let half = size.map(|len| len as f32 / 2.0);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut lines = size.map(|len| vec![(0_u32, 0_u32); len]);
        for (at, marked) in mask.iter().enumerate() {
            let x = (at % self.columns) as f32 + 0.5 - half[0];
            let y = (at / self.columns) as f32 + 0.5 - half[1];
            let turned = [x * cos + y * sin, y * cos - x * sin];
            for axis in 0..2 {
                let line = turned[axis] + half[axis];
                if turned[1 - axis].abs() < 0.6 * half[1 - axis]
                    && (0.0..size[axis] as f32).contains(&line)
                {
                    let count = &mut lines[axis][line as usize];
                    *count = (count.0 + u32::from(*marked), count.1 + 1);
                }
            }
        }
        lines.map(|line| {
            line.iter()
                .map(|(marked, count)| *marked as f32 / (*count).max(1) as f32)
                .collect()
        })
    }

    /// Whether the edge of an opaque holder runs along a side: in the margin, a
    /// line far darker than the film a few cells in.
    fn holder(&self) -> bool {
        let (columns, rows) = (self.columns, self.rows);
        (0..4).any(|side| {
            let (length, across) = if side < 2 {
                (rows, columns)
            } else {
                (columns, rows)
            };
            let green = |depth: usize, along: usize| {
                let at = match side {
                    0 => along * columns + depth,
                    1 => (along + 1) * columns - 1 - depth,
                    2 => depth * columns + along,
                    _ => (rows - 1 - depth) * columns + along,
                };
                self.cells[at].0[1]
            };
            (0..(across / MARGIN).min(across.saturating_sub(6))).any(|depth| {
                let dark =
                    (0..length).filter(|at| green(depth, *at) < 0.15 * green(depth + 6, *at));
                dark.count() * 4 > length * 3
            })
        })
    }

    /// The picture inside the border, how many of its sides the border shows and
    /// whether they are those of a strip in its holder.
    fn frame(&self, border: &Border) -> Option<(FilmFrame, usize, bool)> {
        let search = |around: f32, step: f32, steps: i32| {
            (-steps..=steps)
                .into_par_iter()
                .filter_map(|turn| Edges::find(self, &border.around, around + turn as f32 * step))
                .max_by(|a, b| a.score().total_cmp(&b.score()))
        };
        let coarse = search(0.0, 0.5, (MAX_TURN * 2.0) as i32)?;
        let edges = search(coarse.turn, 0.1, 4)?;
        let size = [self.columns as f32, self.rows as f32];
        let spans = edges.spans.map(|(start, end)| (end - start) as f32);
        let format = spans[0].max(spans[1]) / spans[0].min(spans[1]);
        let standard = FORMATS.iter().any(|f| (format / f - 1.0).abs() < 0.035);
        let film = self.lines(&border.film, edges.turn);
        let mut sides = [[0.0, size[0]], [0.0, size[1]]];
        let mut kept = [[false; 2]; 2];
        let mut film_sides = [[false; 2]; 2];
        for axis in 0..2 {
            let (start, end) = edges.spans[axis];
            let clear = [
                &film[axis][start.saturating_sub(3)..start],
                &film[axis][end..(end + 3).min(film[axis].len())],
            ]
            .map(|lines| lines.iter().any(|share| *share > 0.4));
            film_sides[axis] = clear;
            let cut = [start as f32, size[axis] - end as f32];
            for side in 0..2 {
                let step = edges.steps[axis][side];
                kept[axis][side] = cut[side] > 0.0
                    && step > if standard { 0.15 } else { 0.4 }
                    && (standard || !clear[side] || cut[side] < 0.03 * size[axis]);
                if kept[axis][side] {
                    sides[axis][side] = if side == 0 {
                        cut[0] + EDGE_CELLS
                    } else {
                        end as f32 - EDGE_CELLS
                    };
                }
            }
        }
        let found = kept.iter().flatten().filter(|kept| **kept).count();
        // The holder runs along the strip, so along the picture's long sides, and
        // the clear gaps between frames close the short ones.
        let strip = standard
            && found == 4
            && (0..2).any(|gaps| {
                spans[gaps] > 0.95 * spans[1 - gaps]
                    && film_sides[gaps] == [true; 2]
                    && film_sides[1 - gaps] == [false; 2]
            });
        let turn = if found > 1 { edges.turn } else { 0.0 };
        let (sin, cos) = turn.to_radians().sin_cos();
        // A side the scan itself cuts moves in until its turned corners fit.
        for axis in 0..2 {
            let overhang = sin.abs() * size[1 - axis] / 2.0;
            for side in 0..2 {
                if !kept[axis][side] {
                    sides[axis][side] += if side == 0 { overhang } else { -overhang };
                }
            }
        }
        let extent = sides.map(|[start, end]| end - start);
        if found == 0 || extent[0] * extent[1] < 0.15 * size[0] * size[1] {
            return None;
        }
        let [u, v]: [f32; 2] =
            std::array::from_fn(|axis| (sides[axis][0] + sides[axis][1] - size[axis]) / 2.0);
        let centre = [
            size[0] / 2.0 + u * cos - v * sin,
            size[1] / 2.0 + u * sin + v * cos,
        ];
        let edge = |axis: usize, sign: f32| (centre[axis] + sign * extent[axis] / 2.0) / size[axis];
        let frame = FilmFrame {
            left: edge(0, -1.0),
            top: edge(1, -1.0),
            right: edge(0, 1.0),
            bottom: edge(1, 1.0),
            angle: turn,
        };
        Some((frame, found, strip))
    }

    /// Colours of the cells well inside `frame`.
    fn within(&self, frame: &FilmFrame) -> Vec<[f32; 3]> {
        let size = [self.columns as f32, self.rows as f32];
        let sides = [[frame.left, frame.right], [frame.top, frame.bottom]];
        let centre: [f32; 2] =
            std::array::from_fn(|axis| (sides[axis][0] + sides[axis][1]) / 2.0 * size[axis]);
        let half: [f32; 2] =
            std::array::from_fn(|axis| (sides[axis][1] - sides[axis][0]) / 2.0 * size[axis] - 2.0);
        let (sin, cos) = frame.angle.to_radians().sin_cos();
        self.cells
            .iter()
            .enumerate()
            .filter(|(at, _)| {
                let x = (at % self.columns) as f32 + 0.5 - centre[0];
                let y = (at / self.columns) as f32 + 0.5 - centre[1];
                (x * cos + y * sin).abs() < half[0] && (y * cos - x * sin).abs() < half[1]
            })
            .map(|(_, (colour, _))| *colour)
            .collect()
    }
}

/// The picture between the border's lines, on a grid turned by `turn`.
struct Edges {
    turn: f32,
    /// First column or row of the picture and the first past it.
    spans: [(usize, usize); 2],
    /// Fall of the border's share across each side.
    steps: [[f32; 2]; 2],
}

impl Edges {
    fn find(grid: &Grid, around: &[bool], turn: f32) -> Option<Self> {
        let lines = grid.lines(around, turn);
        let mut spans = [(0, 0); 2];
        let mut steps = [[0.0; 2]; 2];
        for axis in 0..2 {
            let shares = &lines[axis];
            let last = shares.len().checked_sub(1)?;
            let mut open = 0;
            for at in 0..=shares.len() {
                if shares.get(at).is_none_or(|share| *share >= 0.75) {
                    if at - open > spans[axis].1 - spans[axis].0 {
                        spans[axis] = (open, at);
                    }
                    open = at + 1;
                }
            }
            let (start, end) = spans[axis];
            if end == start {
                return None;
            }
            if start > 0 {
                steps[axis][0] = shares[start - 1] - shares[(start + 3).min(last)];
            }
            if end <= last {
                steps[axis][1] = shares[end] - shares[end.saturating_sub(4)];
            }
        }
        Some(Self { turn, spans, steps })
    }

    /// The sharper the four sides, the truer the turn; the straighter film wins
    /// a tie.
    fn score(&self) -> f32 {
        self.steps.iter().flatten().sum::<f32>() - 0.002 * self.turn.abs()
    }
}

/// Quantile `q` of each channel.
fn quantiles(cells: &[[f32; 3]], q: f32) -> [f32; 3] {
    std::array::from_fn(|c| {
        let mut channel: Vec<f32> = cells.iter().map(|px| px[c]).collect();
        quantile_inplace(&mut channel, q)
    })
}

/// Whether a cell shows the light itself, brighter than the clear film.
fn bare(px: &[f32; 3], clear: [f32; 3]) -> bool {
    (0..3).all(|c| px[c] > BARE_LIGHT * clear[c])
}

/// The clear film in the flat cells around the picture: the darkest tone at
/// least as bright as the picture's thinnest film (`thin`). The bare light of
/// the sprocket holes is the next one up.
fn clear_film(mut flat: Vec<[f32; 3]>, thin: [f32; 3]) -> Option<[f32; 3]> {
    flat.retain(|px| (0..3).all(|c| px[c] >= 0.9 * thin[c]));
    let light = |px: &[f32; 3]| px.iter().sum::<f32>();
    flat.sort_unstable_by(|a, b| light(a).total_cmp(&light(b)));
    let least = (flat.len() / 50).max(MIN_CELLS);
    flat.chunk_by(|a, b| light(b) <= LIGHT_STEP * light(a))
        .find(|tone| tone.len() >= least)
        .map(|tone| quantiles(tone, 0.5))
}

/// Colour of the thinnest film of the picture, one set of cells for the three
/// channels: apart, each channel would read another object.
fn deepest_shadow(picture: &[[f32; 3]]) -> [f32; 3] {
    let thin = quantiles(picture, 0.99);
    let light = |px: &[f32; 3]| (0..3).map(|c| LUMA[c] * px[c] / thin[c]).sum::<f32>();
    let mut lights: Vec<f32> = picture.iter().map(light).collect();
    let floor = quantile_inplace(&mut lights, 0.99);
    let shadow: Vec<_> = picture
        .iter()
        .copied()
        .filter(|px| light(px) >= floor)
        .collect();
    quantiles(&shadow, 0.5)
}

/// The densest of each channel and the neutral cells of a frame, the least coloured
/// of its dense ones. `None` when they are too few or too coloured, or it is flat.
fn neutral_cells(mut cells: Vec<[f32; 3]>) -> Option<([f32; 3], Vec<[f32; 3]>)> {
    let [shadow, range] = [0.01, 0.99].map(|q| quantiles(&cells, q));
    let depth = |d: &[f32; 3]| (0..3).map(|c| LUMA[c] * d[c] / range[c]).sum::<f32>();
    let mut depths: Vec<f32> = cells.iter().map(depth).collect();
    let [low, high] = [0.95, 0.99].map(|q| quantile_inplace(&mut depths, q));
    cells.retain(|d| (low..=high).contains(&depth(d)));
    let (mut neutral, count) = (range, cells.len() * 3 / 10);
    // The second pass reads the colour against the first one's neutral.
    for most in [0.55, 0.29] {
        let colour = |d: &[f32; 3]| {
            let [r, g, b]: [f32; 3] = std::array::from_fn(|c| d[c] / neutral[c]);
            (((r - g).powi(2) + (g - b).powi(2) + (r - b).powi(2)) / 3.0).sqrt()
        };
        cells.sort_by(|a, b| colour(a).total_cmp(&colour(b)));
        if count < MIN_CELLS || colour(&cells[count / 2]) > most {
            return None;
        }
        neutral = quantiles(&cells[..count], 0.5);
    }
    cells.truncate(count);
    let read = range[1] - shadow[1] >= MIN_RANGE && neutral.iter().all(|v| *v > 0.0);
    read.then_some((range, cells))
}

/// Density of each channel over green's on a film's neutral. White is dense in all
/// three, a sky, foliage or a warm light is not: of the cells the frames offer,
/// those nearest to the densest of every channel, as many as one frame offers.
fn neutral_highlight(offers: Vec<([f32; 3], Vec<[f32; 3]>)>) -> [f32; 3] {
    let depth = |d: &[f32; 3]| (0..3).map(|c| LUMA[c] * d[c]).sum::<f32>();
    let mut depths: Vec<f32> = offers.iter().map(|(range, _)| depth(range)).collect();
    let usual = quantile_inplace(&mut depths, 0.5);
    let (mut densest, mut cells) = ([0.0_f32; 3], Vec::new());
    for (range, offer) in &offers {
        // A dense frame counts as a usual one.
        let scale = (usual / depth(range)).min(1.0);
        densest = std::array::from_fn(|c| densest[c].max(scale * range[c]));
        cells.extend(offer.iter().map(|d| d.map(|v| scale * v)));
    }
    if cells.is_empty() {
        return NEUTRAL_DENSITY;
    }
    let reach = |d: &[f32; 3]| (0..3).map(|c| d[c] / densest[c]).fold(f32::MAX, f32::min);
    cells.sort_by(|a, b| reach(b).total_cmp(&reach(a)));
    cells.truncate(cells.len().div_ceil(offers.len()));
    let neutral = quantiles(&cells, 0.5);
    neutral.map(|d| (d / neutral[1]).clamp(0.4, 2.0))
}
