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

//! The discrete plan of the alter-ego: catalog-mined statistics for the
//! choices that precede the regression (`alter-ego-conditional-policy-contract`,
//! two planes). This plan picks the branch (B&W yes/no, which camera profile);
//! the regression modulates within it.
//!
//! Per decision, raw `support` / `count` tallies, global and per value of the
//! residuals' conditioning axis (`AdaptiveRegressionModel::conditioning`,
//! default "event"). Thresholds apply at predict time, so they can be tuned
//! without re-extraction.
//!
//! A decision is emitted only past the abstention gate ([`DecisionThresholds`]);
//! below it the plan returns `None` and the output is unchanged.
//!
//! `serde`-additive: every field is skipped when empty, and a model written
//! without a plan deserializes to `None`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{CameraProfile, FilmSimulation};

/// Abstention gate (conditional-policy contract: abstain rather than apply the
/// wrong branch). A decision needs both a minimum sample count and a dominant
/// share.
#[derive(Debug, Clone, Copy)]
pub struct DecisionThresholds {
    /// Minimum samples in a cell before it may decide anything.
    pub min_support: usize,
    /// Minimum dominant share (`0.0..=1.0`) of the winning outcome.
    pub min_consistency: f32,
}

impl Default for DecisionThresholds {
    fn default() -> Self {
        // 15 samples at 80% agreement: at least 12 consistent observations.
        Self {
            min_support: 15,
            min_consistency: 0.80,
        }
    }
}

/// A binary decision's tally: total observations (`support`) and how many were
/// the positive branch (`positive`). Share = `positive / support`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BinaryTally {
    pub support: usize,
    pub positive: usize,
}

impl BinaryTally {
    fn observe(&mut self, positive: bool) {
        self.support += 1;
        self.positive += usize::from(positive);
    }

    /// Resolve to a decision under the gate, or `None` to abstain. `Some(true)`
    /// = positive branch is the consistent habit, `Some(false)` = the negative
    /// branch is. The consumer acts only on the branch that changes output.
    fn decide(&self, gate: &DecisionThresholds) -> Option<bool> {
        if self.support < gate.min_support {
            return None;
        }
        let share = self.positive as f32 / self.support as f32;
        if share >= gate.min_consistency {
            Some(true)
        } else if (1.0 - share) >= gate.min_consistency {
            Some(false)
        } else {
            None
        }
    }
}

/// A binary decision conditioned on the native axis: a global tally plus a
/// per-axis-value tally. Conditioned cell wins, falling back to global, then
/// abstention — the same degrade order as the mode/residual routing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BinaryDecision {
    pub global: BinaryTally,
    /// Axis value (e.g. "wedding") → tally. `BTreeMap` for deterministic
    /// serialization.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_value: BTreeMap<String, BinaryTally>,
}

impl BinaryDecision {
    pub fn observe(&mut self, value: Option<&str>, positive: bool) {
        self.global.observe(positive);
        if let Some(value) = value {
            self.by_value
                .entry(value.to_string())
                .or_default()
                .observe(positive);
        }
    }

    /// Conditioned → global → abstain.
    pub fn decide(&self, value: Option<&str>, gate: &DecisionThresholds) -> Option<bool> {
        value
            .and_then(|v| self.by_value.get(v))
            .and_then(|tally| tally.decide(gate))
            .or_else(|| self.global.decide(gate))
    }

    fn is_empty(&self) -> bool {
        self.global.support == 0 && self.by_value.is_empty()
    }
}

/// A categorical decision: outcome → count, globally and per axis value, with
/// one majority rule and abstention gate for every choice ([`CameraProfile`],
/// `Option<FilmSimulation>`). Counts are a `Vec` because the outcome enums are
/// not `Hash` and JSON map keys must be strings; cells hold few outcomes. The
/// wire shape is `Vec<(outcome, count)>` whatever `T` is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoricalDecision<T> {
    pub global: Vec<(T, usize)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_value: BTreeMap<String, Vec<(T, usize)>>,
}

// Hand-written: `derive(Default)` would demand `T: Default`.
impl<T> Default for CategoricalDecision<T> {
    fn default() -> Self {
        Self {
            global: Vec::new(),
            by_value: BTreeMap::new(),
        }
    }
}

fn bump<T: Clone + PartialEq>(counts: &mut Vec<(T, usize)>, outcome: &T) {
    if let Some(entry) = counts.iter_mut().find(|(p, _)| p == outcome) {
        entry.1 += 1;
    } else {
        counts.push((outcome.clone(), 1));
    }
}

/// Winning outcome of a cell under the gate: the top-count entry, if the cell
/// has enough support and the winner's share clears consistency.
fn decide_cell<T: Clone + PartialEq>(
    counts: &[(T, usize)],
    gate: &DecisionThresholds,
) -> Option<T> {
    let support: usize = counts.iter().map(|(_, c)| c).sum();
    if support < gate.min_support {
        return None;
    }
    let (outcome, top) = counts.iter().max_by_key(|(_, c)| *c)?;
    let share = *top as f32 / support as f32;
    (share >= gate.min_consistency).then(|| outcome.clone())
}

impl<T: Clone + PartialEq> CategoricalDecision<T> {
    pub fn observe(&mut self, value: Option<&str>, outcome: &T) {
        bump(&mut self.global, outcome);
        if let Some(value) = value {
            bump(self.by_value.entry(value.to_string()).or_default(), outcome);
        }
    }

    /// Conditioned → global → abstain.
    pub fn decide(&self, value: Option<&str>, gate: &DecisionThresholds) -> Option<T> {
        value
            .and_then(|v| self.by_value.get(v))
            .and_then(|counts| decide_cell(counts, gate))
            .or_else(|| decide_cell(&self.global, gate))
    }

    fn is_empty(&self) -> bool {
        self.global.is_empty() && self.by_value.is_empty()
    }
}

/// The discrete decision plan mined from the catalog. Lives inside
/// [`crate::AdaptiveRegressionModel`] (`serde`-additive). An empty plan
/// abstains on every decision.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DecisionPlan {
    /// B&W yes/no.
    #[serde(default, skip_serializing_if = "BinaryDecision::is_empty")]
    pub black_and_white: BinaryDecision,
    /// Which camera profile.
    #[serde(default, skip_serializing_if = "CategoricalDecision::is_empty")]
    pub camera_profile: CategoricalDecision<CameraProfile>,
    /// Which Fuji film simulation: the Fuji look travels here, the camera
    /// profile lands on the Standard baseline (`render::camera_profile`).
    /// "No film simulation" is a counted outcome, so a few Fuji frames in a
    /// mostly non-Fuji catalog cannot win the majority. A decided `None` and
    /// an abstention both write nothing.
    #[serde(default, skip_serializing_if = "CategoricalDecision::is_empty")]
    pub film_simulation: CategoricalDecision<Option<FilmSimulation>>,
}

impl DecisionPlan {
    /// True when nothing was mined; the model then skips serializing the plan.
    pub fn is_empty(&self) -> bool {
        self.black_and_white.is_empty()
            && self.camera_profile.is_empty()
            && self.film_simulation.is_empty()
    }
}
