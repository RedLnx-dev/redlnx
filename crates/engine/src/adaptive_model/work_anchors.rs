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

//! Anchors read from the job the batch is about to touch.
//!
//! A trained pack carries past jobs; the job on the table shows itself only in
//! the photos the photographer edited by hand inside it. An anchor is
//! recognised by evidence of a hand: a lever that does not stand where the
//! Auto, a style, a paste or a set match left it
//! ([`crate::develop_record::has_user_levers`]), and no AI adaptive profile.
//! Each anchor says how far the hand sits from the pack on its own photo (its
//! residual), on the levers the hand set; the job's other photos move by
//! those residuals, never toward one anchor's values: the light and the white
//! by the anchors shot under the photo's light ([`SeriesLight`]), or near it
//! in time for a photo no light series places, the look by all of them.
//! Colour identities (the colour-grading hues, the profile) are decided by
//! the anchors, never averaged.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use redlnx_common::DevelopSettings;
use redlnx_render::operators::basic::film_negative;

use super::provenance::is_adaptive_profile;
use super::training::median;
use super::{SLIDER_SPECS, is_equalizing_slider};
use crate::auto_white_sequences::SeriesLight;
use crate::develop_record::{accepted, colour_accepted, has_user_levers, written_colour};

/// How much of the anchors' residual a photo takes: `k / (k + BRAKE)` with
/// `k` anchors.
///
/// The look levers move by the job's median residual: the median keeps a
/// photo the photographer treated apart from dragging the job. Measured on two
/// photographers' jobs (one look for every job, and a recipe per job): best on
/// both from 3 to 20 anchors, against the copy of the nearest anchor's panels.
///
/// The light levers, the temperature and the tint of a photo a light series
/// places move by the anchors' mean residual, each anchor weighted by how much
/// of its light the photo shares ([`SeriesLight::shares`]), zero for an anchor
/// no series places: `sum(w r) / (BRAKE + sum(w))`. One anchor of the photo's
/// own sequence carries 0.8 of its residual; with no anchor under a similar
/// light the photo keeps the prediction. Not measured for the light.
const BRAKE: f32 = 0.25;

/// The light of a photo no light series places follows the anchors shot near
/// it: weight `exp(-dt / LIGHT_TAU_SECONDS)`, shift
/// `sum(w r) / (LIGHT_BRAKE + sum(w))`. Measured on seven real jobs
/// (alter-ego bench, random hand-edited photos, this rule on every photo):
/// the residual spread by time lowers the colour distance with 5 and 20
/// anchors on every job, where one offset for the whole job raised it.
/// Curve parameters, never cutoffs.
const LIGHT_TAU_SECONDS: f32 = 600.0;
const LIGHT_BRAKE: f32 = 2.0;

/// The colour-grading hues and the saturation that makes each one visible. A
/// hue is taken whole from the anchor shot nearest the photo among those that
/// show it (saturation at least `HUE_VISIBLE_SATURATION`): a mean of hues is
/// a colour nobody chose.
pub(crate) const GRADING_HUES: [(&str, &str); 4] = [
    ("cg_shadow_hue", "cg_shadow_sat"),
    ("cg_mid_hue", "cg_mid_sat"),
    ("cg_high_hue", "cg_high_sat"),
    ("cg_global_hue", "cg_global_sat"),
];
const HUE_VISIBLE_SATURATION: f32 = 5.0;

/// The develop fields outside the sliders the job moves the same way (detail,
/// effects, colour modes and point colours, the tone and film controls): a
/// number by the anchors' median residual as the look levers, from the pack's
/// value on the photo ([`AnchorBinding::pack`]), any other value (a mode, an
/// effect on or off) by the majority of the anchors, else the prediction's.
/// Masks, spots, geometry and lens are the photo's own
/// ([`crate::settings_paste::PHOTO_OWN_GROUPS`]) and never follow; the
/// tone curve and calibration move as sliders. AI denoise never follows
/// either: it runs only on the photos it was turned on for.
const PANEL_PATHS: &[&str] = &[
    "sharpening",
    "capture_sharpen",
    "noise_reduction",
    "color_noise_reduction",
    "output_sharpening",
    "clarity_mode",
    "contrast_equalizer",
    "clarity_lr_translated",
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
    "hsl_perceptual",
    "colorist",
    "colour_mode",
    "point_colors",
    "native_point_colors",
    "chroma_contrast",
    "tonal_zones",
    "hl_recon_mode",
    "hdr",
    "dynamic_range",
    "highlight_tone",
    "shadow_tone",
    "film_color",
    "film_sharpness",
    "film_noise_reduction",
    "monochrome_settings",
    "colorize_grayscale",
];

/// The develop fields of the record's colour entry
/// ([`crate::develop_record::written_colour`]): an anchor whose sets stand as
/// their writer left them does not vote on them, as an accepted slider does
/// not.
const COLOUR_SETS: [&str; 2] = ["hsl_perceptual", "colorist"];

/// The develop fields of the profile: decided by the majority of the anchors.
const PROFILE_PATHS: [&str; 3] = ["camera_profile", "camera_profile_source", "film_simulation"];

/// One hand-edited photo of the current job.
#[derive(Debug, Clone)]
pub struct WorkAnchor {
    /// Position of the photo in the selection.
    pub photo: usize,
    pub adjustments: DevelopSettings,
    pub is_bw: bool,
    /// The camera's as-shot white point, in mired.
    pub white_point: Option<f32>,
    /// Capture time, seconds since epoch.
    pub capture_ts: Option<i64>,
    /// The light of the photo's sequence.
    pub light: Option<SeriesLight>,
}

/// One photo of the job as the anchor reader sees it.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorkAnchorInput<'a> {
    pub adjustments: Option<&'a DevelopSettings>,
    /// The camera's as-shot white point, in mired.
    pub white_point: Option<f32>,
    /// Capture time, seconds since epoch.
    pub capture_ts: Option<i64>,
    /// The light of the photo's sequence.
    pub light: Option<SeriesLight>,
}

/// The job as its anchors read it, shared by every photo of the batch.
#[derive(Debug, Clone, PartialEq)]
pub struct JobAnchors {
    anchors: Vec<JobAnchor>,
    /// What the colour anchors, then the B&W ones, decide for every photo of
    /// their kind.
    kinds: [Option<KindRecipe>; 2],
}

/// What the anchors of one kind decide whatever the photo.
#[derive(Debug, Clone, PartialEq)]
struct KindRecipe {
    /// Positions in [`JobAnchors::anchors`].
    anchors: Vec<usize>,
    /// The anchor whose profile more than half of them use, and that profile
    /// ([`profile`]).
    profile: Option<(usize, Option<serde_json::Value>)>,
    /// Each look lever's shift in [`SLIDER_SPECS`] order: the median residual
    /// carried at `k / (k + BRAKE)`; zero on the levers that follow the light.
    look: Vec<f32>,
    /// Each colour-grading hue ([`GRADING_HUES`], by its position in
    /// [`SLIDER_SPECS`]) and the anchors that show it, in anchor order: their
    /// capture time and their hue.
    hues: Vec<(usize, Vec<HueShown>)>,
    /// What the anchors decide on each of [`PANEL_PATHS`] they vote on. A
    /// field no anchor votes on stays as the photo has it.
    panels: Vec<(&'static str, FieldVote)>,
}

/// An anchor that shows a grading hue: its capture time and its hue.
type HueShown = (Option<i64>, f32);

impl KindRecipe {
    /// `fields`: each anchor's hand and pack as [`panel_fields`] reads them.
    fn read(anchors: &[JobAnchor], fields: &[[serde_json::Value; 2]], is_bw: bool) -> Option<Self> {
        let members: Vec<usize> = (0..anchors.len())
            .filter(|&at| anchors[at].is_bw == is_bw)
            .collect();
        if members.is_empty() {
            return None;
        }
        let profiles: Vec<Option<serde_json::Value>> = members
            .iter()
            .map(|&at| profile(&anchors[at].hand))
            .collect();
        let profile = profiles
            .iter()
            .position(|own| {
                profiles.iter().filter(|other| *other == own).count() * 2 > profiles.len()
            })
            .map(|at| (members[at], profiles[at].clone()));
        let look = SLIDER_SPECS
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                if follows_light(spec.key) {
                    return 0.0;
                }
                let residuals: Vec<f32> = members
                    .iter()
                    .filter_map(|&at| anchors[at].residual[index])
                    .collect();
                let count = residuals.len() as f32;
                median(residuals) * count / (count + BRAKE)
            })
            .collect();
        let position = |key: &str| SLIDER_SPECS.iter().position(|spec| spec.key == key);
        let hues = GRADING_HUES
            .iter()
            .filter_map(|(hue, saturation)| {
                let (hue, saturation) = (position(hue)?, position(saturation)?);
                let shown = members
                    .iter()
                    .map(|&at| &anchors[at])
                    .filter(|anchor| {
                        !accepted(&anchor.hand, &SLIDER_SPECS[hue])
                            && (SLIDER_SPECS[saturation].getter)(&anchor.hand)
                                >= HUE_VISIBLE_SATURATION
                    })
                    .map(|anchor| (anchor.capture_ts, (SLIDER_SPECS[hue].getter)(&anchor.hand)))
                    .collect();
                Some((hue, shown))
            })
            .collect();
        let panels = PANEL_PATHS
            .iter()
            .filter_map(|&key| {
                let voters: Vec<usize> = members
                    .iter()
                    .copied()
                    .filter(|&at| !(anchors[at].colour_accepted && COLOUR_SETS.contains(&key)))
                    .collect();
                let side = |side: usize| -> Vec<Option<&serde_json::Value>> {
                    voters.iter().map(|&at| fields[at][side].get(key)).collect()
                };
                (!voters.is_empty()).then(|| (key, FieldVote::read(&side(0), &side(1))))
            })
            .collect();
        Some(Self {
            anchors: members,
            profile,
            look,
            hues,
            panels,
        })
    }
}

/// The lever moves by the anchors weighted for the photo's light, not by the
/// job's median.
fn follows_light(key: &str) -> bool {
    is_equalizing_slider(key) || matches!(key, "temperature" | "tint")
}

#[derive(Debug, Clone, PartialEq)]
struct JobAnchor {
    is_bw: bool,
    capture_ts: Option<i64>,
    light: Option<SeriesLight>,
    /// The hand minus the pack on the anchor's photo, in [`SLIDER_SPECS`]
    /// order; the temperature in mired. `None` on a lever that stands where
    /// a writer left it: no hand set it, so it does not vote.
    residual: Vec<Option<f32>>,
    /// The Perceptual and Colorist sets stand as their writer left them.
    colour_accepted: bool,
    hand: DevelopSettings,
}

/// What one photo of the batch follows.
#[derive(Debug, Clone, PartialEq)]
pub struct AnchorBinding {
    pub job: Arc<JobAnchors>,
    /// The pack's develop of this photo with no develop under it, as the
    /// anchors' residuals are measured: the panels move from it, never from
    /// the develop the photo already had.
    pub pack: DevelopSettings,
    /// Capture time of this photo, seconds since epoch.
    pub capture_ts: Option<i64>,
    /// The camera's as-shot white point of this photo, in mired.
    pub white_point: Option<f32>,
    /// The light of this photo's sequence.
    pub light: Option<SeriesLight>,
}

/// Read the job: each anchor's residual against the pack's develop of the
/// same photo with no develop under it (`pack`, one per anchor).
pub fn read_job(anchors: &[WorkAnchor], pack: &[DevelopSettings]) -> Option<Arc<JobAnchors>> {
    let fields: Vec<[serde_json::Value; 2]> = anchors
        .iter()
        .zip(pack)
        .map(|(anchor, pack)| {
            [
                panel_fields(&anchor.adjustments),
                // The colour sets are measured from the sets their writer
                // left, the pack's colour as the anchor's colour mode holds
                // it: a set moved by hand votes the hand's change alone.
                match written_colour(&anchor.adjustments) {
                    Some((hsl_perceptual, colorist)) => panel_fields(&DevelopSettings {
                        hsl_perceptual,
                        colorist,
                        ..pack.clone()
                    }),
                    None => panel_fields(pack),
                },
            ]
        })
        .collect();
    let anchors: Vec<JobAnchor> = anchors
        .iter()
        .zip(pack)
        .map(|(anchor, pack)| JobAnchor {
            is_bw: anchor.is_bw,
            capture_ts: anchor.capture_ts,
            light: anchor.light,
            residual: SLIDER_SPECS
                .iter()
                .map(|spec| {
                    if accepted(&anchor.adjustments, spec) {
                        return None;
                    }
                    let value = |develop: &DevelopSettings| {
                        if spec.key == "temperature" {
                            mired(develop, anchor.white_point)
                        } else {
                            Some((spec.getter)(develop))
                        }
                    };
                    Some(match (value(&anchor.adjustments), value(pack)) {
                        (Some(hand), Some(pack)) if (hand - pack).is_finite() => hand - pack,
                        _ => 0.0,
                    })
                })
                .collect(),
            colour_accepted: colour_accepted(&anchor.adjustments),
            hand: anchor.adjustments.clone(),
        })
        .collect();
    let kinds = [false, true].map(|is_bw| KindRecipe::read(&anchors, &fields, is_bw));
    (!anchors.is_empty()).then(|| Arc::new(JobAnchors { anchors, kinds }))
}

/// Move a photo's prediction by the job: the anchors of its kind (colour or
/// B&W, as the prediction decided) lend their residuals, their hues and their
/// profile.
pub(crate) fn sync_job_recipe(adjustments: &mut DevelopSettings, binding: &AnchorBinding) {
    // A B&W develop says nothing about the colour ones.
    let Some(kind) = &binding.job.kinds[usize::from(adjustments.is_blackwhite())] else {
        return;
    };
    let anchors: Vec<&JobAnchor> = kind
        .anchors
        .iter()
        .map(|&at| &binding.job.anchors[at])
        .collect();
    if let Some((anchor, profile)) = &kind.profile {
        follow_profile(adjustments, &binding.job.anchors[*anchor].hand, profile);
    }
    // A photo no light series places weighs the anchors by capture time.
    let weights: Vec<f32> = anchors
        .iter()
        .map(|anchor| match (binding.light, anchor.light) {
            (Some(photo), Some(anchor)) => photo.shares(&anchor),
            (Some(_), None) => 0.0,
            (None, _) => match (binding.capture_ts, anchor.capture_ts) {
                (Some(photo), Some(anchor)) => {
                    (-((photo - anchor).abs() as f32) / LIGHT_TAU_SECONDS).exp()
                }
                _ => 0.0,
            },
        })
        .collect();
    let brake = if binding.light.is_some() {
        BRAKE
    } else {
        LIGHT_BRAKE
    };
    for (index, spec) in SLIDER_SPECS.iter().enumerate() {
        if GRADING_HUES.iter().any(|(hue, _)| *hue == spec.key) {
            continue;
        }
        let shift = if follows_light(spec.key) {
            // The anchors whose hand set this lever: (weight, residual).
            let votes: Vec<(f32, f32)> = anchors
                .iter()
                .zip(&weights)
                .filter_map(|(anchor, weight)| Some((*weight, anchor.residual[index]?)))
                .collect();
            votes
                .iter()
                .map(|(weight, residual)| weight * residual)
                .sum::<f32>()
                / (brake + votes.iter().map(|(weight, _)| weight).sum::<f32>())
        } else {
            kind.look[index]
        };
        if shift == 0.0 {
            continue;
        }
        if spec.key == "temperature" {
            if let Some(point) = mired(adjustments, binding.white_point)
                .map(|point| point + shift)
                .filter(|point| *point > 0.0)
            {
                (spec.setter)(adjustments, 1e6 / point);
            }
        } else {
            (spec.setter)(adjustments, (spec.getter)(adjustments) + shift);
        }
    }
    for (hue, shown) in &kind.hues {
        if let Some((_, value)) =
            shown
                .iter()
                .min_by_key(|(capture_ts, _)| match (binding.capture_ts, capture_ts) {
                    (Some(photo), Some(anchor)) => (photo - anchor).unsigned_abs(),
                    _ => u64::MAX,
                })
        {
            (SLIDER_SPECS[*hue].setter)(adjustments, *value);
        }
    }
    follow_panels(adjustments, &binding.pack, &kind.panels);
}

/// The fields of [`PANEL_PATHS`], moved by the job from `pack`, the pack's
/// develop of the photo.
fn follow_panels(
    adjustments: &mut DevelopSettings,
    pack: &DevelopSettings,
    panels: &[(&str, FieldVote)],
) {
    let serde_json::Value::Object(mut fields) = panel_fields(adjustments) else {
        return;
    };
    let pack = panel_fields(pack);
    for (key, vote) in panels {
        follow_field(&mut fields, key, pack.get(key), vote);
    }
    match serde_json::from_value::<DevelopSettings>(serde_json::Value::Object(fields)) {
        Ok(mut followed) => {
            // The vignette amount is a slider (`pcv_amount`), moved already.
            followed.post_crop_vignette.amount = adjustments.post_crop_vignette.amount;
            followed.post_crop_vignette.enabled = adjustments.post_crop_vignette.enabled;
            *adjustments = followed;
        }
        Err(error) => tracing::warn!(%error, "job panels not followed from its anchors"),
    }
}

/// A develop's fields as [`follow_panels`] reads them. A stored develop
/// leaves the Perceptual and Colorist sets out at rest; here they are written
/// out, so a set at rest reads as its default numbers, not as absent, and
/// moves by the number rule like any other panel.
fn panel_fields(develop: &DevelopSettings) -> serde_json::Value {
    let mut fields = serde_json::to_value(develop).unwrap_or_default();
    if let serde_json::Value::Object(fields) = &mut fields {
        let sets = [
            serde_json::to_value(develop.hsl_perceptual),
            serde_json::to_value(develop.colorist),
        ];
        for (key, set) in COLOUR_SETS.into_iter().zip(sets) {
            fields.insert(key.to_string(), set.unwrap_or_default());
        }
    }
    fields
}

fn present<'a>(values: &[Option<&'a serde_json::Value>]) -> Option<Vec<&'a serde_json::Value>> {
    values.iter().copied().collect()
}

fn field<'a>(values: &[&'a serde_json::Value], key: &str) -> Vec<Option<&'a serde_json::Value>> {
    values.iter().map(|value| value.get(key)).collect()
}

/// What the voting anchors decide on one develop field, whatever the photo
/// ([`follow_field`] moves each photo by it).
#[derive(Debug, Clone, PartialEq)]
struct FieldVote {
    /// Every voter's hand and pack hold a number: the median of hand minus
    /// pack, carried at `k / (k + BRAKE)`.
    shift: Option<f32>,
    /// Every voter's hand and pack hold an object: the vote on each field
    /// either holds.
    fields: Option<BTreeMap<String, FieldVote>>,
    /// The value more than half the hands hold; `Some(None)` when that is
    /// no value.
    choice: Option<Option<serde_json::Value>>,
}

impl FieldVote {
    /// `hands` and `packs`: the field on each voter, one voter at least.
    fn read(hands: &[Option<&serde_json::Value>], packs: &[Option<&serde_json::Value>]) -> Self {
        use serde_json::Value;
        let held = present(hands).zip(present(packs));
        let all = |kind: fn(&Value) -> bool| {
            held.as_ref()
                .filter(|(hands, packs)| hands.iter().chain(packs).all(|value| kind(value)))
        };
        let shift = all(Value::is_number).map(|(hands, packs)| {
            let count = hands.len() as f32;
            median(
                hands
                    .iter()
                    .zip(packs)
                    .map(|(hand, pack)| {
                        (hand.as_f64().unwrap_or(0.0) - pack.as_f64().unwrap_or(0.0)) as f32
                    })
                    .collect(),
            ) * count
                / (count + BRAKE)
        });
        let fields = all(Value::is_object).map(|(hands, packs)| {
            let keys: BTreeSet<&String> = hands
                .iter()
                .chain(packs)
                .filter_map(|value| value.as_object())
                .flat_map(serde_json::Map::keys)
                .collect();
            keys.into_iter()
                .map(|key| {
                    (
                        key.clone(),
                        Self::read(&field(hands, key), &field(packs, key)),
                    )
                })
                .collect()
        });
        Self {
            shift,
            fields,
            choice: majority(hands),
        }
    }
}

/// The value more than half of `values` hold, as the first of them lists
/// it; `None` when no value does.
fn majority(values: &[Option<&serde_json::Value>]) -> Option<Option<serde_json::Value>> {
    // The only value that can hold more than half, in one pass.
    let mut candidate = None;
    let mut lead = 0usize;
    for value in values {
        if lead == 0 {
            candidate = Some(value);
        }
        lead = if candidate == Some(value) {
            lead + 1
        } else {
            lead - 1
        };
    }
    let first = values.iter().find(|value| Some(*value) == candidate)?;
    (values.iter().filter(|value| *value == first).count() * 2 > values.len())
        .then(|| first.cloned())
}

/// One develop field of the photo, moved by the job's `vote`: a number the
/// anchors moved from the pack (a nonzero median residual) becomes the pack's
/// value on the photo (`photo_pack`) moved by that residual, and stays as
/// the photo has it otherwise; an object field by field; anything else takes
/// the value more than half the anchors hold.
fn follow_field(
    target: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    photo_pack: Option<&serde_json::Value>,
    vote: &FieldVote,
) {
    use serde_json::Value;
    if let Some(current) = target.get_mut(key) {
        if let (Value::Number(number), Some(shift)) = (&*current, vote.shift) {
            let is_f64 = number.is_f64();
            if shift != 0.0
                && let Some(from) = photo_pack.and_then(Value::as_f64)
            {
                let value = from + f64::from(shift);
                *current = if is_f64 {
                    Value::from(value)
                } else {
                    Value::from(value.round() as i64)
                };
            }
            return;
        }
        if let (Value::Object(fields), Some(votes)) = (&mut *current, &vote.fields) {
            let keys: Vec<String> = fields.keys().cloned().collect();
            for key in keys {
                match votes.get(&key) {
                    Some(vote) => {
                        follow_field(fields, &key, photo_pack.and_then(|own| own.get(&key)), vote);
                    }
                    // No anchor holds the field, hand or pack: more than half
                    // of them hold nothing.
                    None => {
                        fields.remove(&key);
                    }
                }
            }
            return;
        }
    }
    match &vote.choice {
        Some(Some(value)) => {
            target.insert(key.to_string(), value.clone());
        }
        Some(None) => {
            target.remove(key);
        }
        None => {}
    }
}

/// A develop's profile and film simulation, as the anchors compare them.
fn profile(develop: &DevelopSettings) -> Option<serde_json::Value> {
    serde_json::to_value((&develop.camera_profile, &develop.film_simulation)).ok()
}

/// The profile most anchors use: `hand`'s, which [`profile`] reads as `key`.
fn follow_profile(
    adjustments: &mut DevelopSettings,
    hand: &DevelopSettings,
    key: &Option<serde_json::Value>,
) {
    if *key == profile(adjustments) {
        return;
    }
    match crate::settings_paste::merge_paths(adjustments, hand, &PROFILE_PATHS) {
        Ok(followed) => *adjustments = followed,
        Err(error) => tracing::warn!(%error, "job profile not followed from its anchors"),
    }
}

/// White point in mired: the temperature set, else the camera's as-shot.
fn mired(develop: &DevelopSettings, white_point: Option<f32>) -> Option<f32> {
    match develop.temperature {
        kelvin if kelvin > 0 => Some(1e6 / kelvin as f32),
        _ => white_point,
    }
}

/// Whether a develop state shows the photographer's own hand. The develop of a
/// film negative does not count: its levers answer the light of the positive,
/// the job's features that of the negative.
pub fn is_hand_edit(adjustments: &DevelopSettings) -> bool {
    !is_adaptive_profile(&adjustments.camera_profile)
        && film_negative::is_identity(&adjustments.film_negative)
        && has_user_levers(adjustments)
}

/// The photos of the job whose current develop state is the photographer's
/// own hand. Order follows `inputs`.
pub fn collect_work_anchors(inputs: &[WorkAnchorInput<'_>]) -> Vec<WorkAnchor> {
    inputs
        .iter()
        .enumerate()
        .filter_map(|(photo, input)| {
            let adjustments = input.adjustments?;
            is_hand_edit(adjustments).then(|| WorkAnchor {
                photo,
                adjustments: adjustments.clone(),
                is_bw: adjustments.is_blackwhite(),
                white_point: input.white_point,
                capture_ts: input.capture_ts,
                light: input.light,
            })
        })
        .collect()
}

/// Log the anchors found and how many photos follow them.
pub fn log_bindings(anchors: &[WorkAnchor], bindings: &[Option<AnchorBinding>]) {
    tracing::info!(
        target: "redlnx_engine::work_anchors",
        anchors = anchors.len(),
        bw_anchors = anchors.iter().filter(|anchor| anchor.is_bw).count(),
        timed_anchors = anchors.iter().filter(|anchor| anchor.capture_ts.is_some()).count(),
        lit_anchors = anchors.iter().filter(|anchor| anchor.light.is_some()).count(),
        photos = bindings.len(),
        bound = bindings.iter().flatten().count(),
        "work anchors: the job read from the photos edited by hand"
    );
}
