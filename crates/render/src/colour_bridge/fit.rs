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
// Levenberg-Marquardt on some of a target mode's controls: the values whose
// picture of the samples is closest, in CIE94 (`metric`), to the source
// picture. The Jacobian is taken by finite differences through the operators
// themselves, so the solve knows nothing of their constants. Bounds and
// whole-number controls are the space's own: every candidate goes through its
// `write`, which stores what the controls can hold, and whole-number controls
// get a last pass of unit steps, where the linear model stops seeing a gain.
// Which controls move is `sparse`'s choice; the others stay at their start.

use rayon::prelude::*;
use redlnx_common::DevelopSettings;

use super::evaluate::picture;
use super::metric::{components, lab};
use super::samples::Sample;
use crate::operators::pipeline_core::bayer_ca::solve_linear;

const MAX_ITERATIONS: usize = 40;
const MAX_POLISH_SWEEPS: usize = 2;
/// An iteration that lowers the cost by less than this share ends the solve:
/// past it the picture no longer changes, only the values drift.
const MIN_GAIN: f64 = 1e-3;
/// Each control is held to its start, its default in an untouched set, by a
/// pull worth ΔE94 0.2 on every sample per 100 units of travel. It decides
/// where the picture barely does: a control the samples hardly see stays
/// where it was, and one that would run to its bound for a sliver of picture
/// stops short. A pull to the default in an occupied set would rewrite the
/// user's values, so the start it is.
const TETHER: f32 = 2e-3;

/// The controls a solve moves.
pub(super) struct Space<'a> {
    /// The develop's current values, in the controls' own units.
    pub start: Vec<f32>,
    /// Finite-difference step of each control; whole-number controls move by
    /// whole steps.
    pub step: Vec<f32>,
    pub whole: Vec<bool>,
    /// Controls `sparse` frees only once the others are settled.
    pub late: Vec<bool>,
    /// Stores values in a develop as its controls hold them, bounded and
    /// rounded, and returns what it stored.
    pub write: &'a (dyn Fn(&mut DevelopSettings, &[f32]) -> Vec<f32> + Sync),
}

#[derive(Clone)]
pub(super) struct Point {
    pub develop: DevelopSettings,
    pub values: Vec<f32>,
    residuals: Vec<f32>,
    /// Squared colour differences, weighted, plus each control's pull.
    pub cost: f64,
}

impl Point {
    /// Half the cost's derivative along a column.
    pub fn slope(&self, column: &[f64]) -> f64 {
        column
            .iter()
            .zip(&self.residuals)
            .map(|(&a, &r)| a * f64::from(r))
            .sum()
    }
}

/// What a solve matches: `reference`, the CIELAB of the source picture of
/// `samples`.
pub(super) struct Goal<'a> {
    pub samples: &'a [Sample],
    pub reference: &'a [[f32; 3]],
}

/// The space's controls on `base`, matched to the goal.
pub(super) struct Problem<'a> {
    pub base: &'a DevelopSettings,
    pub space: &'a Space<'a>,
    pub goal: &'a Goal<'a>,
}

impl Problem<'_> {
    pub fn at(&self, values: &[f32]) -> Point {
        let mut develop = self.base.clone();
        let values = (self.space.write)(&mut develop, values);
        let samples = self.goal.samples;
        let pull = TETHER * (samples.len() as f32).sqrt();
        let residuals: Vec<f32> = lab(&picture(&develop, samples))
            .into_iter()
            .zip(self.goal.reference)
            .zip(samples)
            .flat_map(|((got, &want), sample)| components(want, got).map(|c| c * sample.weight))
            .chain(
                values
                    .iter()
                    .zip(&self.space.start)
                    .map(|(v, s)| pull * (v - s)),
            )
            .collect();
        let cost = residuals.iter().map(|&r| f64::from(r) * f64::from(r)).sum();
        Point {
            develop,
            values,
            residuals,
            cost,
        }
    }

    /// The column of each of `controls` at `best`, by a forward step, or a
    /// backward one at the upper bound.
    pub fn columns(&self, best: &Point, controls: &[usize]) -> Vec<Vec<f64>> {
        let step = &self.space.step;
        controls
            .par_iter()
            .map(|&j| {
                let mut probe = best.values.clone();
                probe[j] += step[j];
                let mut moved = self.at(&probe);
                if moved.values[j] == best.values[j] {
                    probe[j] = best.values[j] - step[j];
                    moved = self.at(&probe);
                }
                let h = f64::from(moved.values[j] - best.values[j]);
                if h == 0.0 {
                    return vec![0.0; best.residuals.len()];
                }
                moved
                    .residuals
                    .iter()
                    .zip(&best.residuals)
                    .map(|(&a, &b)| f64::from(a - b) / h)
                    .collect()
            })
            .collect()
    }

    /// The `free` controls moved together from `best`, the others held.
    pub fn levenberg(&self, mut best: Point, free: &[usize]) -> Point {
        let n = free.len();
        if n == 0 {
            return best;
        }
        let mut damping = 1e-3_f64;
        for _ in 0..MAX_ITERATIONS {
            let columns = self.columns(&best, free);
            let gradient: Vec<f64> = columns.iter().map(|column| best.slope(column)).collect();
            let mut normal = vec![0.0_f64; n * n];
            for (j, first) in columns.iter().enumerate() {
                for (k, second) in columns.iter().enumerate().take(j + 1) {
                    let dot: f64 = first.iter().zip(second).map(|(a, b)| a * b).sum();
                    normal[j * n + k] = dot;
                    normal[k * n + j] = dot;
                }
            }
            let mut accepted = false;
            while damping < 1e8 {
                let mut damped = normal.clone();
                for j in 0..n {
                    damped[j * n + j] = normal[j * n + j] * (1.0 + damping) + 1e-12;
                }
                let Some(step) = solve_linear(damped, gradient.iter().map(|g| -g).collect(), n)
                else {
                    damping *= 4.0;
                    continue;
                };
                let mut candidate = best.values.clone();
                for (&j, &d) in free.iter().zip(&step) {
                    candidate[j] += d as f32;
                }
                let trial = self.at(&candidate);
                if trial.values == best.values {
                    break;
                }
                if trial.cost < best.cost {
                    let gain = (best.cost - trial.cost) / best.cost.max(f64::MIN_POSITIVE);
                    best = trial;
                    damping = (damping / 3.0).max(1e-9);
                    accepted = gain > MIN_GAIN;
                    break;
                }
                damping *= 4.0;
            }
            if !accepted {
                break;
            }
        }
        best
    }

    /// Unit steps on the free whole-number controls while one lowers the cost.
    pub fn polish(&self, mut best: Point, free: &[usize]) -> Point {
        for _ in 0..MAX_POLISH_SWEEPS {
            let mut moved = false;
            for &j in free.iter().filter(|&&j| self.space.whole[j]) {
                for direction in [-1.0, 1.0] {
                    let mut probe = best.values.clone();
                    probe[j] += direction * self.space.step[j];
                    let trial = self.at(&probe);
                    if trial.values != best.values && trial.cost < best.cost {
                        best = trial;
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        best
    }
}
