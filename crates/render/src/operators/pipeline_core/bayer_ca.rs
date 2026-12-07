// File - bayer_ca.rs - Martinec-family lateral CA correction on Bayer mosaics before demosaic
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
// Ported from darktable's src/iop/cacorrect.c (GPL-3.0+, https://github.com/darktable-org/darktable)
// Adapted to Rust with tweaks by Daniele D. ~ RedLnx
// Algorithm credit: Emil Martinec, Ingo Weyrich, RawTherapee and darktable contributors.
// RedLnx code: AGPL-3.0.
//
// This is the raw half of Auto Lateral CA. It estimates red-to-green and
// blue-to-green displacement independently in 112px Bayer tiles, rejects
// content-driven tile outliers through a 3x3 median and variance gate, fits a
// smooth global polynomial per channel/direction, then resamples colour
// differences at the inferred optical photosite locations. The robust global
// fit is the governing constraint: a coloured subject edge may perturb a tile,
// but it must not become a frame-wide channel move.
//
// The operator deliberately accepts only a 2x2 RGB Bayer CFA. X-Trans and
// linear-RGB frames return before allocation and remain byte-identical; the
// X-Trans demosaic registers its planes (`geometry::lens::demosaic_registers_ca`).
// The manual CA sliders and the demosaic kernels are separate.
//
// darktable runs temperature before cacorrect. RedLnx keeps white balance later
// in the develop chain, so this module temporarily lifts the CFA into
// green-normalised as-shot-WB space and divides the scale back out before
// returning. The caller still receives camera-native samples.
//
// Oracle: an independently written Python implementation of the equations
// in darktable cacorrect.c:430-1114. Its generated sparse goldens cover known radial displacement, a no-CA frame with
// coloured edges, and two real Bayer edge crops.

use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

pub(crate) const TILE_CORE: usize = 112;
const EPS: f32 = 1.0e-5;
const MAX_SHIFT: f32 = 3.99;
pub(crate) const ITERATIONS: usize = 2;

#[derive(Clone, Debug)]
pub(crate) struct ShiftModel {
    order: usize,
    coeffs: Vec<f64>,
}

impl ShiftModel {
    #[inline]
    fn coefficient(&self, colour: usize, direction: usize, parameter: usize) -> f64 {
        let count = self.order * self.order;
        self.coeffs[(colour * 2 + direction) * count + parameter]
    }
}

#[derive(Debug)]
struct CorrectionResult {
    mosaic: Vec<f32>,
    models: Vec<ShiftModel>,
}

#[derive(Clone, Copy)]
pub(crate) struct TileEstimate {
    pub(crate) shifts: [[f32; 2]; 2],
    pub(crate) weight: f32,
}

#[derive(Clone)]
struct Candidate {
    vblock: usize,
    hblock: usize,
    shift: [f32; 2],
    weight: f32,
}

pub fn is_bayer(frame: &RawLinearFrame) -> bool {
    frame.cpp() == 1
        && frame.cfa().is_some_and(|cfa| cfa.is_rgb())
        && frame
            .cfa_pattern
            .as_deref()
            .is_some_and(valid_bayer_pattern)
}

pub fn apply(frame: &mut RawLinearFrame) {
    if !is_bayer(frame) || frame.width == 0 || frame.height == 0 {
        return;
    }
    let pattern = frame.cfa_pattern.as_deref().unwrap().as_bytes().to_vec();
    let Some(wb) = green_normalised_wb(frame.wb_coeffs()) else {
        return;
    };
    let width = frame.width;
    let height = frame.height;
    let mut mosaic = vec![0.0_f32; width * height];
    mosaic
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, sample) in row.iter_mut().enumerate() {
                let colour = colour_at(&pattern, y, x);
                *sample = frame.raw_value(x, y).unwrap_or(0.0) * wb[colour];
            }
        });

    let corrected = correct_plane(mosaic, width, height, &pattern, ITERATIONS);
    if corrected.models.is_empty() {
        return;
    }
    for y in 0..height {
        for x in 0..width {
            let colour = colour_at(&pattern, y, x);
            let value = corrected.mosaic[y * width + x] / wb[colour];
            let _ = frame.set_raw_value(x, y, value);
        }
    }
}

fn valid_bayer_pattern(pattern: &str) -> bool {
    if pattern.len() != 4 {
        return false;
    }
    let mut colours = pattern.as_bytes().to_vec();
    colours.sort_unstable();
    colours == b"BGGR"
}

pub(crate) fn green_normalised_wb(coefficients: [f32; 4]) -> Option<[f32; 3]> {
    let green = coefficients[1];
    if !green.is_finite() || green <= 0.0 {
        return None;
    }
    let mut result = [1.0_f32; 3];
    for colour in [0, 2] {
        let value = coefficients[colour];
        if !value.is_finite() || value <= 0.0 {
            return None;
        }
        result[colour] = value / green;
    }
    Some(result)
}

#[inline]
fn colour_at(pattern: &[u8], y: usize, x: usize) -> usize {
    match pattern[(y & 1) * 2 + (x & 1)] {
        b'R' => 0,
        b'B' => 2,
        _ => 1,
    }
}

#[inline]
fn mirror(index: isize, size: usize) -> usize {
    if size <= 1 {
        return 0;
    }
    let period = (2 * size - 2) as isize;
    let index = index.rem_euclid(period);
    if index < size as isize {
        index as usize
    } else {
        (period - index) as usize
    }
}

#[inline]
fn sample(plane: &[f32], width: usize, height: usize, y: isize, x: isize) -> f32 {
    plane[mirror(y, height) * width + mirror(x, width)]
}

fn interpolate_green(mosaic: &[f32], width: usize, height: usize, pattern: &[u8]) -> Vec<f32> {
    let mut green = vec![0.0_f32; mosaic.len()];
    green
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, output) in row.iter_mut().enumerate() {
                if colour_at(pattern, y, x) == 1 {
                    *output = mosaic[y * width + x];
                    continue;
                }
                let y = y as isize;
                let x = x as isize;
                let center = sample(mosaic, width, height, y, x);
                let up = sample(mosaic, width, height, y - 1, x);
                let down = sample(mosaic, width, height, y + 1, x);
                let left = sample(mosaic, width, height, y, x - 1);
                let right = sample(mosaic, width, height, y, x + 1);
                let weight_up = 1.0
                    / (EPS
                        + (down - up).abs()
                        + (center - sample(mosaic, width, height, y - 2, x)).abs()
                        + (up - sample(mosaic, width, height, y - 3, x)).abs())
                    .powi(2);
                let weight_down = 1.0
                    / (EPS
                        + (up - down).abs()
                        + (center - sample(mosaic, width, height, y + 2, x)).abs()
                        + (down - sample(mosaic, width, height, y + 3, x)).abs())
                    .powi(2);
                let weight_left = 1.0
                    / (EPS
                        + (right - left).abs()
                        + (center - sample(mosaic, width, height, y, x - 2)).abs()
                        + (left - sample(mosaic, width, height, y, x - 3)).abs())
                    .powi(2);
                let weight_right = 1.0
                    / (EPS
                        + (left - right).abs()
                        + (center - sample(mosaic, width, height, y, x + 2)).abs()
                        + (right - sample(mosaic, width, height, y, x + 3)).abs())
                    .powi(2);
                // Center the weighted mean so a flat green neighbourhood is
                // exact; roundoff must not invent a colour-difference sign.
                let difference = weight_right.mul_add(
                    right - up,
                    weight_left.mul_add(left - up, weight_down * (down - up)),
                );
                *output = up + difference / (weight_up + weight_down + weight_left + weight_right);
            }
        });
    green
}

fn rb_highpass(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    y: isize,
    x: isize,
    vertical: bool,
) -> f32 {
    let (dy, dx) = if vertical { (4, 0) } else { (0, 4) };
    let difference =
        |yy, xx| sample(green, width, height, yy, xx) - sample(mosaic, width, height, yy, xx);
    let center = difference(y, x);
    let ahead = difference(y + dy, x + dx);
    let behind = difference(y - dy, x - dx);
    ((center - ahead).abs() + (behind - center).abs() - (behind - ahead).abs()).abs()
}

fn lowpass_terms(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    y: isize,
    x: isize,
    vertical: bool,
) -> (f32, f32) {
    let (dy, dx) = if vertical { (2, 0) } else { (0, 2) };
    let green_lp = 0.25
        * (2.0 * sample(green, width, height, y, x)
            + sample(green, width, height, y + dy, x + dx)
            + sample(green, width, height, y - dy, x - dx));
    let rb_lp = 0.25
        * (2.0 * sample(mosaic, width, height, y, x)
            + sample(mosaic, width, height, y + dy, x + dx)
            + sample(mosaic, width, height, y - dy, x - dx));
    (EPS + (green_lp - rb_lp).abs(), green_lp + rb_lp)
}

fn tile_shift(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    pattern: &[u8],
    tile_y: usize,
    tile_x: usize,
) -> TileEstimate {
    let y0 = tile_y * TILE_CORE;
    let x0 = tile_x * TILE_CORE;
    let y1 = (y0 + TILE_CORE).min(height);
    let x1 = (x0 + TILE_CORE).min(width);
    let mut coefficients = [[[0.0_f64; 2]; 3]; 2];

    for y in y0..y1 {
        for x in x0..x1 {
            let colour = colour_at(pattern, y, x);
            if colour == 1 {
                continue;
            }
            let ci = colour >> 1;
            let yi = y as isize;
            let xi = x as isize;
            let delta = mosaic[y * width + x] - green[y * width + x];

            let green_difference_v = 0.3125
                * (sample(green, width, height, yi + 1, xi)
                    - sample(green, width, height, yi - 1, xi))
                + 0.09375
                    * (sample(green, width, height, yi + 1, xi + 1)
                        - sample(green, width, height, yi - 1, xi + 1)
                        + sample(green, width, height, yi + 1, xi - 1)
                        - sample(green, width, height, yi - 1, xi - 1));
            let highpass_v = 0.25 * rb_highpass(mosaic, green, width, height, yi, xi, true)
                + 0.125
                    * (rb_highpass(mosaic, green, width, height, yi, xi + 2, true)
                        + rb_highpass(mosaic, green, width, height, yi, xi - 2, true));
            let (low0, sum0) = lowpass_terms(mosaic, green, width, height, yi - 2, xi, true);
            let (low1, sum1) = lowpass_terms(mosaic, green, width, height, yi + 2, xi, true);
            let gradient_v =
                highpass_v.abs() * (sum0 + sum1) / (EPS + 0.1 * (sum0 + sum1) + low0 + low1);
            coefficients[0][0][ci] += f64::from(gradient_v * delta * delta);
            coefficients[0][1][ci] += f64::from(gradient_v * green_difference_v * delta);
            coefficients[0][2][ci] +=
                f64::from(gradient_v * green_difference_v * green_difference_v);

            let green_difference_h = 0.3125
                * (sample(green, width, height, yi, xi + 1)
                    - sample(green, width, height, yi, xi - 1))
                + 0.09375
                    * (sample(green, width, height, yi + 1, xi + 1)
                        - sample(green, width, height, yi + 1, xi - 1)
                        + sample(green, width, height, yi - 1, xi + 1)
                        - sample(green, width, height, yi - 1, xi - 1));
            let highpass_h = 0.25 * rb_highpass(mosaic, green, width, height, yi, xi, false)
                + 0.125
                    * (rb_highpass(mosaic, green, width, height, yi + 2, xi, false)
                        + rb_highpass(mosaic, green, width, height, yi - 2, xi, false));
            let (low0, sum0) = lowpass_terms(mosaic, green, width, height, yi, xi - 2, false);
            let (low1, sum1) = lowpass_terms(mosaic, green, width, height, yi, xi + 2, false);
            let gradient_h =
                highpass_h.abs() * (sum0 + sum1) / (EPS + 0.1 * (sum0 + sum1) + low0 + low1);
            coefficients[1][0][ci] += f64::from(gradient_h * delta * delta);
            coefficients[1][1][ci] += f64::from(gradient_h * green_difference_h * delta);
            coefficients[1][2][ci] +=
                f64::from(gradient_h * green_difference_h * green_difference_h);
        }
    }

    let mut shifts = [[17.0_f32; 2]; 2];
    let mut weight = 0.0_f32;
    for ci in 0..2 {
        for direction in 0..2 {
            let denominator = coefficients[direction][2][ci];
            if denominator > 1.0e-10 {
                shifts[ci][direction] = (coefficients[direction][1][ci] / denominator) as f32;
                weight = (denominator / (f64::from(EPS) + coefficients[direction][0][ci])) as f32;
            } else {
                weight = 0.0;
            }
        }
    }
    TileEstimate { shifts, weight }
}

#[inline]
fn edge_mirror(index: isize, size: usize) -> usize {
    if size <= 1 {
        0
    } else if index < 0 {
        1.min(size - 1)
    } else if index >= size as isize {
        size.saturating_sub(2)
    } else {
        index as usize
    }
}

fn median9(mut values: [f32; 9]) -> f32 {
    values.sort_unstable_by(f32::total_cmp);
    values[4]
}

fn monomials(vblock: usize, hblock: usize, order: usize) -> Vec<f64> {
    let mut result = Vec::with_capacity(order * order);
    for vertical in 0..order {
        for horizontal in 0..order {
            result.push(
                (vblock as f64).powi(vertical as i32) * (hblock as f64).powi(horizontal as i32),
            );
        }
    }
    result
}

pub(crate) fn solve_linear(
    mut matrix: Vec<f64>,
    mut rhs: Vec<f64>,
    dimension: usize,
) -> Option<Vec<f64>> {
    for column in 0..dimension.saturating_sub(1) {
        let mut pivot = column;
        let mut maximum = matrix[column * dimension + column].abs();
        for row in column + 1..dimension {
            let candidate = matrix[row * dimension + column].abs();
            if candidate > maximum {
                maximum = candidate;
                pivot = row;
            }
        }
        if !maximum.is_finite() || maximum <= f64::EPSILON {
            return None;
        }
        if pivot != column {
            for index in column..dimension {
                matrix.swap(column * dimension + index, pivot * dimension + index);
            }
            rhs.swap(column, pivot);
        }
        for row in column + 1..dimension {
            let factor = -matrix[row * dimension + column] / matrix[column * dimension + column];
            for index in column..dimension {
                matrix[row * dimension + index] += factor * matrix[column * dimension + index];
            }
            rhs[row] += factor * rhs[column];
        }
    }
    if matrix[(dimension - 1) * dimension + dimension - 1].abs() <= f64::EPSILON {
        return None;
    }
    let mut solution = vec![0.0_f64; dimension];
    for row in (0..dimension).rev() {
        let mut value = rhs[row];
        for column in row + 1..dimension {
            value -= matrix[row * dimension + column] * solution[column];
        }
        solution[row] = value / matrix[row * dimension + row];
        if !solution[row].is_finite() {
            return None;
        }
    }
    Some(solution)
}

fn fit_shift_model(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    pattern: &[u8],
) -> Option<ShiftModel> {
    let estimates = tile_estimates(mosaic, green, width, height, pattern);
    fit_estimates(
        &estimates,
        width.div_ceil(TILE_CORE),
        height.div_ceil(TILE_CORE),
    )
}

fn tile_estimates(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    pattern: &[u8],
) -> Vec<TileEstimate> {
    let tiles_y = height.div_ceil(TILE_CORE);
    let tiles_x = width.div_ceil(TILE_CORE);
    (0..tiles_y * tiles_x)
        .into_par_iter()
        .map(|index| {
            tile_shift(
                mosaic,
                green,
                width,
                height,
                pattern,
                index / tiles_x,
                index % tiles_x,
            )
        })
        .collect()
}

pub(crate) fn fit_estimates(
    estimates: &[TileEstimate],
    tiles_x: usize,
    tiles_y: usize,
) -> Option<ShiftModel> {
    fit_candidates(&shift_candidates(estimates, tiles_x, tiles_y)?)
}

/// Per colour, the tiles whose median-filtered shift passes the variance
/// gate; `None` when a direction has no usable estimate.
fn shift_candidates(
    estimates: &[TileEstimate],
    tiles_x: usize,
    tiles_y: usize,
) -> Option<[Vec<Candidate>; 2]> {
    let mut variance = [[0.0_f64; 2]; 2];
    for (direction, by_colour) in variance.iter_mut().enumerate() {
        for (ci, variance_slot) in by_colour.iter_mut().enumerate() {
            let values: Vec<f64> = estimates
                .iter()
                .map(|estimate| f64::from(estimate.shifts[ci][direction]))
                .filter(|value| value.abs() < 2.0)
                .collect();
            if values.is_empty() {
                return None;
            }
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            *variance_slot = (values
                .iter()
                .map(|value| (value - mean) * (value - mean))
                .sum::<f64>()
                / values.len() as f64)
                .max(1.0e-12);
        }
    }

    let mut candidates = [Vec::<Candidate>::new(), Vec::<Candidate>::new()];
    for tile_y in 0..tiles_y {
        for tile_x in 0..tiles_x {
            for ci in 0..2 {
                let mut shift = [0.0_f32; 2];
                for (direction, output) in shift.iter_mut().enumerate() {
                    let mut values = [0.0_f32; 9];
                    let mut index = 0;
                    for yy in tile_y as isize - 1..=tile_y as isize + 1 {
                        for xx in tile_x as isize - 1..=tile_x as isize + 1 {
                            values[index] = estimates
                                [edge_mirror(yy, tiles_y) * tiles_x + edge_mirror(xx, tiles_x)]
                            .shifts[ci][direction];
                            index += 1;
                        }
                    }
                    *output = median9(values);
                }
                if f64::from(shift[0] * shift[0]) > 4.0 * variance[0][ci]
                    || f64::from(shift[1] * shift[1]) > 4.0 * variance[1][ci]
                {
                    continue;
                }
                let weight = estimates[tile_y * tiles_x + tile_x].weight.max(0.0);
                if weight > 0.0 && shift.iter().all(|value| value.is_finite()) {
                    candidates[ci].push(Candidate {
                        vblock: tile_y + 1,
                        hblock: tile_x + 1,
                        shift,
                        weight,
                    });
                }
            }
        }
    }
    Some(candidates)
}

fn fit_candidates(candidates: &[Vec<Candidate>; 2]) -> Option<ShiftModel> {
    let minimum = candidates[0].len().min(candidates[1].len());
    if minimum < 10 {
        return None;
    }
    let order = if minimum >= 32 { 4 } else { 2 };
    let parameter_count = order * order;
    let mut coeffs = vec![0.0_f64; 4 * parameter_count];
    for (ci, channel_candidates) in candidates.iter().enumerate() {
        let mut normal = vec![0.0_f64; parameter_count * parameter_count];
        let mut rhs = [
            vec![0.0_f64; parameter_count],
            vec![0.0_f64; parameter_count],
        ];
        for candidate in channel_candidates {
            let basis = monomials(candidate.vblock, candidate.hblock, order);
            let weight = f64::from(candidate.weight);
            for row in 0..parameter_count {
                for column in 0..parameter_count {
                    normal[row * parameter_count + column] += weight * basis[row] * basis[column];
                }
                rhs[0][row] += weight * basis[row] * f64::from(candidate.shift[0]);
                rhs[1][row] += weight * basis[row] * f64::from(candidate.shift[1]);
            }
        }
        for (direction, direction_rhs) in rhs.iter().enumerate() {
            let solved = solve_linear(normal.clone(), direction_rhs.clone(), parameter_count)?;
            let offset = (ci * 2 + direction) * parameter_count;
            coeffs[offset..offset + parameter_count].copy_from_slice(&solved);
        }
    }
    Some(ShiftModel { order, coeffs })
}

pub(crate) fn evaluate(
    model: &ShiftModel,
    colour: usize,
    direction: usize,
    y: usize,
    x: usize,
) -> f32 {
    let vblock = (y / TILE_CORE + 1) as f64;
    let hblock = (x / TILE_CORE + 1) as f64;
    let mut value = 0.0_f64;
    let mut vertical_power = 1.0_f64;
    for vertical in 0..model.order {
        let mut horizontal_power = 1.0_f64;
        for horizontal in 0..model.order {
            value += model.coefficient(colour, direction, vertical * model.order + horizontal)
                * vertical_power
                * horizontal_power;
            horizontal_power *= hblock;
        }
        vertical_power *= vblock;
    }
    (value as f32).clamp(-MAX_SHIFT, MAX_SHIFT)
}

fn bilinear(
    plane: &[f32],
    width: usize,
    height: usize,
    position: (usize, usize),
    shift: (f32, f32),
) -> f32 {
    // Keep fractions local: adding the shift to a large f32 image coordinate
    // would discard subpixel bits before interpolation.
    let offset_y = shift.0.floor();
    let offset_x = shift.1.floor();
    let y0 = position.0 as isize + offset_y as isize;
    let x0 = position.1 as isize + offset_x as isize;
    let fraction_y = shift.0 - offset_y;
    let fraction_x = shift.1 - offset_x;
    bilinear_four(
        [
            sample(plane, width, height, y0, x0),
            sample(plane, width, height, y0, x0 + 1),
            sample(plane, width, height, y0 + 1, x0),
            sample(plane, width, height, y0 + 1, x0 + 1),
        ],
        fraction_y,
        fraction_x,
    )
}

fn lattice_corners(
    plane: &[[f32; 2]],
    component: usize,
    dimensions: (usize, usize),
    parity: (usize, usize),
    position: (usize, usize),
    shift: (f32, f32),
) -> ([f32; 4], f32, f32) {
    let (width, height) = dimensions;
    let (parity_y, parity_x) = parity;
    let local_y = -shift.0 * 0.5;
    let local_x = -shift.1 * 0.5;
    let offset_y = local_y.floor();
    let offset_x = local_x.floor();
    let y0 = ((position.0 - parity_y) / 2) as isize + offset_y as isize;
    let x0 = ((position.1 - parity_x) / 2) as isize + offset_x as isize;
    let fraction_y = local_y - offset_y;
    let fraction_x = local_x - offset_x;
    let point = |yy: isize, xx: isize| {
        plane[mirror(parity_y as isize + 2 * yy, height) * width
            + mirror(parity_x as isize + 2 * xx, width)][component]
    };
    (
        [
            point(y0, x0),
            point(y0, x0 + 1),
            point(y0 + 1, x0),
            point(y0 + 1, x0 + 1),
        ],
        fraction_y,
        fraction_x,
    )
}

#[inline]
fn bilinear_four(points: [f32; 4], fraction_y: f32, fraction_x: f32) -> f32 {
    let top = (points[1] - points[0]).mul_add(fraction_x, points[0]);
    let bottom = (points[3] - points[2]).mul_add(fraction_x, points[2]);
    (bottom - top).mul_add(fraction_y, top)
}

fn apply_model(
    mosaic: &[f32],
    green: &[f32],
    width: usize,
    height: usize,
    pattern: &[u8],
    model: &ShiftModel,
) -> Vec<f32> {
    // The fitted polynomial is constant inside one estimator tile. Hoist its
    // four channel/direction evaluations out of the per-pixel kernels.
    let tiles_x = width.div_ceil(TILE_CORE);
    let tile_shifts: Vec<[[f32; 2]; 2]> = (0..height.div_ceil(TILE_CORE) * tiles_x)
        .into_par_iter()
        .map(|tile| {
            let y = tile / tiles_x * TILE_CORE;
            let x = tile % tiles_x * TILE_CORE;
            [
                [evaluate(model, 0, 0, y, x), evaluate(model, 0, 1, y, x)],
                [evaluate(model, 1, 0, y, x), evaluate(model, 1, 1, y, x)],
            ]
        })
        .collect();

    // [colour difference, shifted green]: 8 bytes per photosite, no shift
    // copy kept.
    let optical: Vec<[f32; 2]> = (0..mosaic.len())
        .into_par_iter()
        .map(|index| {
            let y = index / width;
            let x = index % width;
            let colour = colour_at(pattern, y, x);
            if colour == 1 {
                return [0.0; 2];
            }
            let ci = colour >> 1;
            let [shift_y, shift_x] = tile_shifts[(y / TILE_CORE) * tiles_x + x / TILE_CORE][ci];
            let shifted = bilinear(green, width, height, (y, x), (shift_y, shift_x));
            [shifted - mosaic[index], shifted]
        })
        .collect();

    (0..mosaic.len())
        .into_par_iter()
        .map(|index| {
            let y = index / width;
            let x = index % width;
            let colour = colour_at(pattern, y, x);
            if colour == 1 {
                return mosaic[index];
            }
            let ci = colour >> 1;
            let shift = tile_shifts[(y / TILE_CORE) * tiles_x + x / TILE_CORE][ci];
            let (corners, fraction_y, fraction_x) = lattice_corners(
                &optical,
                0,
                (width, height),
                (y & 1, x & 1),
                (y, x),
                (shift[0], shift[1]),
            );
            let mut corrected_difference = bilinear_four(corners, fraction_y, fraction_x);
            let old_difference = green[index] - mosaic[index];
            let candidate = green[index] - corrected_difference;
            let mut output = mosaic[index];

            if (candidate - mosaic[index]).abs() < 0.25 * (candidate + mosaic[index]) {
                if old_difference.abs() > corrected_difference.abs() {
                    output = candidate;
                }
            } else {
                let (green_corners, _, _) = lattice_corners(
                    &optical,
                    1,
                    (width, height),
                    (y & 1, x & 1),
                    (y, x),
                    (shift[0], shift[1]),
                );
                let weights = green_corners.map(|value| 1.0 / (EPS + (green[index] - value).abs()));
                corrected_difference = weights
                    .iter()
                    .zip(corners)
                    .map(|(weight, value)| weight * value)
                    .sum::<f32>()
                    / weights.iter().sum::<f32>();
                if old_difference.abs() > corrected_difference.abs() {
                    output = green[index] - corrected_difference;
                }
            }
            if old_difference * corrected_difference < 0.0 {
                output = green[index] - 0.5 * (old_difference + corrected_difference);
            }
            output
        })
        .collect()
}

fn correct_plane(
    mut mosaic: Vec<f32>,
    width: usize,
    height: usize,
    pattern: &[u8],
    iterations: usize,
) -> CorrectionResult {
    let mut models = Vec::new();
    for _ in 0..iterations {
        let green = interpolate_green(&mosaic, width, height, pattern);
        let Some(model) = fit_shift_model(&mosaic, &green, width, height, pattern) else {
            break;
        };
        mosaic = apply_model(&mosaic, &green, width, height, pattern, &model);
        models.push(model);
    }
    CorrectionResult { mosaic, models }
}
