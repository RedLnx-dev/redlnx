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

//! Joint tonal Gauss-Newton: (Δexposure_ev + 4 tone_log levers) against the
//! anchor's EV quantiles — oracle `solver.py::solve_tonal`, ported verbatim.
//!
//! Joint beats sequential 5× on exposure recovery (oracle E2): the bands
//! overlap the exposure in domain, so an exposure-first solve cross-attributes
//! the residuals. Regularised with the λ_c curvature + λ_r ridge terms
//! (E3/E4), box-projected on the caps each step (E7). All internals in f64:
//! the oracle is float64, parity is declared at the f64 fixed point.

use nalgebra::{DMatrix, DVector};

use super::{CAP_EXPOSURE_EV, CAP_LEVER, LAM_CURV, LAM_RIDGE, MAX_EV, MIN_EV, SetPhotoStats};

pub(super) use redlnx_common::tonal::BANDS;
pub(super) use redlnx_common::tonal::f64_bands::{
    HIGHLIGHTS_MINUS_TAIL_FULL, HIGHLIGHTS_MINUS_TAIL_ON, HIGHLIGHTS_MINUS_TAIL_WEIGHT,
};
use redlnx_common::tonal::f64_bands::{
    band_weight, highlights_minus_shoulder_delta_ev, smoothstep_up,
};

const LEVER_EPS: f64 = 1e-4;
const GAIN_FLOOR: f64 = 1e-6;
/// The 9 EV-zone centers (-8..0), the domain the curvature regulariser
/// inspects for inter-zone oscillation.
pub(super) const ZONE_CENTERS: [f64; 9] = [-8.0, -7.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 0.0];

const N_RESID: usize = 9 + 7 + 4; // fit + curvature (D² on 9 centers) + ridge
const ITERS: usize = 12;
const JAC_EPS: f64 = 1e-4;
const STEP_DAMP: f64 = 0.8;
const STEP_TOL: f64 = 1e-6;
const CLIP_TOL: f64 = 1e-9;

fn lever_gain(ev: f64, v: f64, lever: usize) -> f64 {
    if v.abs() < LEVER_EPS {
        return 1.0;
    }
    let band = &BANDS[lever][if v >= 0.0 { 0 } else { 1 }];
    let s = band[6] * v + band[7] * v * v;
    let mut weight = band_weight(ev, band);
    if lever == 0 && v < 0.0 {
        let tail = smoothstep_up(ev, HIGHLIGHTS_MINUS_TAIL_ON, HIGHLIGHTS_MINUS_TAIL_FULL);
        weight += (1.0 - weight) * HIGHLIGHTS_MINUS_TAIL_WEIGHT * tail;
    }
    let gain = 1.0 + s * weight;
    if lever == 0 && v < 0.0 {
        gain * 2.0_f64.powf(highlights_minus_shoulder_delta_ev(ev + gain.log2(), v))
    } else {
        gain
    }
}

/// log2 of the composite four-lever tone correction at `ev`.
pub(super) fn tone_log2_gain(ev: f64, levers: &[f64; 4]) -> f64 {
    let mut g = 1.0;
    for (lever, &v) in levers.iter().enumerate() {
        g *= lever_gain(ev, v, lever);
    }
    g.max(GAIN_FLOOR).log2()
}

/// The per-photo model on a quantile: `q → q + g(q)`,
/// `g(e) = Δe + log2-gain(e + Δe)` (bands keyed at the POST-exposure EV,
/// as in the render — the composition commutes).
pub(super) fn g_curve(e: f64, theta: &[f64; 5]) -> f64 {
    let levers = [theta[1], theta[2], theta[3], theta[4]];
    theta[0] + tone_log2_gain((e + theta[0]).clamp(MIN_EV as f64, MAX_EV as f64), &levers)
}

fn residual(theta: &[f64; 5], pq: &[f64; 9], aq: &[f64; 9], w: &[f64; 9]) -> DVector<f64> {
    let mut r = DVector::zeros(N_RESID);
    for k in 0..9 {
        r[k] = w[k].sqrt() * (pq[k] + g_curve(pq[k], theta) - aq[k]);
    }
    let levers = [theta[1], theta[2], theta[3], theta[4]];
    let curve = ZONE_CENTERS.map(|c| tone_log2_gain(c, &levers));
    let sc = (LAM_CURV as f64).sqrt();
    for j in 0..7 {
        r[9 + j] = sc * (curve[j + 2] - 2.0 * curve[j + 1] + curve[j]);
    }
    let sr = (LAM_RIDGE as f64).sqrt();
    for i in 0..4 {
        r[16 + i] = sr * theta[1 + i];
    }
    r
}

fn clip_theta(theta: &mut [f64; 5]) -> bool {
    let caps = [
        CAP_EXPOSURE_EV as f64,
        CAP_LEVER as f64,
        CAP_LEVER as f64,
        CAP_LEVER as f64,
        CAP_LEVER as f64,
    ];
    let mut hit = false;
    for (t, cap) in theta.iter_mut().zip(caps) {
        let c = t.clamp(-cap, cap);
        if (*t - c).abs() > CLIP_TOL {
            hit = true;
        }
        *t = c;
    }
    hit
}

/// Weighted median mirroring the oracle's `_weighted_median` (numpy argsort +
/// cumsum + searchsorted-left; plain even-average median when the total
/// weight is non-positive).
fn weighted_median(x: &[f64], w: &[f64]) -> f64 {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let total: f64 = order.iter().map(|&i| w[i]).sum();
    if total <= 0.0 {
        let n = x.len();
        return if n % 2 == 1 {
            x[order[n / 2]]
        } else {
            0.5 * (x[order[n / 2 - 1]] + x[order[n / 2]])
        };
    }
    let half = 0.5 * total;
    let mut acc = 0.0;
    for &i in &order {
        acc += w[i];
        if acc >= half {
            return x[i];
        }
    }
    x[order[x.len() - 1]]
}

/// Damped Gauss-Newton, numeric Jacobian over the 5 joint parameters, box
/// projection on the caps each step. Seed Δe = censoring-weighted median of
/// the central quantile residuals. Returns (θ, hit-a-cap-at-any-step).
pub(super) fn solve_tonal(photo: &SetPhotoStats, anchor: &SetPhotoStats) -> ([f64; 5], bool) {
    let pw = photo.probe_w();
    let aw = anchor.probe_w();
    let mut w = [0.0f64; 9];
    for k in 0..9 {
        w[k] = (pw[k] * aw[k]) as f64;
    }
    if w.iter().sum::<f64>() <= 0.0 {
        w = [0.1; 9];
    }
    let pq = photo.ev_q.map(|v| v as f64);
    let aq = anchor.ev_q.map(|v| v as f64);

    let mut theta = [0.0f64; 5];
    let central: Vec<f64> = (2..7).map(|k| aq[k] - pq[k]).collect();
    let central_w: Vec<f64> = (2..7).map(|k| w[k]).collect();
    theta[0] = weighted_median(&central, &central_w)
        .clamp(-(CAP_EXPOSURE_EV as f64), CAP_EXPOSURE_EV as f64);

    let mut clamped = false;
    for _ in 0..ITERS {
        let r = residual(&theta, &pq, &aq, &w);
        let mut jac = DMatrix::<f64>::zeros(N_RESID, 5);
        for i in 0..5 {
            let mut tp = theta;
            tp[i] += JAC_EPS;
            let rp = residual(&tp, &pq, &aq, &w);
            for row in 0..N_RESID {
                jac[(row, i)] = (rp[row] - r[row]) / JAC_EPS;
            }
        }
        let svd = jac.svd(true, true);
        // numpy lstsq rcond=None: singular values below max(M,N)·ε·σ_max are zero.
        let eps = svd.singular_values.max() * N_RESID as f64 * f64::EPSILON;
        let Ok(step) = svd.solve(&(-r), eps) else {
            break;
        };
        for i in 0..5 {
            theta[i] += STEP_DAMP * step[i];
        }
        clamped |= clip_theta(&mut theta);
        if step.norm() < STEP_TOL {
            break;
        }
    }
    (theta, clamped)
}
