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

//! The alter-ego output: a layered prediction stack matching the
//! photographer-style contract.
//!
//! - Layer 1 `parametric`: the per-photo editable sliders.
//! - `discrete`: non-regressable choices (mono, camera profile, film sim).
//!
//! Empty slots are skipped in the JSON, so layers are additive.
//!
//! This holds references (a `lut_ref` id), never `render`
//! objects: `redlnx-common` must not depend on `redlnx-render`, which resolves
//! them at compose time.

use serde::{Deserialize, Serialize};

use crate::{CameraProfile, DevelopSettings, FilmSimulation};

/// The photographer's predicted style for one photo, as a layered stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StylePrediction {
    /// Layer 1 — the per-photo parametric surface (the editable sliders).
    pub parametric: DevelopSettings,
    /// Discrete (non-regressable) choices.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub discrete: Option<DiscreteChoices>,
}

/// Layer 2: a reference to a 3D LUT (id or path) and its blend weight,
/// resolved by the render crate at compose time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookLayer {
    /// LUT identifier or path; resolved by the render layer.
    pub lut_ref: String,
    /// Blend weight for the LUT, `0.0..=1.0`.
    pub weight: f32,
}

/// Discrete style choices the regression handles poorly. `monochrome` composes
/// via OR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiscreteChoices {
    pub monochrome: bool,
    /// Camera profile the decision plan chose, when one cleared the abstention
    /// gate and the brand guard; `None` = abstained, no override. Applied by
    /// `apply_style_prediction`, which re-checks the brand against the make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_profile: Option<CameraProfile>,
    /// Fuji film simulation the decision plan chose, when one cleared the
    /// abstention gate. `None` = abstained or the habit is "no film sim"; the
    /// field is left intact either way. The Fuji look travels here, since the
    /// camera profile resolves to the Standard baseline for Fuji. Not
    /// brand-guarded: `pipeline::merge` already gates the sim → Fuji-profile
    /// mapping on the target make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub film_simulation: Option<FilmSimulation>,
}

#[cfg(test)]
#[path = "prediction_tests.rs"]
mod tests;
