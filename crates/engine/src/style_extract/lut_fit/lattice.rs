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
// Lattice-regression problem assembly for lut_fit: the trilinear data
// term over pre-aggregated points, a 6-neighbour graph-Laplacian
// smoothness term, and a support-scaled identity ridge — exposed as the
// SPD matvec + RHS the conjugate-gradient solver consumes.
//
// Delta formulation: the unknowns are per-node deviations from the
// identity lattice. Trilinear interpolation reproduces the identity
// exactly, so the residual `target - input` is what the delta must
// explain. Smoothing the delta gives an identity LUT zero penalty, and
// the identity ridge pulls unsupported nodes to delta = 0: where the
// data has no pixels, the LUT does nothing.
//
// Normal equations (same SPD operator for all three channels):
//   A d = (Σ_p w_p t_p t_pᵀ  +  λ_s L  +  diag(a_j)) d
//   b   =  Σ_p w_p t_p (target_p - input_p)
// where t_p are the 8 trilinear weights of point p's interpolation
// cell, L is the 6-neighbour graph Laplacian (Dirichlet energy on the
// delta field), and a_j = λ_i * S0 / (S0 + S_j) is the identity ridge,
// fading smoothly from λ_i on zero-support nodes to ~0 where the data
// mass S_j = Σ_p w_p t_pj is large. a_j > 0 everywhere, so A is
// strictly SPD even on the Laplacian's constant nullspace.
//
// The matvec is matrix-free and race-free in parallel: a gather pass
// over points (d_p = w_p * t_p·x), then a pass over nodes that pulls
// from each node's ≤8 incident interpolation cells via a CSR cell →
// point index built once at assembly.

use rayon::prelude::*;

use super::cg::Vec3;

/// One pre-aggregated, weighted data point (built by the binning in
/// `lut_fit::fit_lut_report`): a robust (input, target) pair plus the
/// inlier mass it stands for.
pub(crate) struct FitPoint {
    pub input: [f32; 3],
    pub target: [f32; 3],
    pub weight: f64,
}

/// Support mass below which a node counts as unsupported (diagnostics
/// only; the ridge fades continuously).
const SUPPORT_EPS: f64 = 1e-6;

pub(crate) struct LatticeProblem {
    size: usize,
    lambda_smooth: f64,
    /// Per-node identity-ridge weight a_j.
    ridge: Vec<f64>,
    /// Aggregated points, sorted by interpolation cell.
    weight: Vec<f64>,
    tri: Vec<[f64; 8]>,
    cell: Vec<usize>,
    /// CSR: cell -> range into the point arrays. Cells are the
    /// (size-1)^3 trilinear interpolation cells, not the binning grid.
    cell_start: Vec<usize>,
    rhs: Vec<Vec3>,
    /// Nodes with data mass above `SUPPORT_EPS` (diagnostic).
    nodes_supported: usize,
}

impl LatticeProblem {
    /// Assemble the normal equations from aggregated points.
    /// `identity_support_scale` is S0: the data mass (pixels of
    /// evidence) at which the identity pull has faded to λ_i/2.
    pub(crate) fn new(
        points: &[FitPoint],
        size: usize,
        lambda_smooth: f64,
        lambda_identity: f64,
        identity_support_scale: f64,
    ) -> Self {
        let n_nodes = size * size * size;
        let n_cells = (size - 1).pow(3);

        // Per-point trilinear geometry + counting-sort by cell (CSR).
        let geom: Vec<(usize, [usize; 8], [f64; 8])> = points
            .iter()
            .map(|p| cell_and_weights(p.input, size))
            .collect();
        let mut cell_count = vec![0usize; n_cells];
        for (cell, _, _) in &geom {
            cell_count[*cell] += 1;
        }
        let mut cell_start = vec![0usize; n_cells + 1];
        for c in 0..n_cells {
            cell_start[c + 1] = cell_start[c] + cell_count[c];
        }
        let mut cursor = cell_start.clone();
        let mut weight = vec![0.0; points.len()];
        let mut tri = vec![[0.0; 8]; points.len()];
        let mut cell_of = vec![0usize; points.len()];
        let mut rhs = vec![[0.0; 3]; n_nodes];
        let mut support = vec![0.0f64; n_nodes];
        for (p, (cell, corners, t)) in points.iter().zip(&geom) {
            let slot = cursor[*cell];
            cursor[*cell] += 1;
            weight[slot] = p.weight;
            tri[slot] = *t;
            cell_of[slot] = *cell;
            // RHS + support scatter (sequential, so no races).
            for (corner, tw) in corners.iter().zip(t) {
                let wt = p.weight * tw;
                support[*corner] += wt;
                for (c, acc) in rhs[*corner].iter_mut().enumerate() {
                    *acc += wt * (p.target[c] - p.input[c]) as f64;
                }
            }
        }

        let nodes_supported = support.iter().filter(|&&s| s > SUPPORT_EPS).count();
        let ridge = support
            .iter()
            .map(|&s| lambda_identity * identity_support_scale / (identity_support_scale + s))
            .collect();

        Self {
            size,
            lambda_smooth,
            ridge,
            weight,
            tri,
            cell: cell_of,
            cell_start,
            rhs,
            nodes_supported,
        }
    }

    pub(crate) fn rhs(&self) -> &[Vec3] {
        &self.rhs
    }

    pub(crate) fn nodes_supported(&self) -> usize {
        self.nodes_supported
    }

    /// `out = A x` — the SPD normal-equations operator, all three
    /// channels at once.
    pub(crate) fn apply(&self, x: &[Vec3], out: &mut [Vec3]) {
        let n = self.size;
        let nn = n * n;
        let cells_per_axis = n - 1;

        // Gather pass: d_p = w_p * (t_p · x) over point p's cell corners.
        let mut point_dot = vec![[0.0f64; 3]; self.weight.len()];
        point_dot.par_iter_mut().enumerate().for_each(|(slot, d)| {
            let corners = corner_nodes(self.cell[slot], n);
            let t = &self.tri[slot];
            let mut acc = [0.0f64; 3];
            for (corner, tw) in corners.iter().zip(t) {
                for c in 0..3 {
                    acc[c] += tw * x[*corner][c];
                }
            }
            for c in 0..3 {
                d[c] = self.weight[slot] * acc[c];
            }
        });

        // Node pass: data scatter (pull from ≤8 incident cells) +
        // Laplacian + identity ridge. One task per node: race-free.
        out.par_iter_mut().enumerate().for_each(|(j, o)| {
            let (r, g, b) = (j % n, (j / n) % n, j / nn);
            let mut acc = [0.0f64; 3];

            // Data term: cells having node j as a corner.
            for db in 0..2usize {
                let Some(cb) = b.checked_sub(db).filter(|&v| v < cells_per_axis) else {
                    continue;
                };
                for dg in 0..2usize {
                    let Some(cg) = g.checked_sub(dg).filter(|&v| v < cells_per_axis) else {
                        continue;
                    };
                    for dr in 0..2usize {
                        let Some(cr) = r.checked_sub(dr).filter(|&v| v < cells_per_axis) else {
                            continue;
                        };
                        let cell = cr + cg * cells_per_axis + cb * cells_per_axis * cells_per_axis;
                        let corner = dr + 2 * dg + 4 * db;
                        let slots = self.cell_start[cell]..self.cell_start[cell + 1];
                        for (t, d) in self.tri[slots.clone()].iter().zip(&point_dot[slots]) {
                            let tw = t[corner];
                            for c in 0..3 {
                                acc[c] += tw * d[c];
                            }
                        }
                    }
                }
            }

            // Graph Laplacian (6-neighbour): deg * x_j - sum of neighbours.
            let mut degree = 0.0f64;
            let mut nb_sum = [0.0f64; 3];
            let mut add = |k: usize| {
                degree += 1.0;
                for c in 0..3 {
                    nb_sum[c] += x[k][c];
                }
            };
            if r > 0 {
                add(j - 1);
            }
            if r + 1 < n {
                add(j + 1);
            }
            if g > 0 {
                add(j - n);
            }
            if g + 1 < n {
                add(j + n);
            }
            if b > 0 {
                add(j - nn);
            }
            if b + 1 < n {
                add(j + nn);
            }

            for c in 0..3 {
                o[c] = acc[c]
                    + self.lambda_smooth * (degree * x[j][c] - nb_sum[c])
                    + self.ridge[j] * x[j][c];
            }
        });
    }
}

/// Interpolation cell + the 8 corner node ids + trilinear weights for an
/// input in [0,1]^3, with the lower-corner/clamp convention of
/// `render::operators::lut3d::apply`, so the fit optimises the runtime's
/// interpolation.
fn cell_and_weights(input: [f32; 3], size: usize) -> (usize, [usize; 8], [f64; 8]) {
    let n = size;
    let last = (n - 1) as f32;
    let mut i0 = [0usize; 3];
    let mut frac = [0.0f64; 3];
    for c in 0..3 {
        let f = input[c].clamp(0.0, 1.0) * last;
        let lo = (f.floor() as usize).min(n - 2);
        i0[c] = lo;
        frac[c] = (f - lo as f32) as f64;
    }
    let cells_per_axis = n - 1;
    let cell = i0[0] + i0[1] * cells_per_axis + i0[2] * cells_per_axis * cells_per_axis;
    let (corners, weights) = corner_nodes_and_weights(cell, n, frac);
    (cell, corners, weights)
}

/// The 8 node ids at the corners of `cell`, in `dr + 2*dg + 4*db` order
/// (must match the corner indexing in `LatticeProblem::apply`).
fn corner_nodes(cell: usize, size: usize) -> [usize; 8] {
    let cells_per_axis = size - 1;
    let cr = cell % cells_per_axis;
    let cg = (cell / cells_per_axis) % cells_per_axis;
    let cb = cell / (cells_per_axis * cells_per_axis);
    let base = cr + cg * size + cb * size * size;
    let mut out = [0usize; 8];
    for (k, slot) in out.iter_mut().enumerate() {
        let (dr, dg, db) = (k & 1, (k >> 1) & 1, (k >> 2) & 1);
        *slot = base + dr + dg * size + db * size * size;
    }
    out
}

fn corner_nodes_and_weights(cell: usize, size: usize, frac: [f64; 3]) -> ([usize; 8], [f64; 8]) {
    let corners = corner_nodes(cell, size);
    let mut weights = [0.0f64; 8];
    for (k, w) in weights.iter_mut().enumerate() {
        let (dr, dg, db) = (k & 1, (k >> 1) & 1, (k >> 2) & 1);
        let wr = if dr == 1 { frac[0] } else { 1.0 - frac[0] };
        let wg = if dg == 1 { frac[1] } else { 1.0 - frac[1] };
        let wb = if db == 1 { frac[2] } else { 1.0 - frac[2] };
        *w = wr * wg * wb;
    }
    (corners, weights)
}
