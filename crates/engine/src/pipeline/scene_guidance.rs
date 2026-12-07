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

//! Data-driven scene-content guidance.
//!
//! Per-scene operator nudges live in
//! `scene_guidance.json` (embedded via `include_str!`) and are applied by the
//! interpreter below as `clamp(op + round(coef * strength))`.
//!
//! A rule's `scenes` selector lists names resolved at runtime via
//! [`SceneType::name`], so re-keying onto native axis values is a data edit.

use std::sync::OnceLock;

use redlnx_common::{DevelopSettings, SceneType};
use serde::Deserialize;

use super::generate::clamp_range;

/// The default rule table, shipped in the binary. Editing the JSON re-keys the
/// scene→treatment graph without touching this interpreter.
const DEFAULT_GUIDANCE_JSON: &str = include_str!("scene_guidance.json");

/// One operator nudge: `op += round(coef * strength)`, clamped to the operator's
/// intrinsic range.
#[derive(Debug, Deserialize)]
pub(super) struct Nudge {
    pub op: String,
    pub coef: f32,
}

/// A scene rule: the nudges fire when the matched scene's name is in `scenes`.
/// Rules are evaluated in document order and the first match wins.
#[derive(Debug, Deserialize)]
pub(super) struct SceneRule {
    pub scenes: Vec<String>,
    pub nudges: Vec<Nudge>,
}

/// The full guidance document: the scene-keyed nudge table.
#[derive(Debug, Deserialize)]
pub(super) struct SceneGuidance {
    pub scene_rules: Vec<SceneRule>,
}

/// Parse + cache the embedded default document once. Panics only if the
/// in-tree JSON is malformed, which a unit test guards against.
pub(super) fn default_guidance() -> &'static SceneGuidance {
    static GUIDANCE: OnceLock<SceneGuidance> = OnceLock::new();
    GUIDANCE.get_or_init(|| {
        serde_json::from_str(DEFAULT_GUIDANCE_JSON)
            .expect("embedded scene_guidance.json must be valid")
    })
}

/// Apply a single additive nudge to the named operator, clamped to that
/// operator's intrinsic range. Unknown operator names are ignored
/// (forward-compatible: a newer document can name operators this binary lacks).
fn apply_op_delta(adjustments: &mut DevelopSettings, op: &str, delta: i32) {
    match op {
        "contrast" => adjustments.contrast = clamp_range(adjustments.contrast + delta, -100, 100),
        "highlights" => {
            adjustments.highlights = clamp_range(adjustments.highlights + delta, -100, 100)
        }
        "shadows" => adjustments.shadows = clamp_range(adjustments.shadows + delta, -100, 100),
        "whites" => adjustments.whites = clamp_range(adjustments.whites + delta, -100, 100),
        "texture" => adjustments.texture = clamp_range(adjustments.texture + delta, -100, 100),
        "clarity" => adjustments.clarity = clamp_range(adjustments.clarity + delta, -100, 100),
        "dehaze" => adjustments.dehaze = clamp_range(adjustments.dehaze + delta, -100, 100),
        "vibrance" => adjustments.vibrance = clamp_range(adjustments.vibrance + delta, -100, 100),
        "saturation" => {
            adjustments.saturation = clamp_range(adjustments.saturation + delta, -100, 100)
        }
        "noise_reduction.luminance" => {
            adjustments.noise_reduction.luminance =
                clamp_range(adjustments.noise_reduction.luminance + delta, 0, 100)
        }
        "color_noise_reduction.amount" => {
            adjustments.color_noise_reduction.amount =
                clamp_range(adjustments.color_noise_reduction.amount + delta, 0, 100)
        }
        _ => {}
    }
}

/// Apply the scene-keyed nudges for `scene` at the given `scene_strength`. The
/// caller computes the strength (confidence/margin/genre scaling); this only
/// routes scene -> nudges via the data table.
pub(super) fn apply_scene_guidance_nudges(
    adjustments: &mut DevelopSettings,
    scene: SceneType,
    scene_strength: f32,
    guidance: &SceneGuidance,
) {
    let name = scene.name();
    let Some(rule) = guidance
        .scene_rules
        .iter()
        .find(|rule| rule.scenes.iter().any(|candidate| candidate == name))
    else {
        return;
    };
    for nudge in &rule.nudges {
        let delta = (nudge.coef * scene_strength).round() as i32;
        apply_op_delta(adjustments, &nudge.op, delta);
    }
}

#[cfg(test)]
#[path = "scene_guidance_tests.rs"]
mod tests;
