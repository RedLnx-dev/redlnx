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

//! Robustness + abstention on the photometric signatures: medoid anchor,
//! MAD outlier gate (oracle E5), bimodality gap test on the principal axis
//! (oracle E6 — a variance criterion "separates" any uniform continuum,
//! which is exactly the spread set-match must fix; only a dominant empty
//! gap abstains).

use nalgebra::DMatrix;

use super::{
    OUTLIER_MAD_K, SPLIT_GAP_FRAC, SPLIT_GAP_RATIO, SPLIT_MIN_FRAC, SPLIT_MIN_N, SetPhotoStats,
};

/// Consistency constant of the MAD as a σ estimator (normal distribution).
const MAD_SIGMA: f64 = 1.4826;
const SIG_DIM: usize = 9;

fn signatures(stats: &[SetPhotoStats]) -> Vec<[f64; SIG_DIM]> {
    stats
        .iter()
        .map(|s| s.signature().map(|v| v as f64))
        .collect()
}

/// numpy-convention median: even length averages the two middles.
fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

fn l1(a: &[f64; SIG_DIM], b: &[f64; SIG_DIM]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum()
}

/// MAD-gated distance to the componentwise median signature. Outliers stay
/// IN the set (matched, capped) but are barred from anchor duty.
pub(super) fn outlier_mask(stats: &[SetPhotoStats]) -> Vec<bool> {
    let feats = signatures(stats);
    let mut med = [0.0f64; SIG_DIM];
    for (k, m) in med.iter_mut().enumerate() {
        let col: Vec<f64> = feats.iter().map(|f| f[k]).collect();
        *m = median(&col);
    }
    let d: Vec<f64> = feats.iter().map(|f| l1(f, &med)).collect();
    let dm = median(&d);
    let dev: Vec<f64> = d.iter().map(|v| (v - dm).abs()).collect();
    let mad = median(&dev);
    if mad < 1e-9 {
        return vec![false; stats.len()];
    }
    d.iter()
        .map(|v| (v - dm) / (MAD_SIGMA * mad) > OUTLIER_MAD_K as f64)
        .collect()
}

/// Anchor = the real photo minimizing total L1 signature distance to the
/// eligible photos (robust: one backlit outlier cannot drag it, and the
/// anchor always LOOKS natural). Candidates restricted to `eligible`.
pub(super) fn medoid(stats: &[SetPhotoStats], eligible: &[bool]) -> usize {
    let feats = signatures(stats);
    let cost = |i: usize| -> f64 {
        feats
            .iter()
            .enumerate()
            .filter(|(j, _)| eligible[*j])
            .map(|(_, b)| l1(&feats[i], b))
            .sum()
    };
    (0..stats.len())
        .filter(|&i| eligible[i])
        .min_by(|&i, &j| cost(i).total_cmp(&cost(j)))
        .unwrap_or(0)
}

/// Bimodality GAP test on the principal axis of the signatures. Split iff
/// the largest inter-photo gap owns > `SPLIT_GAP_FRAC` of the projected
/// range AND dwarfs the median gap by > `SPLIT_GAP_RATIO`, with both sides
/// real subgroups. Returns the two clusters + gap fraction when splitting.
pub(super) fn split_check(stats: &[SetPhotoStats]) -> Option<(Vec<Vec<usize>>, f32)> {
    let n = stats.len();
    if n < 2 * SPLIT_MIN_N {
        return None;
    }
    let feats = signatures(stats);
    let mut mean = [0.0f64; SIG_DIM];
    for f in &feats {
        for (m, v) in mean.iter_mut().zip(f) {
            *m += v / n as f64;
        }
    }
    let centered = DMatrix::<f64>::from_fn(n, SIG_DIM, |i, k| feats[i][k] - mean[k]);
    let svd = centered.svd(false, true);
    let vt = svd.v_t.expect("v_t requested");
    let proj: Vec<f64> = (0..n)
        .map(|i| {
            (0..SIG_DIM)
                .map(|k| (feats[i][k] - mean[k]) * vt[(0, k)])
                .sum()
        })
        .collect();

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| proj[a].total_cmp(&proj[b]));
    let gaps: Vec<f64> = order.windows(2).map(|w| proj[w[1]] - proj[w[0]]).collect();
    let range = proj[order[n - 1]] - proj[order[0]];
    if range < 1e-9 {
        return None;
    }
    // First-maximum on ties, as np.argmax.
    let mut k = 0;
    for (i, g) in gaps.iter().enumerate() {
        if *g > gaps[k] {
            k = i;
        }
    }
    let gap_frac = gaps[k] / range;
    let gap_ratio = gaps[k] / median(&gaps).max(1e-9);
    let lo: Vec<usize> = order[..=k].to_vec();
    let hi: Vec<usize> = order[k + 1..].to_vec();
    let min_size = (SPLIT_MIN_N).max((SPLIT_MIN_FRAC as f64 * n as f64).ceil() as usize);
    let is_split = gap_frac > SPLIT_GAP_FRAC as f64
        && gap_ratio > SPLIT_GAP_RATIO as f64
        && lo.len().min(hi.len()) >= min_size;
    is_split.then(|| (vec![lo, hi], gap_frac as f32))
}
