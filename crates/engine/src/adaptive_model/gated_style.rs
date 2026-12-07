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

//! The discrete choices a trained style bakes into its `sample_adjustments`,
//! gated the same way for every training path.
//!
//! Only the decision plan decides. The accumulator's argmax over the corpus
//! (`profiling::ProfilingAccumulator::dominant_camera_profile` /
//! `dominant_film_simulation`) is descriptive: applying it would impose an
//! unendorsed plurality on every replicate.

use redlnx_common::{
    CameraProfile, DecisionPlan, DecisionThresholds, DevelopSettings, FilmSimulation,
};

/// The camera profile a style bakes: the plan's global gated verdict (same gate
/// as the per-photo `blend::decide_discrete`), or [`CameraProfile::AdobeStandard`]
/// when the plan abstains — the `pipeline::merge` sentinel for "impose nothing,
/// keep the photo's own profile". A plan that decides the generic Standard
/// cannot bake it for that reason: it lands per photo, through the plan.
pub fn gated_style_camera_profile(plan: &DecisionPlan) -> CameraProfile {
    let gate = DecisionThresholds::default();
    plan.camera_profile
        .decide(None, &gate)
        .filter(|profile| {
            !matches!(
                profile,
                CameraProfile::AdobeStandard | CameraProfile::Embedded
            )
        })
        .unwrap_or(CameraProfile::AdobeStandard)
}

/// The Fuji film simulation a style bakes. For the Fuji family the camera profile
/// deliberately resolves to the generic Standard baseline, so this field is where
/// the look lives. `None` = the plan abstained OR the mined habit is "no film
/// simulation"; both mean the field is left intact.
pub fn gated_style_film_simulation(plan: &DecisionPlan) -> Option<FilmSimulation> {
    let gate = DecisionThresholds::default();
    plan.film_simulation.decide(None, &gate).flatten()
}

/// Resolve both discrete choices of `base` through the gate, as a new copy.
///
/// `plan: None` = the corpus produced no model, so there is nothing to consult:
/// the camera profile falls to the no-imposition sentinel while the film
/// simulation keeps the value already in `base`, so a pack trained without a
/// plan keeps the look it ships.
pub fn with_gated_style_choices(
    base: &DevelopSettings,
    plan: Option<&DecisionPlan>,
) -> DevelopSettings {
    let mut resolved = base.clone();
    resolved.camera_profile = plan
        .map(gated_style_camera_profile)
        .unwrap_or(CameraProfile::AdobeStandard);
    if let Some(plan) = plan {
        resolved.film_simulation = gated_style_film_simulation(plan);
    }
    resolved
}
