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

//! Fidelity badge: three tiers of what
//! a pack's material could teach, derived only from `fitted`, `base`,
//! `residual_de_p95` and `source_grade`, never self-declared.

use serde::{Deserialize, Serialize};

use crate::{LookEntry, SourceGrade};

/// Gold requires the in-sample residual ΔE OkLab p95 at or under this bound.
/// Measured on 138 RAF captures: p50 0.023 / p95 0.071; the bound sits above a healthy fit and below a degraded one.
pub const FIDELITY_GOLD_RESIDUAL_DE_P95_MAX: f32 = 0.1;

/// Which input side a look's mapping was learned against. Declared in the
/// artifact, never reconstructed (no pseudo-scene).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LookBase {
    /// Our own neutral render of the RAW (capture fit).
    RedlnxNeutral,
    /// The camera's SOOC JPEG (C2 pair fit).
    SoocJpeg,
    /// The constant canonical neutral of the distributional bake.
    CanonicalNeutral,
}

impl LookBase {
    /// The base a legacy look (no persisted `base` field yet) was learned
    /// against: a fitted look came from the capture path unless the pack is
    /// graded C2 (SOOC-pair material); an unfitted look is always the
    /// canonical-neutral bake.
    pub fn infer(fitted: bool, grade: Option<SourceGrade>) -> Self {
        if !fitted {
            LookBase::CanonicalNeutral
        } else if grade == Some(SourceGrade::C2) {
            LookBase::SoocJpeg
        } else {
            LookBase::RedlnxNeutral
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FidelityTier {
    /// `fitted=false`: distributional bake, fidelity not measurable.
    Bronze,
    /// Fitted, but the base is discounted (`sooc-jpeg`) or the material is a
    /// C-grade slider subset.
    Silver,
    /// Fitted from a `redlnx-neutral` base with residual ΔE p95 under bound.
    Gold,
}

impl FidelityTier {
    pub fn as_str(self) -> &'static str {
        match self {
            FidelityTier::Gold => "gold",
            FidelityTier::Silver => "silver",
            FidelityTier::Bronze => "bronze",
        }
    }
}

impl std::fmt::Display for FidelityTier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Tier derivation: an unfitted look is bronze; a fitted look is gold only
/// when the base is the neutral render, the residual is measured and under
/// bound, and the material is not a C-grade subset.
pub fn fidelity_tier(
    fitted: bool,
    base: LookBase,
    residual_de_p95: Option<f32>,
    grade: Option<SourceGrade>,
) -> FidelityTier {
    if !fitted {
        return FidelityTier::Bronze;
    }
    let graded_subset = matches!(grade, Some(SourceGrade::C1) | Some(SourceGrade::C2));
    let measured_under_bound =
        residual_de_p95.is_some_and(|p95| p95 <= FIDELITY_GOLD_RESIDUAL_DE_P95_MAX);
    if base == LookBase::RedlnxNeutral && measured_under_bound && !graded_subset {
        FidelityTier::Gold
    } else {
        FidelityTier::Silver
    }
}

impl LookEntry {
    /// This look's fidelity tier under the pack's source grade. The persisted
    /// `base` field wins; a legacy entry (no `base`) infers it via
    /// [`LookBase::infer`].
    pub fn fidelity_tier(&self, grade: Option<SourceGrade>) -> FidelityTier {
        fidelity_tier(
            self.fitted,
            self.base
                .unwrap_or_else(|| LookBase::infer(self.fitted, grade)),
            self.residual_de_p95,
            grade,
        )
    }
}

/// Pack-level tier ceiling of a graded (Source C) pack: C1/C2 cap at silver
/// (slider subset / discounted base), C3 is bronze. `None` for ungraded
/// packs, whose badge is per-look.
pub fn pack_fidelity_ceiling(grade: Option<SourceGrade>) -> Option<FidelityTier> {
    match grade? {
        SourceGrade::C1 | SourceGrade::C2 => Some(FidelityTier::Silver),
        SourceGrade::C3 => Some(FidelityTier::Bronze),
    }
}
