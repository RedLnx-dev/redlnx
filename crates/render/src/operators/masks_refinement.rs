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
// Weight-map morphology; raster bindings remain immutable. Grow/shrink/border
// are inspired by GIMP 00d79ace and Krita 6b8cd6c5 selection filters (GPL-3.0).
// RedLnx uses a separable square footprint, not Krita's elliptical grow/shrink
// footprint. Feather reuses RedLnx's Gaussian with sigma = radius / 3.

use std::collections::VecDeque;

use rayon::prelude::*;
use redlnx_common::MaskSelectionRefinement;

pub fn refine_weight_map(
    mut weights: Vec<f32>,
    width: u32,
    height: u32,
    refinement: &MaskSelectionRefinement,
) -> Vec<f32> {
    let width = width as usize;
    let height = height as usize;
    if width.checked_mul(height) != Some(weights.len()) {
        return weights;
    }
    let plan = resolve(refinement, width.min(height));
    let expand_radius = plan.expand;
    let border_radius = plan.border;
    let feather_radius = plan.feather;
    let mut changed = false;

    if expand_radius > 0 {
        weights = if plan.dilate {
            dilate_weight_map(&weights, width, height, expand_radius)
        } else {
            erode_weight_map(&weights, width, height, expand_radius)
        };
        changed = true;
    }

    if border_radius > 0 {
        let mut dilated = dilate_weight_map(&weights, width, height, border_radius);
        let eroded = erode_weight_map(&weights, width, height, border_radius);
        dilated
            .par_iter_mut()
            .zip(eroded.par_iter())
            .for_each(|(outer, inner)| *outer = (*outer - *inner).clamp(0.0, 1.0));
        weights = dilated;
        changed = true;
    }

    if feather_radius > 0 {
        weights =
            crate::filters::gaussian_blur(&weights, width, height, feather_radius as f32 / 3.0);
        changed = true;
    }

    if changed {
        weights.par_iter_mut().for_each(|weight| {
            *weight = finite_weight(*weight);
        });
    }
    weights
}

pub(crate) struct RefinementPlan {
    pub expand: usize,
    pub border: usize,
    pub feather: usize,
    pub dilate: bool,
}

pub(crate) fn resolve(refinement: &MaskSelectionRefinement, short_side: usize) -> RefinementPlan {
    let expand = finite_clamp(refinement.expand_pct, -5.0, 5.0);
    RefinementPlan {
        expand: radius_pixels(expand.abs(), short_side),
        border: radius_pixels(finite_clamp(refinement.border_pct, 0.0, 5.0), short_side),
        feather: radius_pixels(finite_clamp(refinement.feather_pct, 0.0, 5.0), short_side),
        dilate: expand > 0.0,
    }
}

pub(crate) fn radius_pixels(percentage: f32, short_side: usize) -> usize {
    (percentage * short_side as f32 / 100.0).round() as usize
}

pub(crate) fn dilate_weight_map(
    weights: &[f32],
    width: usize,
    height: usize,
    radius: usize,
) -> Vec<f32> {
    extreme_filter(weights, width, height, radius, true)
}

pub(crate) fn erode_weight_map(
    weights: &[f32],
    width: usize,
    height: usize,
    radius: usize,
) -> Vec<f32> {
    extreme_filter(weights, width, height, radius, false)
}

fn finite_clamp(value: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        0.0
    }
}

fn finite_weight(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn extreme_filter(
    weights: &[f32],
    width: usize,
    height: usize,
    radius: usize,
    maximum: bool,
) -> Vec<f32> {
    if radius == 0 || width == 0 || height == 0 || width * height != weights.len() {
        return weights.to_vec();
    }

    let horizontal = filter_rows(weights, width, radius, maximum);
    let transposed = transpose(&horizontal, width, height);
    drop(horizontal);
    let vertical = filter_rows(&transposed, height, radius, maximum);
    drop(transposed);
    transpose(&vertical, height, width)
}

fn filter_rows(weights: &[f32], row_width: usize, radius: usize, maximum: bool) -> Vec<f32> {
    let mut output = vec![0.0; weights.len()];
    output
        .par_chunks_mut(row_width)
        .zip(weights.par_chunks(row_width))
        .for_each(|(destination, source)| sliding_extreme(source, destination, radius, maximum));
    output
}

fn transpose(weights: &[f32], width: usize, height: usize) -> Vec<f32> {
    let mut transposed = vec![0.0; weights.len()];
    transposed
        .par_chunks_mut(height)
        .enumerate()
        .for_each(|(x, column)| {
            for (y, destination) in column.iter_mut().enumerate() {
                *destination = weights[y * width + x];
            }
        });
    transposed
}

fn sliding_extreme(source: &[f32], destination: &mut [f32], radius: usize, maximum: bool) {
    let radius = radius.min(source.len());
    let window = radius * 2 + 1;
    let mut candidates = VecDeque::with_capacity(window);

    for padded_index in 0..source.len() + radius * 2 {
        while candidates
            .front()
            .is_some_and(|&(index, _)| index + window <= padded_index)
        {
            candidates.pop_front();
        }

        let source_index = padded_index.saturating_sub(radius).min(source.len() - 1);
        let value = finite_weight(source[source_index]);
        while candidates.back().is_some_and(|&(_, candidate)| {
            if maximum {
                candidate <= value
            } else {
                candidate >= value
            }
        }) {
            candidates.pop_back();
        }
        candidates.push_back((padded_index, value));

        if padded_index + 1 >= window {
            destination[padded_index + 1 - window] = candidates.front().unwrap().1;
        }
    }
}
