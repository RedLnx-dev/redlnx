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

//! The Mood engine: the Mood controls written as real levers.
//!
//! A photo's [`MoodState`] records where its controls stand and what they
//! added to each lever. Moving a control takes that contribution away, works
//! out the new one from the recipes for this photo, adds it, and records what
//! actually landed after clamping, so the next move removes exactly that and
//! a lever touched in Manual keeps the touch. The render never reads the
//! state: the levers carry the Mood.

mod estimate;
pub(crate) mod levers;
mod recipes;

use std::collections::BTreeMap;

use redlnx_common::{DevelopSettings, MoodFacts, MoodPositions, MoodState};

pub use estimate::estimate;
pub use recipes::SMART_NR_CLASSIC_MAX_ISO;

/// One gesture on the Mood controls. Absent fields keep the photo's own.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MoodEdit {
    /// The set's positions: every photo of the set takes them, offsets kept.
    pub set: Option<MoodPositions>,
    /// This photo's positions: its offset becomes their distance from the set.
    pub photo: Option<MoodPositions>,
    pub monochrome: Option<bool>,
    pub smart_nr: Option<bool>,
    /// A film from the gallery, or `key: None` to take the photo's film off.
    pub film: Option<MoodFilm>,
    /// The photo's as-shot white balance (Kelvin, tint), from whoever holds
    /// the open photo; the photo keeps it for its later moves.
    pub as_shot: Option<[f32; 2]>,
}

/// A film look from the gallery and how much of it the photo takes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MoodFilm {
    pub key: Option<String>,
    /// `0..=1`; the whole film at 1.
    #[serde(default = "full_film")]
    pub amount: f32,
}

fn full_film() -> f32 {
    1.0
}

/// Apply `edit` to a photo whose develop is `adjustments`.
pub fn edit_photo(adjustments: &mut DevelopSettings, edit: &MoodEdit, facts: Option<&MoodFacts>) {
    if let Some(film) = &edit.film {
        // The film is a lever of its own, as the styles drawer writes it.
        let amount = film.amount.clamp(0.0, 1.0);
        adjustments.look_pack = film.key.clone();
        adjustments.look_pack_amount = film.key.as_ref().and((amount < 1.0).then_some(amount));
    }
    let prior = adjustments.mood.clone().unwrap_or_default();
    // Explicitly leaving monochrome from Smart also clears a B&W flag that was
    // turned on outside Mood (e.g. in Classic).
    if edit.monochrome == Some(false) && !prior.applied.contains_key("monochrome") {
        adjustments.convert_to_grayscale = false;
    }
    let set = edit.set.map_or(prior.set, MoodPositions::clamped);
    let offset = edit
        .photo
        .map_or(prior.offset, |positions| positions.clamped().minus(set));
    let positions = set.plus(offset);
    let monochrome = edit
        .monochrome
        .unwrap_or_else(|| prior.monochrome || positions.color <= -redlnx_common::MOOD_KNOB_LIMIT);
    let state = MoodState {
        set,
        offset,
        monochrome,
        smart_nr: edit.smart_nr.unwrap_or(prior.smart_nr),
        as_shot: edit.as_shot.or(prior.as_shot),
        applied: BTreeMap::new(),
    };
    apply_state(adjustments, state, facts);
}

/// Work the photo's own Mood out again, e.g. once its facts are measured.
pub fn reapply(adjustments: &mut DevelopSettings, facts: Option<&MoodFacts>) {
    if let Some(state) = adjustments.mood.clone() {
        apply_state(adjustments, state, facts);
    }
}

/// The photo's develop with the Mood taken away: what a style starts from.
pub fn without_mood(adjustments: &DevelopSettings) -> DevelopSettings {
    let mut base = adjustments.clone();
    if let Some(prior) = base.mood.take() {
        withdraw(&mut base, &prior.applied);
    }
    base
}

/// Takes the Mood's amounts off the levers of the colour sets a colour-mode
/// switch folds and clears (Classic HSL, the Calibration, the Colorist), keeping the record
/// of them: the switch then carries the photographer's colour alone, and
/// [`restore_colour`] puts the Mood's back where the Mood writes it.
pub fn withdraw_colour(adjustments: &mut DevelopSettings) {
    let Some(state) = &adjustments.mood else {
        return;
    };
    let colour: BTreeMap<String, f32> = state
        .applied
        .iter()
        .filter(|(key, _)| is_colour_set_lever(key))
        .map(|(key, amount)| (key.clone(), *amount))
        .collect();
    withdraw(adjustments, &colour);
}

/// Adds back what [`withdraw_colour`] took off, recording what lands.
pub fn restore_colour(adjustments: &mut DevelopSettings) {
    let Some(mut state) = adjustments.mood.take() else {
        return;
    };
    for (key, amount) in state.applied.iter_mut() {
        if !is_colour_set_lever(key) {
            continue;
        }
        let Some(spec) = levers::lever(key) else {
            continue;
        };
        let before = (spec.getter)(adjustments);
        (spec.setter)(adjustments, (before + *amount).clamp(spec.min, spec.max));
        *amount = (spec.getter)(adjustments) - before;
    }
    state.applied.retain(|_, amount| *amount != 0.0);
    adjustments.mood = (!state.is_neutral()).then_some(state);
}

fn is_colour_set_lever(key: &str) -> bool {
    key.starts_with("hsl_") || key.starts_with("cal_") || key.starts_with("colorist_")
}

/// Replace the develop under the Mood with `base` (a style's result) and put
/// the photo's Mood back on top of it.
pub fn rebase(
    adjustments: &mut DevelopSettings,
    mut base: DevelopSettings,
    facts: Option<&MoodFacts>,
) {
    let state = adjustments.mood.take();
    base.mood = None;
    *adjustments = base;
    if let Some(state) = state {
        apply_state(adjustments, state, facts);
    }
}

fn apply_state(adjustments: &mut DevelopSettings, mut state: MoodState, facts: Option<&MoodFacts>) {
    if let Some(prior) = adjustments.mood.take() {
        withdraw(adjustments, &prior.applied);
    }
    let contribution = recipes::contribution(
        &state.positions(),
        state.monochrome,
        state.smart_nr,
        facts,
        state.as_shot,
        adjustments,
    );
    state.applied = add(adjustments, &contribution);
    adjustments.mood = (!state.is_neutral()).then_some(state);
}

fn grading_keys(zone: &str) -> [String; 2] {
    [format!("{zone}.x"), format!("{zone}.y")]
}

const ZONES: [&str; 4] = ["cg_shadows", "cg_midtones", "cg_highlights", "cg_global"];

fn withdraw(adjustments: &mut DevelopSettings, applied: &BTreeMap<String, f32>) {
    for zone in ZONES {
        let [kx, ky] = grading_keys(zone);
        let (dx, dy) = (
            applied.get(&kx).copied().unwrap_or(0.0),
            applied.get(&ky).copied().unwrap_or(0.0),
        );
        if dx == 0.0 && dy == 0.0 {
            continue;
        }
        if let Some(grading) = levers::grading(adjustments, zone) {
            let [x, y] = levers::grading_point(grading);
            levers::set_grading_point(grading, [x - dx, y - dy]);
        }
    }
    for (key, amount) in applied {
        if let Some(spec) = levers::lever(key) {
            let value = ((spec.getter)(adjustments) - amount).clamp(spec.min, spec.max);
            (spec.setter)(adjustments, value);
        }
    }
    // A point curve the Mood switched on goes off again once it draws nothing.
    if applied.contains_key(CURVE_ON) && levers::curve_is_identity(adjustments) {
        adjustments.tone_curve_settings.use_point_curve = false;
    }
    // A white balance the Mood wrote out goes back to As Shot once nothing
    // has moved it from there.
    if let Some(&kelvin) = applied.get(WB_SEED_TEMPERATURE)
        && adjustments.temperature == kelvin as i32
    {
        adjustments.temperature = 0;
        if let Some(&tint) = applied.get(WB_SEED_TINT)
            && adjustments.tint == tint as i32
        {
            adjustments.tint = 0;
        }
    }
}

/// Marks a point curve the Mood switched on (not a lever).
const CURVE_ON: &str = "curve_on";

/// The as-shot temperature and tint the Mood wrote in place of As Shot (not
/// levers): As Shot is temperature 0 and tint 0, which a shift cannot add to.
const WB_SEED_TEMPERATURE: &str = "wb_seed_temperature";
const WB_SEED_TINT: &str = "wb_seed_tint";

fn add(
    adjustments: &mut DevelopSettings,
    contribution: &recipes::Contribution,
) -> BTreeMap<String, f32> {
    let mut applied = BTreeMap::new();
    if let Some([kelvin, tint]) = contribution.wb_seed
        && adjustments.temperature == 0
    {
        adjustments.temperature = kelvin.round() as i32;
        applied.insert(
            WB_SEED_TEMPERATURE.to_string(),
            adjustments.temperature as f32,
        );
        if adjustments.tint == 0 && tint.round() != 0.0 {
            adjustments.tint = tint.round() as i32;
            applied.insert(WB_SEED_TINT.to_string(), adjustments.tint as f32);
        }
    }
    let curve_was_off = !adjustments.tone_curve_settings.use_point_curve;
    for (&key, &amount) in &contribution.levers {
        let Some(spec) = levers::lever(key) else {
            continue;
        };
        // On the sidecar's step, so the XMP reads back what the catalog holds.
        let amount = levers::stepped(key, amount);
        let before = (spec.getter)(adjustments);
        (spec.setter)(adjustments, (before + amount).clamp(spec.min, spec.max));
        let landed = (spec.getter)(adjustments) - before;
        if landed != 0.0 {
            applied.insert(key.to_string(), landed);
        }
    }
    if curve_was_off && adjustments.tone_curve_settings.use_point_curve {
        applied.insert(CURVE_ON.to_string(), 1.0);
    }
    for (&zone, &point) in &contribution.grading {
        let Some(grading) = levers::grading(adjustments, zone) else {
            continue;
        };
        let before = levers::grading_point(grading);
        levers::set_grading_point(grading, [before[0] + point[0], before[1] + point[1]]);
        let after = levers::grading_point(grading);
        let [kx, ky] = grading_keys(zone);
        for (key, landed) in [(kx, after[0] - before[0]), (ky, after[1] - before[1])] {
            if landed != 0.0 {
                applied.insert(key, landed);
            }
        }
    }
    applied
}
