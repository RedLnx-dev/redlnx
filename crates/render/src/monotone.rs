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
// Monotone cubic Hermite interpolation (Fritsch-Carlson slope limiter) over an
// ascending knot table, shared by the tone-curve LUT
// (`operators/curve/point_curves.rs`) and the dehaze calibration curve
// (`operators/basic/dehaze.rs`).
//
// Monotonicity matters more than smoothness: an unlimited cubic overshoots, and
// a dipping control curve makes the slider run backwards over part of its
// travel.

/// Fritsch-Carlson slopes, one per knot. `knots` must be ordered by ascending
/// input; a degenerate (non-increasing) span contributes a zero delta, which
/// the limiter then flattens.
pub(crate) fn monotone_slopes(knots: &[(f32, f32)]) -> Vec<f32> {
    let count = knots.len();
    if count < 2 {
        return vec![0.0; count];
    }

    let deltas: Vec<f32> = knots
        .windows(2)
        .map(|pair| {
            let dx = pair[1].0 - pair[0].0;
            if dx.abs() <= f32::EPSILON {
                0.0
            } else {
                (pair[1].1 - pair[0].1) / dx
            }
        })
        .collect();

    let mut slopes = vec![0.0; count];
    let last = count - 1;
    slopes[0] = deltas[0];
    slopes[last] = deltas[last - 1];

    for index in 1..last {
        slopes[index] = if deltas[index - 1] * deltas[index] <= 0.0 {
            0.0
        } else {
            0.5 * (deltas[index - 1] + deltas[index])
        };
    }

    for index in 0..last {
        if deltas[index].abs() <= f32::EPSILON {
            slopes[index] = 0.0;
            slopes[index + 1] = 0.0;
            continue;
        }
        let alpha = slopes[index] / deltas[index];
        let beta = slopes[index + 1] / deltas[index];
        let magnitude = alpha * alpha + beta * beta;
        if magnitude > 9.0 {
            let scale = 3.0 / magnitude.sqrt();
            slopes[index] = scale * alpha * deltas[index];
            slopes[index + 1] = scale * beta * deltas[index];
        }
    }

    slopes
}

/// Sample the monotone Hermite through `knots` at `x`, given the precomputed
/// [`monotone_slopes`]. Holds the border output flat outside the knot range.
pub(crate) fn interpolate_monotone(knots: &[(f32, f32)], slopes: &[f32], x: f32) -> f32 {
    let Some(&(first_x, first_y)) = knots.first() else {
        return x;
    };
    if x <= first_x {
        return first_y;
    }
    let last = knots.len() - 1;
    if x >= knots[last].0 {
        return knots[last].1;
    }

    let index = (0..last).rposition(|i| x >= knots[i].0).unwrap_or(0);
    let span = knots[index + 1].0 - knots[index].0;
    let t = (x - knots[index].0) / span;
    let t2 = t * t;
    let t3 = t2 * t;
    (2.0 * t3 - 3.0 * t2 + 1.0) * knots[index].1
        + (t3 - 2.0 * t2 + t) * span * slopes[index]
        + (-2.0 * t3 + 3.0 * t2) * knots[index + 1].1
        + (t3 - t2) * span * slopes[index + 1]
}
