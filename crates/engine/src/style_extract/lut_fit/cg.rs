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
// Conjugate gradient for the lattice-regression normal equations
// (lut_fit). One shared SPD operator A is applied to the three
// right-hand sides at once — the R/G/B node deltas — so the expensive
// matvec sweep is amortised across channels. All vector arithmetic is
// componentwise per channel; each channel carries its own alpha/beta
// and converges independently (a converged channel freezes while the
// others continue).
//
// Plain CG without a dependency, x0 = 0, f64 throughout: 3 * size^3
// unknowns is a few hundred KB, so the precision costs nothing and the
// solve stays within seconds.

/// One per-channel triple (R, G, B) — the element type of every solver
/// vector.
pub(crate) type Vec3 = [f64; 3];

pub(crate) struct CgOutcome {
    /// The solution, one `Vec3` per lattice node.
    pub x: Vec<Vec3>,
    /// Iterations actually run.
    pub iterations: usize,
    /// max over channels of ||r|| / ||b|| at exit (0 for an all-zero RHS).
    pub relative_residual: f64,
}

/// Solve `A x = b` for SPD `A` (given as a matvec closure writing into a
/// caller-owned buffer), three channels simultaneously, starting from
/// `x0 = 0`. Stops when every channel's relative residual is within
/// `tolerance` or after `max_iters`.
pub(crate) fn conjugate_gradient<F>(
    apply_a: F,
    b: &[Vec3],
    max_iters: usize,
    tolerance: f64,
) -> CgOutcome
where
    F: Fn(&[Vec3], &mut [Vec3]),
{
    let n = b.len();
    let mut x = vec![[0.0; 3]; n];
    let mut r = b.to_vec();
    let mut p = b.to_vec();
    let mut ap = vec![[0.0; 3]; n];

    let b_norm2 = dot(b, b);
    let mut rs = b_norm2;
    let mut iterations = 0;

    for _ in 0..max_iters {
        if converged(&rs, &b_norm2, tolerance) {
            break;
        }
        iterations += 1;

        apply_a(&p, &mut ap);
        let pap = dot(&p, &ap);
        let mut alpha = [0.0; 3];
        for c in 0..3 {
            // A frozen channel (zero RHS / already converged / degenerate
            // curvature) takes no step instead of dividing by ~0.
            if rs[c] > 0.0 && pap[c] > 0.0 {
                alpha[c] = rs[c] / pap[c];
            }
        }
        for i in 0..n {
            for c in 0..3 {
                x[i][c] += alpha[c] * p[i][c];
                r[i][c] -= alpha[c] * ap[i][c];
            }
        }

        let rs_new = dot(&r, &r);
        let mut beta = [0.0; 3];
        for c in 0..3 {
            if rs[c] > 0.0 {
                beta[c] = rs_new[c] / rs[c];
            }
        }
        for i in 0..n {
            for c in 0..3 {
                p[i][c] = r[i][c] + beta[c] * p[i][c];
            }
        }
        rs = rs_new;
    }

    CgOutcome {
        x,
        iterations,
        relative_residual: relative_residual(&rs, &b_norm2),
    }
}

/// Per-channel dot product `sum_i u[i][c] * v[i][c]`.
fn dot(u: &[Vec3], v: &[Vec3]) -> Vec3 {
    let mut acc = [0.0; 3];
    for (a, b) in u.iter().zip(v) {
        for c in 0..3 {
            acc[c] += a[c] * b[c];
        }
    }
    acc
}

fn converged(rs: &Vec3, b_norm2: &Vec3, tolerance: f64) -> bool {
    (0..3).all(|c| b_norm2[c] == 0.0 || rs[c] <= tolerance * tolerance * b_norm2[c])
}

fn relative_residual(rs: &Vec3, b_norm2: &Vec3) -> f64 {
    (0..3)
        .filter(|&c| b_norm2[c] > 0.0)
        .map(|c| (rs[c] / b_norm2[c]).sqrt())
        .fold(0.0, f64::max)
}
