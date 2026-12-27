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

//! Copy/paste develop settings between photos.
//!
//! The paste is a partial merge: only the fields of the chosen panel groups
//! move from the copied source onto each destination; everything else on the
//! destination stays byte-untouched. The grouping below mirrors the manual-edit
//! UI partition (the `*Panel.svelte` families: Basic / Tone Curve / HSL /
//! Color Grading / Detail / Effects / Lens / Calibration / Geometry / Masks) —
//! the coverage test locks it against the `DevelopSettings` serde
//! surface, so a new field cannot drift out of it.
//!
//! Batch paste uses the apply machine: [`paste_plan`] builds a [`BatchPlan`]
//! (FixedPreset-branch verdicts, confidence 1) whose entries carry the
//! per-photo merged adjustments; `batch_commit::commit_batch` journals and
//! writes the sidecars in D3 order, with the same staleness gate and rollback.

use std::path::PathBuf;

mod controls;
#[cfg(test)]
mod controls_tests;
pub use controls::{
    PasteControl, controls_for_crs_fields, is_paste_key, paste_controls, preset_paths,
    selected_paths,
};

use redlnx_common::{DevelopSettings, MoodFacts, Writer};
use redlnx_render::operators::colour::{colorist, hsl, hsl_perceptual};

use crate::batch_plan::{
    BatchPlan, PLAN_SCHEMA_VERSION, PlanEntry, PlanGroup, PlanSource, sidecar_fingerprint_for_raw,
};
use crate::predict_style::{StyleDecision, StyleVerdict};

/// Provenance identity stamped by a settings paste (pack/model of the plan).
pub const PASTE_PACK_ID: &str = "settings-paste";

/// Group key → top-level `DevelopSettings` serde fields, mirroring the
/// manual-edit panel partition. Order = display order in the paste dialog.
pub const PASTE_GROUPS: &[(&str, &[&str])] = &[
    ("negative", &["film_negative"]),
    (
        "basic",
        &[
            "exposure",
            "contrast",
            "highlights",
            "shadows",
            "whites",
            "blacks",
            "temperature",
            "tint",
            "incremental_temperature",
            "incremental_tint",
            "vibrance",
            "saturation",
            "chroma_contrast",
            "tonal_zones",
            "hl_recon_mode",
            "hdr",
        ],
    ),
    ("toneCurve", &["tone_curve", "tone_curve_settings"]),
    // The whole group is the photo's colour recipe of the three colour modes,
    // with the mode it shows (a paste carries the sets in use, see
    // `paste_settings`); each set alone is a control of its own, which
    // carries its zeros and leaves the other sets and the mode alone.
    (
        "hsl",
        &[
            "hsl",
            "point_colors",
            "native_point_colors",
            "hsl_perceptual",
            "colorist",
            "colour_mode",
        ],
    ),
    (
        "colorGrading",
        &[
            "shadows_tint",
            "highlights_tint",
            "midtones_tint",
            "global_tint",
            "color_grading_blending",
            "split_toning_balance",
        ],
    ),
    (
        "detail",
        &[
            "sharpening",
            "capture_sharpen",
            "noise_reduction",
            "color_noise_reduction",
            "ai_denoise",
            "output_sharpening",
        ],
    ),
    (
        "effects",
        &[
            "texture",
            "clarity",
            "clarity_mode",
            "contrast_equalizer",
            "clarity_lr_translated",
            "dehaze",
            "post_crop_vignette",
            "grain",
            "lens_blur",
            "soften",
            "bloom",
            "halation",
            "anamorphic",
            "pro_mist",
            "dark_orton",
            "crisp",
            "light_wrap",
            "bleach_bypass",
            "split_toning",
            "colorize",
        ],
    ),
    ("lens", &["lens_corrections"]),
    (
        "calibration",
        &[
            "calibration",
            "camera_profile",
            "camera_profile_source",
            "film_simulation",
            "film_simulation_strength",
            "dynamic_range",
            "highlight_tone",
            "shadow_tone",
            "film_color",
            "film_sharpness",
            "film_noise_reduction",
            "monochrome_settings",
            "convert_to_grayscale",
            "colorize_grayscale",
        ],
    ),
    ("geometry", &["transform"]),
    // Photo-specific and intentionally unselected by clients unless opted in.
    ("retouch", &["spots"]),
    (
        "masks",
        &["masks", "subject_masks", "sky_mask", "background_mask"],
    ),
];

/// The paste groups and controls that belong to the photo rather than to its
/// look: the inversion of a film negative, the crop and the rest of the
/// geometry, the lens corrections, the spots, the masks, and the AI denoise,
/// which runs only on the photos it was turned on for and keeps its computed
/// plane beside them.
pub const PHOTO_OWN_GROUPS: [&str; 6] = [
    "negative",
    "geometry",
    "lens",
    "retouch",
    "masks",
    "detail/ai_denoise",
];

/// The control a saved preset's film look (`look_pack`, no paste field) goes
/// with: a preset without it leaves the photo's film alone.
pub const FILM_CONTROL: &str = "calibration/film_simulation";

/// `develop` started over from `start`: every paste field is `start`'s but the
/// photo's own ([`PHOTO_OWN_GROUPS`]), which stay as `develop` has them, with
/// the fields that name the capture (camera, shooting metadata, rating,
/// label, pick). The film look, the Mood and the record of machine writes are
/// `start`'s too: they belong to the look being replaced, as the Develop takes
/// the film look off when a style goes on.
pub fn reset_develop(
    develop: &DevelopSettings,
    start: &DevelopSettings,
) -> Result<DevelopSettings, String> {
    let own = selected_paths(&PHOTO_OWN_GROUPS.map(str::to_string))?;
    let groups: Vec<String> = PASTE_GROUPS
        .iter()
        .map(|(group, _)| group.to_string())
        .collect();
    let paths: Vec<&str> = selected_paths(&groups)?
        .into_iter()
        .filter(|path| !own.contains(path))
        .collect();
    let mut reset = merge_paths(develop, start, &paths)?;
    reset.look_pack = start.look_pack.clone();
    reset.look_pack_amount = start.look_pack_amount;
    reset.mood = start.mood.clone();
    reset.record = start.record.clone();
    Ok(reset)
}

/// Partial merge: chosen groups or controls copied from `src` onto a clone of
/// `dest`; every other destination field stays untouched. Works on the serde
/// surface so linked fields move together and a field absent on
/// the source (skip-when-`None`) is removed on the destination: paste makes
/// these panels look like the source instead of overlaying non-defaults.
pub fn merge_settings(
    dest: &DevelopSettings,
    src: &DevelopSettings,
    groups: &[String],
) -> Result<DevelopSettings, String> {
    merge_paths(dest, src, &selected_paths(groups)?)
}

/// [`merge_settings`] as a paste applies it. The colour group taken whole
/// carries the colour sets the source uses, and the mode when it uses any: a
/// set at rest on the source leaves the destination's own, so a paste from a
/// photo in one colour mode keeps the work done in another. A set picked as
/// a control of its own carries its zeros, like any control.
fn paste_levers(
    dest: &DevelopSettings,
    src: &DevelopSettings,
    keys: &[String],
) -> Result<DevelopSettings, String> {
    let mut paths = selected_paths(keys)?;
    if controls::whole_group(keys, COLOUR_GROUP) {
        let hsl = !hsl::is_identity(&src.hsl);
        let perceptual = !hsl_perceptual::is_identity(&src.hsl_perceptual);
        let colorist = !colorist::is_identity(&src.colorist);
        paths.retain(|path| match *path {
            "hsl" => hsl,
            "hsl_perceptual" => perceptual,
            "colorist" => colorist,
            "colour_mode" => hsl || perceptual || colorist,
            _ => true,
        });
    }
    merge_paths(dest, src, &paths)
}

/// A paste between two photos that may carry a Smart (Mood) state. Both
/// Moods come off their photos' levers first, so the paste moves the
/// photographer's own levers ([`paste_levers`]). Pasting the whole basic
/// group, where the Mood's controls land, carries the source's Smart controls
/// (the destination keeps its own as-shot white balance); any other selection
/// leaves the destination its own. That Mood is then worked out again on the
/// destination, from its `facts` when they are measured. The levers the paste
/// moved under the Mood go on the destination's record as pasted.
pub fn paste_settings(
    dest: &DevelopSettings,
    src: &DevelopSettings,
    keys: &[String],
    facts: Option<&MoodFacts>,
) -> Result<DevelopSettings, String> {
    let under = crate::mood::without_mood(dest);
    let mut merged = paste_levers(&under, &crate::mood::without_mood(src), keys)?;
    crate::develop_record::stamp_moved(&under, &mut merged, Writer::Paste);
    let state = if controls::whole_group(keys, MOOD_GROUP) {
        src.mood.clone().map(|mut state| {
            state.as_shot = dest.mood.as_ref().and_then(|own| own.as_shot);
            state
        })
    } else {
        dest.mood.clone()
    };
    if let Some(mut state) = state {
        state.applied.clear();
        merged.mood = Some(state);
        crate::mood::reapply(&mut merged, facts);
    }
    Ok(merged)
}

/// The paste group whose whole selection carries the source's Smart controls.
const MOOD_GROUP: &str = "basic";

/// The paste group of the three colour modes' sets.
const COLOUR_GROUP: &str = "hsl";

/// [`merge_settings`] on settings paths (`hsl.blue.saturation`) instead of
/// paste groups or controls.
pub fn merge_paths<P: AsRef<str>>(
    dest: &DevelopSettings,
    src: &DevelopSettings,
    paths: &[P],
) -> Result<DevelopSettings, String> {
    let mut dest_value =
        serde_json::to_value(dest).map_err(|error| format!("serialize dest: {error}"))?;
    let src_value = serde_json::to_value(src).map_err(|error| format!("serialize src: {error}"))?;
    for path in paths {
        controls::copy_path(&mut dest_value, &src_value, path.as_ref())?;
    }
    serde_json::from_value(dest_value)
        .map_err(|error| format!("merged adjustments do not deserialize: {error}"))
}

/// One destination photo of a paste, with its CURRENT develop state (parsed
/// sidecar, or the fresh develop base when it has none) as the merge base.
#[derive(Debug, Clone)]
pub struct PastePhoto {
    pub id: String,
    pub raw_path: PathBuf,
    pub base: DevelopSettings,
    /// The photo's Mood facts, when measured.
    pub facts: Option<MoodFacts>,
}

/// Build the paste [`BatchPlan`]: per-photo merged adjustments as FixedPreset
/// Apply verdicts (confidence 1), fingerprinted against the current sidecars
/// so `commit_batch`'s staleness gate keeps holding.
pub fn paste_plan(
    photos: &[PastePhoto],
    src: &DevelopSettings,
    groups: &[String],
) -> Result<BatchPlan, String> {
    if photos.is_empty() {
        return Err("no destination photos".to_string());
    }
    if groups.is_empty() {
        return Err("no paste groups selected".to_string());
    }
    let entries = photos
        .iter()
        .map(|photo| {
            let merged = paste_settings(&photo.base, src, groups, photo.facts.as_ref())?;
            Ok(PlanEntry {
                photo: photo.id.clone(),
                raw_path: photo.raw_path.to_string_lossy().into_owned(),
                verdict: StyleVerdict {
                    adjustments: merged,
                    confidence: 1.0,
                    decision: StyleDecision::Apply,
                    shift: Default::default(),
                    light: None,
                },
                sidecar_fingerprint: sidecar_fingerprint_for_raw(&photo.raw_path),
                group: "paste".to_string(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let src_bytes = serde_json::to_vec(src).map_err(|error| format!("serialize src: {error}"))?;
    Ok(BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::FixedPreset,
        pack_id: PASTE_PACK_ID.to_string(),
        pack_hash: redlnx_core::content_identity::fingerprint_bytes_tagged(&src_bytes),
        model_id: PASTE_PACK_ID.to_string(),
        seam_version: "lr-native-v0".to_string(),
        groups: vec![PlanGroup {
            id: "paste".to_string(),
            folders: Vec::new(),
            photos: photos.iter().map(|photo| photo.id.clone()).collect(),
            applied: entries.len(),
            prior: 0,
            abstained: 0,
        }],
        entries,
        work_anchors: 0,
    })
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build adjustments field-by-field
#[path = "settings_paste_tests.rs"]
mod tests;
