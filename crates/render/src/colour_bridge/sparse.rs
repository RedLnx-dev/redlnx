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
// The fewest controls that keep the picture. The target's sliders are read as
// the edit: a control moved only to shave a little off the colour difference
// reads as an edit nobody made, and a round trip spreads it further. So every
// control starts where the target has it (its default when the set is
// untouched, the user's value when it is occupied) and the controls are freed
// one at a time, by orthogonal matching pursuit: the held controls are ranked
// by the gain the linear model predicts for each when freed with the free ones
// re-solved, and the best is freed when the free controls, solved together
// (`fit`), then lower the cost by more than its bar. The picture difference
// lies on the colours the edit moves, so the controls that lower it are those
// whose hues cover them; one that reaches only colours the edit left alone
// raises the cost and is never freed. Controls that reshape a Colorist sector
// (Range) or reach every colour (the Colorist's Saturation and Depth, the
// Calibration primaries) are tried only once the others are settled, against
// a higher bar. Last, a freed control that later ones made redundant goes
// back to its start.

use redlnx_common::DevelopSettings;

use super::fit::{Goal, Point, Problem, Space};
use crate::operators::pipeline_core::bayer_ca::solve_linear;

/// Share of the edit's cost, the picture difference before any solve, that a
/// control must take off to be freed. Measured on reference renders: at this
/// share the picture stays within a mean ΔE00 of 0.12 of a solve that moves
/// every control, with a handful of controls moved instead of all of them.
const SHARE: f64 = 0.002;
/// How many times the bar a late control must take off: it changes where the
/// other controls reach, or moves colours the edit left alone, so a sliver of
/// picture does not pay for it.
const LATE_BAR: f64 = 3.0;
/// The best-ranked controls tried at each round: the linear ranking can
/// misjudge a hue turn, a bound or a whole-number step.
const TRIES: usize = 3;

/// The least gain that frees a control: `SHARE` of the cost of `base` with
/// the space at its start, which is what the edit moves on the samples.
pub(super) fn bar(base: &DevelopSettings, space: &Space, goal: &Goal) -> f64 {
    let problem = Problem { base, space, goal };
    SHARE * problem.at(&space.start).cost
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The held controls, by the gain each is predicted to bring when freed, the
/// free ones re-solved with it: its slope squared over the part of its column
/// the free columns cannot reproduce. Best first, as indices into `held`.
fn ranked(best: &Point, free: &[Vec<f64>], held: &[Vec<f64>]) -> Vec<(f64, usize)> {
    let n = free.len();
    let gram: Vec<f64> = (0..n * n)
        .map(|i| dot(&free[i / n], &free[i % n]))
        .collect();
    let mut out: Vec<(f64, usize)> = held
        .iter()
        .enumerate()
        .filter_map(|(k, column)| {
            let cross: Vec<f64> = free.iter().map(|f| dot(f, column)).collect();
            let explained = if n == 0 {
                0.0
            } else {
                dot(&solve_linear(gram.clone(), cross.clone(), n)?, &cross)
            };
            let rest = dot(column, column) - explained;
            let slope = best.slope(column);
            (rest > 0.0).then(|| (slope * slope / rest, k))
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out
}

/// `base` with the fewest of the space's controls moved toward the goal; a
/// control is freed only for a gain above `bar`, or `LATE_BAR` times it.
pub(super) fn solve(
    base: &DevelopSettings,
    space: &Space,
    goal: &Goal,
    bar: f64,
) -> DevelopSettings {
    let problem = Problem { base, space, goal };
    let bar_of = |j: usize| if space.late[j] { bar * LATE_BAR } else { bar };
    let mut best = problem.at(&space.start);
    let mut free: Vec<usize> = Vec::new();
    for late in [false, true] {
        loop {
            let held: Vec<usize> = (0..space.start.len())
                .filter(|&j| space.late[j] == late && !free.contains(&j))
                .collect();
            let all: Vec<usize> = free.iter().chain(&held).copied().collect();
            let columns = problem.columns(&best, &all);
            let (free_columns, held_columns) = columns.split_at(free.len());
            let mut freed = None;
            for (predicted, k) in ranked(&best, free_columns, held_columns)
                .into_iter()
                .take(TRIES)
            {
                let j = held[k];
                if predicted <= bar_of(j) {
                    break;
                }
                let mut with = free.clone();
                with.push(j);
                let trial = problem.levenberg(best.clone(), &with);
                if best.cost - trial.cost > bar_of(j) {
                    freed = Some((with, trial));
                    break;
                }
            }
            let Some((with, trial)) = freed else {
                break;
            };
            free = with;
            best = trial;
        }
    }
    let freed = free.len();
    free.retain(|&j| {
        let mut values = best.values.clone();
        values[j] = space.start[j];
        let trial = problem.at(&values);
        let keep = trial.cost - best.cost > bar_of(j);
        if !keep {
            best = trial;
        }
        keep
    });
    if free.len() < freed {
        best = problem.levenberg(best, &free);
    }
    problem.polish(best, &free).develop
}
