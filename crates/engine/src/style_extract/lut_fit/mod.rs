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
// Capture-path LUT fitter: a 3D LUT fitted from per-pixel (input, target)
// pairs (neutral render -> the photographer's edit of the same image), so it
// can express per-hue moves the distributional bake (transfer.rs + lut.rs,
// the thin-group fallback) cannot. Group-agnostic: it takes pairs only.
//
// Domain: display-linear sRGB in [0,1], the space the runtime applies LUTs
// in (post tone-map and Rec.2020->sRGB, pre-OETF: mood_look.rs ->
// render_from_base -> to_srgb_output).
//
// Stages:
//   1. here    — robust pre-aggregation: bins BINS_PER_CELL_AXIS times finer
//                than the lattice, per-bin median + ΔE-gated inlier mean
//                (drops local edits a global LUT cannot represent), weight =
//                inlier count; at most (2*(size-1))^3 points.
//   2. lattice — normal equations: trilinear data term + 6-neighbour
//                Laplacian smoothness + support-scaled identity ridge, in
//                delta-from-identity space.
//   3. cg      — 3-RHS conjugate gradient.

mod cg;
mod lattice;

use rayon::prelude::*;
use redlnx_render::oklab::linear_srgb_to_oklab;
use redlnx_render::{LinearImage, Lut3D, apply_3d_lut};

use lattice::FitPoint;

/// A (input, target) pixel pair in display-linear sRGB [0,1].
pub type PixelPair = ([f32; 3], [f32; 3]);

/// Minimum pairs for a capture fit; below it the caller uses the
/// distributional bake. One 256px thumb gives ~40-65k pairs.
pub const MIN_PAIRS: usize = 10_000;

/// Smoothness weight λ_s (Dirichlet energy on the delta field) in pixels of
/// evidence per lattice edge. Point weights stay raw inlier counts, so a bin
/// of hundreds of pixels outvotes the smoother ~100:1 and a 1-2 pixel bin is
/// ironed out; normalising the weights would break that.
pub const DEFAULT_LAMBDA_SMOOTH: f32 = 4.0;

/// Identity-ridge weight λ_i (pixel-evidence units): pull toward identity on
/// unsupported nodes. Decay length ~sqrt(λ_s/λ_i) ≈ 1.4 nodes, so the LUT
/// abstains quickly outside the observed gamut.
pub const DEFAULT_LAMBDA_IDENTITY: f32 = 2.0;

/// Data mass S0 (pixels of evidence) at which the identity ridge has
/// faded to λ_i/2: a_j = λ_i * S0 / (S0 + S_j). ~25 pixels on a node
/// halves the identity pull; real bins carry far more.
pub const IDENTITY_SUPPORT_SCALE: f64 = 25.0;

/// Per-bin outlier gate (ΔE OkLab from the channel-median target). Local
/// edits (masks, dodge/burn, healing) land past 0.10; the global grade does not.
pub const DEFAULT_OUTLIER_DELTA_E: f32 = 0.10;

/// CG iteration cap: a runaway guard; a 33^3 solve converges well under it.
pub const DEFAULT_MAX_CG_ITERS: usize = 400;

/// CG relative-residual convergence target (per channel).
pub const DEFAULT_CG_TOLERANCE: f64 = 1e-7;

/// Pre-aggregation bins per interpolation-cell axis. One bin collapses a cell
/// to a single point and leaves its 8 nodes to the regularizer, visibly wrong
/// in the shadows; two give up to 8 anchor points per cell.
pub const BINS_PER_CELL_AXIS: usize = 2;

/// Tunables for one fit. `Default` is the supported configuration; the fields
/// exist for robustness probes.
#[derive(Clone, Copy, Debug)]
pub struct FitOptions {
    pub lambda_smooth: f32,
    pub lambda_identity: f32,
    pub outlier_delta_e: f32,
    pub max_cg_iters: usize,
    pub cg_tolerance: f64,
}

impl Default for FitOptions {
    fn default() -> Self {
        Self {
            lambda_smooth: DEFAULT_LAMBDA_SMOOTH,
            lambda_identity: DEFAULT_LAMBDA_IDENTITY,
            outlier_delta_e: DEFAULT_OUTLIER_DELTA_E,
            max_cg_iters: DEFAULT_MAX_CG_ITERS,
            cg_tolerance: DEFAULT_CG_TOLERANCE,
        }
    }
}

/// The fitted LUT plus the honesty numbers (trim rate, support,
/// solver state) the reports and gates read.
#[derive(Clone, Debug)]
pub struct FitReport {
    pub lut: Lut3D,
    /// Pairs handed in.
    pub pairs_total: usize,
    /// Pairs dropped for non-finite components (corrupt decode etc.).
    pub pairs_nonfinite: usize,
    /// Pairs trimmed by the per-bin ΔE outlier gate.
    pub pairs_trimmed: usize,
    /// Pair mass dropped by the residual re-trim (bins whose pairs are all
    /// outliers, invisible to the per-bin median).
    pub pairs_refit_dropped: usize,
    /// Aggregated points fed to the solver (occupied bins).
    pub bins_occupied: usize,
    /// Lattice nodes with non-trivial data support.
    pub nodes_supported: usize,
    pub cg_iterations: usize,
    pub cg_relative_residual: f64,
}

impl FitReport {
    /// Total trimmed fraction of the finite pairs (per-bin gate +
    /// residual re-trim).
    pub fn trim_fraction(&self) -> f32 {
        let finite = self.pairs_total - self.pairs_nonfinite;
        if finite == 0 {
            return 0.0;
        }
        (self.pairs_trimmed + self.pairs_refit_dropped) as f32 / finite as f32
    }
}

/// Fit a `size`^3 LUT from per-pixel pairs (display-linear sRGB [0,1]). No
/// finite pairs yields the identity LUT (abstention, not an error).
pub fn fit_lut(pairs: &[PixelPair], size: usize, opts: &FitOptions) -> Lut3D {
    fit_lut_report(pairs, size, opts).lut
}

/// [`fit_lut`] plus the diagnostics report.
pub fn fit_lut_report(pairs: &[PixelPair], size: usize, opts: &FitOptions) -> FitReport {
    assert!((2..=256).contains(&size), "LUT size {size} out of 2..=256");

    let (points, agg) = aggregate_pairs(pairs, size, opts.outlier_delta_e);

    if points.is_empty() {
        return FitReport {
            lut: Lut3D::identity(size),
            pairs_total: pairs.len(),
            pairs_nonfinite: agg.nonfinite,
            pairs_trimmed: agg.trimmed,
            pairs_refit_dropped: 0,
            bins_occupied: 0,
            nodes_supported: 0,
            cg_iterations: 0,
            cg_relative_residual: 0.0,
        };
    }

    let first = solve_lattice(&points, size, opts);

    // Residual re-trim: a bin of only outliers is its own median. Drop points
    // beyond the outlier ΔE from the first fit and solve once more.
    let predicted = apply_lut_to_inputs(&first.lut, &points);
    let (kept, dropped): (Vec<_>, Vec<_>) = points
        .into_iter()
        .zip(predicted)
        .partition(|(p, pred)| delta_e_oklab(*pred, p.target) <= opts.outlier_delta_e);
    let refit_dropped: usize = dropped.iter().map(|(p, _)| p.weight as usize).sum();

    let outcome = if dropped.is_empty() || kept.is_empty() {
        first
    } else {
        let kept: Vec<FitPoint> = kept.into_iter().map(|(p, _)| p).collect();
        solve_lattice(&kept, size, opts)
    };

    FitReport {
        lut: outcome.lut,
        pairs_total: pairs.len(),
        pairs_nonfinite: agg.nonfinite,
        pairs_trimmed: agg.trimmed,
        pairs_refit_dropped: refit_dropped,
        bins_occupied: outcome.points_used,
        nodes_supported: outcome.nodes_supported,
        cg_iterations: outcome.cg_iterations,
        cg_relative_residual: outcome.cg_relative_residual,
    }
}

/// One lattice assembly + CG solve + LUT reconstruction.
struct SolveOutcome {
    lut: Lut3D,
    points_used: usize,
    nodes_supported: usize,
    cg_iterations: usize,
    cg_relative_residual: f64,
}

fn solve_lattice(points: &[FitPoint], size: usize, opts: &FitOptions) -> SolveOutcome {
    let problem = lattice::LatticeProblem::new(
        points,
        size,
        opts.lambda_smooth as f64,
        opts.lambda_identity as f64,
        IDENTITY_SUPPORT_SCALE,
    );
    let solved = cg::conjugate_gradient(
        |x, out| problem.apply(x, out),
        problem.rhs(),
        opts.max_cg_iters,
        opts.cg_tolerance,
    );

    // X = identity + delta. Outputs stay unclamped (Lut3D contract);
    // the fit's targets were in [0,1], so the prior keeps nodes sane.
    let mut lut = Lut3D::identity(size);
    for (node, delta) in lut.data.iter_mut().zip(&solved.x) {
        for c in 0..3 {
            node[c] += delta[c] as f32;
        }
    }

    SolveOutcome {
        lut,
        points_used: points.len(),
        nodes_supported: problem.nodes_supported(),
        cg_iterations: solved.iterations,
        cg_relative_residual: solved.relative_residual,
    }
}

/// The fitted map evaluated at each point's input, clamped to the
/// gate's [0,1] comparison domain.
fn apply_lut_to_inputs(lut: &Lut3D, points: &[FitPoint]) -> Vec<[f32; 3]> {
    let inputs: Vec<[f32; 3]> = points.iter().map(|p| p.input).collect();
    apply_lut(lut, &inputs).into_iter().map(clamp01).collect()
}

/// ΔE: Euclidean distance in OkLab between two display-linear sRGB colours.
pub fn delta_e_oklab(x: [f32; 3], y: [f32; 3]) -> f32 {
    let a = linear_srgb_to_oklab(x[0], x[1], x[2]);
    let b = linear_srgb_to_oklab(y[0], y[1], y[2]);
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// (p50, p95) of ΔE OkLab between two equal-length pixel sets; empty is (0, 0).
pub fn delta_e_percentiles(got: &[[f32; 3]], want: &[[f32; 3]]) -> (f32, f32) {
    if got.is_empty() || want.is_empty() {
        return (0.0, 0.0);
    }
    let mut de: Vec<f32> = got
        .iter()
        .zip(want)
        .map(|(g, w)| delta_e_oklab(*g, *w))
        .collect();
    de.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |q: f32| de[((q * (de.len() - 1) as f32).round() as usize).min(de.len() - 1)];
    (pick(0.50), pick(0.95))
}

/// Apply `lut` through the runtime trilinear (`apply_3d_lut`).
pub fn apply_lut(lut: &Lut3D, pixels: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut img = LinearImage {
        width: pixels.len() as u32,
        height: 1,
        pixels: pixels.to_vec(),
    };
    apply_3d_lut(&mut img, lut);
    img.pixels
}

/// Counters out of [`aggregate_pairs`].
struct AggregateStats {
    nonfinite: usize,
    trimmed: usize,
}

/// Bin pairs [`BINS_PER_CELL_AXIS`]x finer than the cells, gate outliers by ΔE
/// from the channel-median target, average the inliers. Weight = inlier count.
fn aggregate_pairs(
    pairs: &[PixelPair],
    size: usize,
    outlier_delta_e: f32,
) -> (Vec<FitPoint>, AggregateStats) {
    let k = (size - 1) * BINS_PER_CELL_AXIS; // binning grid side
    let n_bins = k * k * k;

    // Counting-sort pair indices by bin (CSR) — sequential, memcpy-speed.
    let mut nonfinite = 0usize;
    let bin_of: Vec<Option<usize>> = pairs
        .iter()
        .map(|(input, target)| {
            let finite = input.iter().chain(target).all(|v| v.is_finite());
            if !finite {
                nonfinite += 1;
                return None;
            }
            let mut id = 0usize;
            for c in (0..3).rev() {
                let axis = ((input[c].clamp(0.0, 1.0) * k as f32) as usize).min(k - 1);
                id = id * k + axis;
            }
            Some(id)
        })
        .collect();
    let mut count = vec![0usize; n_bins];
    for id in bin_of.iter().flatten() {
        count[*id] += 1;
    }
    let mut start = vec![0usize; n_bins + 1];
    for b in 0..n_bins {
        start[b + 1] = start[b] + count[b];
    }
    let mut slots = vec![0u32; pairs.len() - nonfinite];
    let mut cursor = start.clone();
    for (i, id) in bin_of.iter().enumerate() {
        if let Some(id) = id {
            slots[cursor[*id]] = i as u32;
            cursor[*id] += 1;
        }
    }

    // Per occupied bin (parallel): median target -> ΔE gate -> inlier
    // means. Returns (point, trimmed_count) per bin.
    let occupied: Vec<usize> = (0..n_bins).filter(|&b| count[b] > 0).collect();
    let reduced: Vec<(FitPoint, usize)> = occupied
        .par_iter()
        .map(|&b| reduce_bin(pairs, &slots[start[b]..start[b + 1]], outlier_delta_e))
        .collect();

    let trimmed = reduced.iter().map(|(_, t)| t).sum();
    // Raw inlier counts: the λ constants are declared in these units.
    let points: Vec<FitPoint> = reduced.into_iter().map(|(p, _)| p).collect();

    (points, AggregateStats { nonfinite, trimmed })
}

/// Reduce one bin to a weighted point: trim targets beyond `outlier_delta_e`
/// from the channel median, average the rest. If the gate rejects everything
/// (bimodal bin), fall back to the median with full weight.
fn reduce_bin(pairs: &[PixelPair], slots: &[u32], outlier_delta_e: f32) -> (FitPoint, usize) {
    let median = channel_median_target(pairs, slots);

    let mut sum_in = [0.0f64; 3];
    let mut sum_tg = [0.0f64; 3];
    let mut inliers = 0usize;
    for &slot in slots {
        let (input, target) = pairs[slot as usize];
        if delta_e_oklab(clamp01(target), clamp01(median)) > outlier_delta_e {
            continue;
        }
        for c in 0..3 {
            sum_in[c] += input[c] as f64;
            sum_tg[c] += target[c] as f64;
        }
        inliers += 1;
    }

    if inliers == 0 {
        let mut sum_in = [0.0f64; 3];
        for &slot in slots {
            let (input, _) = pairs[slot as usize];
            for c in 0..3 {
                sum_in[c] += input[c] as f64;
            }
        }
        let n = slots.len() as f64;
        let input = [
            (sum_in[0] / n) as f32,
            (sum_in[1] / n) as f32,
            (sum_in[2] / n) as f32,
        ];
        return (
            FitPoint {
                input: clamp01(input),
                target: clamp01(median),
                weight: slots.len() as f64,
            },
            0,
        );
    }

    let n = inliers as f64;
    let point = FitPoint {
        input: clamp01([
            (sum_in[0] / n) as f32,
            (sum_in[1] / n) as f32,
            (sum_in[2] / n) as f32,
        ]),
        target: clamp01([
            (sum_tg[0] / n) as f32,
            (sum_tg[1] / n) as f32,
            (sum_tg[2] / n) as f32,
        ]),
        weight: inliers as f64,
    };
    (point, slots.len() - inliers)
}

/// Per-channel median of the bin's targets — the robust centre the
/// outlier gate measures against.
fn channel_median_target(pairs: &[PixelPair], slots: &[u32]) -> [f32; 3] {
    let mut median = [0.0f32; 3];
    let mut channel = Vec::with_capacity(slots.len());
    for (c, m) in median.iter_mut().enumerate() {
        channel.clear();
        channel.extend(slots.iter().map(|&s| pairs[s as usize].1[c]));
        channel.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        *m = channel[channel.len() / 2];
    }
    median
}

pub(crate) fn clamp01(v: [f32; 3]) -> [f32; 3] {
    [
        v[0].clamp(0.0, 1.0),
        v[1].clamp(0.0, 1.0),
        v[2].clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod gates;
