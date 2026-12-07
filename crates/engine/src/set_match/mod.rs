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

//! Set-Match: tonal normalization of a photo set.
//!
//! Levels a same-environment set onto a robust anchor using only existing
//! actuators (exposure_ev, the four scene-referred tone_log levers, WB
//! temperature/tint), emitted as visible, reversible [`DevelopSettings`]
//! deltas. Math reference: a Python oracle (stats, solver, abstention,
//! caps).
//!
//! Statistics are EV quantiles, not zone means: quantiles are equivariant
//! under monotone tone maps (a gain moves quantile q to q + g(q)), so the
//! per-photo least-squares model is exact on them. The 9 EV-zone masses
//! (tone-equalizer grid) are diagnostics only.
//!
//! Solver: joint tonal Gauss-Newton (Δe + 4 levers, λ_c curvature + λ_r
//! ridge, box caps; [`tonal`]), WB via the CAT16 log-chroma Jacobian
//! ([`wb`]), medoid anchor + MAD outlier gate + bimodality gap test
//! ([`robust`]).

use redlnx_common::types::DevelopSettings;
use redlnx_render::color::luma_linear;

mod robust;
pub mod selection;
pub mod stats_tap;
mod tonal;
mod wb;

/// Photo identity inside a plan: an opaque caller-scoped string.
pub type PhotoId = String;

pub const MIN_EV: f32 = -8.0;
pub const MAX_EV: f32 = 0.0;
const LUM_FLOOR: f32 = 1e-7;

/// EV quantile probes (9, mirroring the 9-zone framing) — oracle `stats.py`.
pub const EV_PROBES: [f32; 9] = [0.05, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.95];
/// Probe trust: extremes are clip/floor-censored more often.
const PROBE_BASE_W: [f32; 9] = [0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5];
const CLIP_EV: f32 = -0.05;
const FLOOR_EV: f32 = -7.9;

/// Excursion caps: the match REFINES, never distorts (oracle E7).
pub const CAP_EXPOSURE_EV: f32 = 1.25;
pub const CAP_LEVER: f32 = 0.30;
pub const CAP_MIRED: f32 = 15.0;
pub const CAP_TINT: f32 = 15.0;

/// Re-anchor a reciprocal-temperature offset on a concrete camera white point.
/// Shared by set matching and learned WB so reciprocal composition has one owner.
pub(crate) fn kelvin_from_mired_offset(anchor_kelvin: f32, mired_offset: f32) -> f32 {
    1e6 / (1e6 / anchor_kelvin.max(1.0) + mired_offset)
}

/// Regularisation chosen on the oracle λ sweep (E3: osc −32% for −0.6pp).
pub const LAM_RIDGE: f32 = 1e-2;
pub const LAM_CURV: f32 = 0.20;

/// Robustness / abstention thresholds — oracle E5/E6, locked.
pub const OUTLIER_MAD_K: f32 = 3.5;
/// The dominant gap must own this share of the projected range…
pub const SPLIT_GAP_FRAC: f32 = 0.45;
/// …and dwarf the median inter-photo gap by this factor.
pub const SPLIT_GAP_RATIO: f32 = 3.0;
pub const SPLIT_MIN_FRAC: f32 = 0.15;
pub const SPLIT_MIN_N: usize = 3;

/// Soft abstention: a diffuse continuum (mixed real folders) does not trip
/// the gap test; the caps bound it, and when this share of deltas hits them
/// the plan raises `hetero_warning`.
pub const HETERO_CLAMP_FRAC: f32 = 0.5;

/// WB feature weight in the photometric signature (oracle `stats.py`).
const WB_FEATURE_SCALE: f32 = 2.0;

/// Per-photo set-match statistics over a scene-linear working-RGB buffer
/// (the pre-ODT tap, after the photo's current edits).
#[derive(Debug, Clone, PartialEq)]
pub struct SetPhotoStats {
    pub photo: PhotoId,
    /// EV at [`EV_PROBES`] (clamped to `[MIN_EV, MAX_EV]`).
    pub ev_q: [f32; 9],
    /// Population share per EV zone (triangular kernel on centers -8..0).
    pub zone_mass: [f32; 9],
    /// Neutral-pixel median log2(R/G) — the "vectorscope" reading.
    pub log_rg: f32,
    /// Neutral-pixel median log2(B/G).
    pub log_bg: f32,
}

impl SetPhotoStats {
    pub fn from_scene_linear(photo: PhotoId, pixels: &[[f32; 3]]) -> Self {
        let mut ev: Vec<f32> = pixels
            .iter()
            .map(|px| luma_linear(*px).max(LUM_FLOOR).log2().clamp(MIN_EV, MAX_EV))
            .collect();
        ev.sort_by(f32::total_cmp);

        let mut ev_q = [0.0f32; 9];
        for (q, probe) in ev_q.iter_mut().zip(EV_PROBES) {
            *q = quantile_sorted(&ev, probe);
        }

        let mut zone_mass = [0.0f32; 9];
        for &e in &ev {
            for (z, m) in zone_mass.iter_mut().enumerate() {
                let center = MIN_EV + z as f32;
                *m += (1.0 - (e - center).abs()).max(0.0);
            }
        }
        let n = ev.len().max(1) as f32;
        zone_mass.iter_mut().for_each(|m| *m /= n);

        let (log_rg, log_bg) = neutral_log_chroma(pixels);
        Self {
            photo,
            ev_q,
            zone_mass,
            log_rg,
            log_bg,
        }
    }

    /// Photometric signature for anchor/outlier/cluster decisions: the 7
    /// central quantiles + scaled WB (extreme probes are censoring-prone).
    fn signature(&self) -> [f32; 9] {
        let mut s = [0.0f32; 9];
        s[..7].copy_from_slice(&self.ev_q[1..8]);
        s[7] = WB_FEATURE_SCALE * self.log_rg;
        s[8] = WB_FEATURE_SCALE * self.log_bg;
        s
    }

    fn probe_w(&self) -> [f32; 9] {
        let mut w = PROBE_BASE_W;
        for (wi, q) in w.iter_mut().zip(self.ev_q) {
            if q >= CLIP_EV || q <= FLOOR_EV {
                *wi = 0.0;
            }
        }
        w
    }
}

/// Linear-interpolated quantile of an ascending-sorted slice (numpy "linear").
fn quantile_sorted(sorted: &[f32], q: f32) -> f32 {
    match sorted {
        [] => 0.0,
        [only] => *only,
        _ => {
            let pos = q * (sorted.len() - 1) as f32;
            let lo = pos.floor() as usize;
            let hi = (lo + 1).min(sorted.len() - 1);
            sorted[lo] + (pos - lo as f32) * (sorted[hi] - sorted[lo])
        }
    }
}

/// Median log2 chroma ratios over mid-EV, below-median-chroma pixels
/// (gray-world on the trustworthy subset); oracle `stats.py`.
fn neutral_log_chroma(pixels: &[[f32; 3]]) -> (f32, f32) {
    let mut mid: Vec<(f32, f32, f32)> = pixels
        .iter()
        .filter_map(|px| {
            let ev = luma_linear(*px).max(LUM_FLOOR).log2();
            if !(-5.5..=-0.5).contains(&ev) {
                return None;
            }
            let rg = (px[0].max(LUM_FLOOR) / px[1].max(LUM_FLOOR)).log2();
            let bg = (px[2].max(LUM_FLOOR) / px[1].max(LUM_FLOOR)).log2();
            Some((rg, bg, rg.hypot(bg)))
        })
        .collect();
    if mid.len() < 32 {
        mid = pixels
            .iter()
            .map(|px| {
                let rg = (px[0].max(LUM_FLOOR) / px[1].max(LUM_FLOOR)).log2();
                let bg = (px[2].max(LUM_FLOOR) / px[1].max(LUM_FLOOR)).log2();
                (rg, bg, rg.hypot(bg))
            })
            .collect();
        if mid.is_empty() {
            return (0.0, 0.0);
        }
    }
    let mut chroma: Vec<f32> = mid.iter().map(|m| m.2).collect();
    chroma.sort_by(f32::total_cmp);
    let gate = quantile_sorted(&chroma, 0.5);
    let neutralish: Vec<&(f32, f32, f32)> = mid.iter().filter(|m| m.2 <= gate).collect();
    let pick = if neutralish.is_empty() {
        mid.iter().collect::<Vec<_>>()
    } else {
        neutralish
    };
    let mut rg: Vec<f32> = pick.iter().map(|m| m.0).collect();
    let mut bg: Vec<f32> = pick.iter().map(|m| m.1).collect();
    rg.sort_by(f32::total_cmp);
    bg.sort_by(f32::total_cmp);
    (quantile_sorted(&rg, 0.5), quantile_sorted(&bg, 0.5))
}

/// Per-photo correction, in actuator units: deltas on the photo's current
/// adjustments, always within the caps.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SetMatchDelta {
    pub exposure_ev: f32,
    /// tone_log levers (highlights, shadows, whites, blacks) in [-1, 1].
    pub levers: [f32; 4],
    /// WB shift in mired about the photo's as-shot anchor.
    pub mired: f32,
    pub tint: f32,
    /// The required correction exceeded a cap and was clamped.
    pub clamped: bool,
    /// Photometric outlier (barred from anchor duty, still matched).
    pub outlier: bool,
}

impl SetMatchDelta {
    pub fn is_zero(&self) -> bool {
        self.exposure_ev == 0.0 && self.levers == [0.0; 4] && self.mired == 0.0 && self.tint == 0.0
    }

    /// Compose onto a photo's adjustments as a new value; base untouched.
    /// `anchor_k` is the kelvin the photo's WB currently sits at (explicit
    /// slider if set, else the as-shot CCT the caller resolved).
    pub fn apply_to(&self, base: &DevelopSettings, anchor_k: f32) -> DevelopSettings {
        let mut out = base.clone();
        out.exposure = (base.exposure + self.exposure_ev).clamp(-5.0, 5.0);
        let lever = |cur: i32, v: f32| ((cur as f32 + v * 100.0).round() as i32).clamp(-100, 100);
        out.highlights = lever(base.highlights, self.levers[0]);
        out.shadows = lever(base.shadows, self.levers[1]);
        out.whites = lever(base.whites, self.levers[2]);
        out.blacks = lever(base.blacks, self.levers[3]);
        if self.mired != 0.0 {
            let cur_k = if base.temperature > 0 {
                base.temperature as f32
            } else {
                anchor_k
            };
            let new_k = kelvin_from_mired_offset(cur_k, self.mired);
            out.temperature = (new_k.round() as i32).clamp(2000, 50_000);
        }
        if self.tint != 0.0 {
            out.tint = (base.tint + self.tint.round() as i32).clamp(-150, 150);
        }
        out
    }
}

/// The plan as a value: pure data, written as-is at commit.
#[derive(Debug, Clone, PartialEq)]
pub struct SetMatchPlan {
    /// Index into the input stats of the anchor photo (medoid or user hero).
    pub anchor: usize,
    pub per_photo: Vec<(PhotoId, SetMatchDelta)>,
    /// Most deltas hit the caps: the set is a diffuse continuum and the match
    /// is bounded. The UI must surface it.
    pub hetero_warning: bool,
}

/// Refusal for multi-environment sets (church + garden): per-subgroup match
/// or nothing, never an average.
#[derive(Debug, Clone, PartialEq)]
pub enum SetMatchOutcome {
    Matched(SetMatchPlan),
    MultiEnvironment {
        clusters: Vec<Vec<usize>>,
        gap_frac: f32,
    },
}

#[derive(Debug, Clone)]
pub struct SetMatchOptions {
    /// User-chosen anchor ("hero"); `None` = medoid.
    pub hero: Option<usize>,
    /// Run the multi-environment gap test before matching. `false` for
    /// per-subgroup re-matches and sets already grouped upstream (event
    /// pooling).
    pub allow_split: bool,
}

impl Default for SetMatchOptions {
    fn default() -> Self {
        Self {
            hero: None,
            allow_split: true,
        }
    }
}

/// Solve the set match, as the oracle's `match_set`: bimodality gap test, MAD
/// outlier gate,
/// medoid anchor, then per photo the joint tonal Gauss-Newton and the CAT16
/// log-chroma WB solve, everything capped.
pub fn solve_set_match(stats: &[SetPhotoStats], opts: &SetMatchOptions) -> SetMatchOutcome {
    if stats.is_empty() {
        return SetMatchOutcome::Matched(SetMatchPlan {
            anchor: 0,
            per_photo: Vec::new(),
            hetero_warning: false,
        });
    }
    if opts.allow_split
        && let Some((clusters, gap_frac)) = robust::split_check(stats)
    {
        return SetMatchOutcome::MultiEnvironment { clusters, gap_frac };
    }
    let outliers = robust::outlier_mask(stats);
    let eligible: Vec<bool> = if outliers.iter().all(|&o| o) {
        vec![true; stats.len()]
    } else {
        outliers.iter().map(|&o| !o).collect()
    };
    let anchor_idx = opts
        .hero
        .unwrap_or_else(|| robust::medoid(stats, &eligible));
    let anchor = &stats[anchor_idx];

    let mut per_photo = Vec::with_capacity(stats.len());
    let mut clamped_n = 0usize;
    for (i, s) in stats.iter().enumerate() {
        let mut delta = SetMatchDelta {
            outlier: outliers[i],
            ..Default::default()
        };
        if i != anchor_idx {
            let (theta, clamped_tonal) = tonal::solve_tonal(s, anchor);
            delta.exposure_ev = theta[0] as f32;
            delta.levers = [
                theta[1] as f32,
                theta[2] as f32,
                theta[3] as f32,
                theta[4] as f32,
            ];
            let (mired, tint, clamped_wb) = wb::solve_wb(s, anchor);
            delta.mired = mired;
            delta.tint = tint;
            delta.clamped = clamped_tonal || clamped_wb;
            clamped_n += delta.clamped as usize;
        }
        per_photo.push((s.photo.clone(), delta));
    }
    let others = stats.len().saturating_sub(1).max(1);
    SetMatchOutcome::Matched(SetMatchPlan {
        anchor: anchor_idx,
        per_photo,
        hetero_warning: clamped_n as f32 / others as f32 > HETERO_CLAMP_FRAC,
    })
}
