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

//! What a style learns from the photographer's corrections of the photos it
//! developed: a shift per lever, kept beside the trained style and added on
//! top of its prediction ([`apply`]). A develop's record says what the style
//! wrote on each lever and what its learned correction and the job's
//! corrections added then ([`RecordWrite::shift`]): the photographer's
//! correction is the lever now against the style's own value, the one written
//! less that shift, so photos written under different learned corrections, or
//! moved by their job, read alike. Nothing here opens a photo.
//!
//! Job by job: a job's typical correction of a lever is the weighted median of
//! its photos', newer photos weighing more. The constant shift pools the jobs'
//! typical corrections, shrunk toward none ([`PRIOR_PHOTOS`]), and is applied
//! once [`MIN_JOBS`] jobs agree with it. On the levers the photographer sets
//! for the photo's light ([`FOLLOW_LIGHT`]) the correction can follow the
//! photo instead: a regression on the light the style read on it, saved on
//! the record ([`RecordWrite::light`]), takes the constant's place when,
//! leaving one job out at a time, it predicts the left-out jobs' corrections
//! better than the same regression without the light.
//!
//! The Personal Base, the style of the jobs no trained style covers, answers
//! with the light the Auto decides over it: it learns from the tone levers the
//! Auto wrote as from its own ([`learns_from`]), and its edit and correction
//! land on top of the Auto's values ([`over_auto`]).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use redlnx_common::{
    DevelopSettings, LearnedCorrection, LearnedLayer, LearnedLever, LearnedLight, RecordWrite,
    SliderSupport, StyleEdit, Writer,
};
use redlnx_render::operators::basic::film_negative;

use crate::adaptive_model::features::LIGHT_OFFSET_COLUMNS;
use crate::adaptive_model::training::{fit_huber_ridge_rows, light_step, weighted_quantile};
use crate::adaptive_model::white_balance_offsets::predict_axis;
use crate::adaptive_model::work_anchors::GRADING_HUES;
use crate::adaptive_model::{DETAIL_SPECS, SLIDER_SPECS, SliderSpec, is_white_balance_slider};
use crate::auto_develop::{TONE_LEVERS, VERSION};
use crate::auto_white_archive::MEASURE_VERSION;
use crate::develop_record::{ACCEPTED_LEVER_WEIGHT, has_user_levers, same};

/// A correction weighs half as much for every this many photos of the style
/// corrected after it. Measured on reference develops in their order of work:
/// weighted so, the corrections took off 61-62% of the error, against 14% with
/// every correction weighing the same.
const HALF_LIFE_PHOTOS: f32 = 50.0;

/// The shift starts from none with the weight of this many photos. Measured
/// on the same develops: the same error as no prior from ten photos on.
const PRIOR_PHOTOS: f32 = 2.0;

/// Jobs whose typical correction must agree for a lever to be applied: one
/// job alone never changes the style.
const MIN_JOBS: usize = 2;

/// Photos with the lever corrected a job needs for its typical correction to
/// agree: the median of five tolerates two wrong corrections and follows a
/// third.
const MIN_JOB_CORRECTIONS: usize = 5;

/// The levers set for the photo's light, whose correction can follow it:
/// exposure, Highlights, Shadows and the white. Measured on the same
/// develops, the regression on the light took exposure from 0.314 to 0.252 EV
/// and Shadows from 21.8 to 10.6, the white from 16.9 to 11.2 mired; Whites,
/// Blacks and the look are habits, held constant.
const FOLLOW_LIGHT: [&str; 5] = ["exposure", "highlights", "shadows", "temperature", "tint"];

/// In the regression on the light a correction weighs half as much for every
/// this many photos of the style corrected after it.
const LIGHT_HALF_LIFE_PHOTOS: f32 = 150.0;

/// Photos with the lever corrected before the regression on the light is
/// weighed: on the same develops it took nothing off the constant below this
/// many.
const MIN_LIGHT_CORRECTIONS: usize = 50;

/// A develop a style wrote, as it stands now.
pub struct WrittenPhoto<'a> {
    pub develop: &'a DevelopSettings,
    /// The job it belongs to: photos of one job share it.
    pub job: &'a str,
    /// When the develop was saved.
    pub saved: DateTime<Utc>,
}

/// One job's votes on one lever.
#[derive(Default)]
struct Votes {
    /// Each photo's correction and weight.
    corrections: Vec<(f32, f32)>,
    /// Photos with the lever corrected rather than accepted.
    corrected: usize,
}

/// One photo's correction of a lever, with the light the style read on it.
struct LightVote<'a> {
    job: &'a str,
    row: &'a [f32],
    correction: f32,
    /// The photo's recency in the regression ([`LIGHT_HALF_LIFE_PHOTOS`]).
    light_recency: f32,
    /// 1 corrected, [`ACCEPTED_LEVER_WEIGHT`] accepted.
    weight: f32,
    corrected: bool,
}

/// One kind's votes: by lever and job for the constant, by lever for the
/// regression on the light.
#[derive(Default)]
struct KindVotes<'a> {
    jobs: BTreeMap<(&'static str, &'a str), Votes>,
    light: BTreeMap<&'static str, Vec<LightVote<'a>>>,
}

/// The regression on the light weighed on the left-out jobs.
struct Weighed {
    /// The share of the error of the regression without the light it takes
    /// off.
    gain: f32,
    /// Jobs it was weighed on.
    jobs: usize,
    /// Fitted on every job when it predicted better.
    light: Option<LearnedLight>,
}

/// The levers a style learns a correction of: the sliders but the grading
/// hues, whose mean is a colour nobody chose, and the Detail levers.
fn learnable() -> impl Iterator<Item = &'static SliderSpec> {
    SLIDER_SPECS
        .iter()
        .filter(|spec| GRADING_HUES.iter().all(|(hue, _)| *hue != spec.key))
        .chain(DETAIL_SPECS.iter())
}

/// A lever's value on the scale its correction is read on, and back: the
/// temperature in mired. `None` for a temperature left as shot.
fn on_scale(spec: &SliderSpec, value: f32) -> Option<f32> {
    if spec.key == "temperature" {
        (value > 0.0).then(|| 1e6 / value)
    } else {
        Some(value)
    }
}

/// Whether the style `model_id` of the pack `pack_id` learns from `key` as
/// `write` left it: every lever of its own write; with `auto`, for the
/// Personal Base, also each tone lever of a write of the Auto's current
/// decision, the light the Auto decides over it ([`over_auto`]). Not the
/// Auto's white: the Auto never decides it over a style, and a correction
/// learned against it would add to the style's own white.
fn learns_from(write: &RecordWrite, pack_id: &str, model_id: &str, auto: bool, key: &str) -> bool {
    match &write.by {
        Writer::Style {
            pack_id: pack,
            model_id: model,
            ..
        } => pack == pack_id && model == model_id,
        Writer::Auto { version, .. } => auto && *version == VERSION && TONE_LEVERS.contains(&key),
        Writer::Paste | Writer::SetMatch => false,
    }
}

/// Whether [`learn`] reads `photo` for `model_id`, a style of the pack
/// `pack_id`: a develop with a lever of the photographer's and a write the
/// style learns from ([`learns_from`]), not of a film negative, whose light
/// the style misread.
pub fn reads(photo: &WrittenPhoto<'_>, pack_id: &str, model_id: &str, auto: bool) -> bool {
    has_user_levers(photo.develop)
        && film_negative::is_identity(&photo.develop.film_negative)
        && photo.develop.record.as_ref().is_some_and(|record| {
            record.writes.iter().any(|write| {
                write
                    .levers
                    .keys()
                    .any(|key| learns_from(write, pack_id, model_id, auto, key))
            })
        })
}

/// What `model_id`, a style of the pack `pack_id`, learned from `photos`,
/// newest save first. A photo with no lever of the photographer's says
/// nothing; on one that has, a lever left where the style wrote it weighs
/// [`ACCEPTED_LEVER_WEIGHT`], and an accepted white nothing. A photo whose
/// light the style did not read, or read with measures of another version
/// or in a row of another length, takes no part in the regression on the
/// light. A lever in `resets`, reset by the photographer alone, learns only
/// from the photos saved after its reset. With `auto`, for the Personal
/// Base, the tone levers the Auto wrote count as the style's
/// ([`learns_from`]); on a write of the Auto alone the style's own value is
/// the Auto's with the style's `edit` of now, as
/// [`over_auto`] would land it, so an edit is not counted again by the
/// corrections it already expresses.
pub fn learn<'a>(
    pack_id: &str,
    model_id: &str,
    auto: bool,
    edit: Option<&StyleEdit>,
    photos: &[WrittenPhoto<'a>],
    resets: &BTreeMap<String, DateTime<Utc>>,
) -> LearnedCorrection {
    let learns = |write: &RecordWrite, key: &str| learns_from(write, pack_id, model_id, auto, key);
    // Colour then black-and-white.
    let mut votes: [KindVotes<'a>; 2] = Default::default();
    let mut newer = [0usize; 2];
    for photo in photos {
        let Some(record) = photo
            .develop
            .record
            .as_ref()
            .filter(|_| reads(photo, pack_id, model_id, auto))
        else {
            continue;
        };
        let auto_edited = edit
            .filter(|_| auto)
            .map(|edit| auto_with_edit(photo.develop, &record.writes, edit));
        let kind = usize::from(photo.develop.is_blackwhite());
        let recency = 0.5_f32.powf(newer[kind] as f32 / HALF_LIFE_PHOTOS);
        let light_recency = 0.5_f32.powf(newer[kind] as f32 / LIGHT_HALF_LIFE_PHOTOS);
        newer[kind] += 1;
        for spec in learnable() {
            // A lever is in one write at most.
            let Some((write, written)) = record
                .writes
                .iter()
                .find_map(|write| Some((write, *write.levers.get(spec.key)?)))
            else {
                continue;
            };
            if !learns(write, spec.key) {
                continue;
            }
            let row = write
                .light
                .as_ref()
                .filter(|light| {
                    light.version == MEASURE_VERSION && light.row.len() == LIGHT_OFFSET_COLUMNS
                })
                .map(|light| light.row.as_slice());
            if resets
                .get(spec.key)
                .is_some_and(|reset| photo.saved <= *reset)
            {
                continue;
            }
            let stands = (spec.getter)(photo.develop);
            let corrected = !same(spec.key, written, stands);
            let weight = if corrected {
                1.0
            } else if is_white_balance_slider(spec.key) {
                continue;
            } else {
                ACCEPTED_LEVER_WEIGHT
            };
            let own = match (&write.by, &auto_edited) {
                (
                    Writer::Auto {
                        personal: false, ..
                    },
                    Some(auto_edited),
                ) => (spec.getter)(auto_edited),
                // A lever the shift does not name was moved by neither.
                _ => written - write.shift.get(spec.key).copied().unwrap_or(0.0),
            };
            let (Some(stands), Some(own)) = (on_scale(spec, stands), on_scale(spec, own)) else {
                continue;
            };
            let correction = stands - own;
            let job = votes[kind].jobs.entry((spec.key, photo.job)).or_default();
            job.corrections.push((correction, recency * weight));
            job.corrected += usize::from(corrected);
            if let Some(row) = row.filter(|_| FOLLOW_LIGHT.contains(&spec.key)) {
                votes[kind]
                    .light
                    .entry(spec.key)
                    .or_default()
                    .push(LightVote {
                        job: photo.job,
                        row,
                        correction,
                        light_recency,
                        weight,
                        corrected,
                    });
            }
        }
    }
    let [colour, black_white] = votes.map(|votes| layer(&votes));
    LearnedCorrection {
        colour,
        black_white,
    }
}

/// A job's typical correction, the weighted median of its photos', and its
/// weight.
fn typical(corrections: &[(f32, f32)]) -> Option<(f32, f32)> {
    let weight = corrections.iter().map(|(_, weight)| weight).sum::<f32>();
    Some((weighted_quantile(corrections.to_vec(), 0.5)?, weight))
}

/// `develop` with the tone levers the Auto alone wrote back on its values and
/// `edit` landed on them.
fn auto_with_edit(
    develop: &DevelopSettings,
    writes: &[RecordWrite],
    edit: &StyleEdit,
) -> DevelopSettings {
    let mut own = develop.clone();
    let alone = writes.iter().filter(|write| {
        matches!(
            write.by,
            Writer::Auto {
                personal: false,
                ..
            }
        )
    });
    for write in alone {
        for spec in learnable().filter(|spec| TONE_LEVERS.contains(&spec.key)) {
            if let Some(written) = write.levers.get(spec.key) {
                (spec.setter)(&mut own, *written);
            }
        }
    }
    edit.apply(&mut own);
    own
}

/// The jobs' typical corrections pooled, shrunk toward none.
fn pooled(jobs: impl IntoIterator<Item = (f32, f32)>) -> f32 {
    let (sum, weight) = jobs
        .into_iter()
        .fold((0.0, 0.0), |(sum, total), (typical, weight)| {
            (sum + typical * weight, total + weight)
        });
    sum / (PRIOR_PHOTOS + weight)
}

/// One kind's levers from its votes. A lever whose regression on the light
/// predicted the left-out jobs better is applied with it; otherwise a constant beyond the
/// record's step is applied once [`MIN_JOBS`] jobs agree with it, and waits
/// before.
fn layer(votes: &KindVotes<'_>) -> LearnedLayer {
    let mut layer = LearnedLayer::default();
    for spec in learnable() {
        // Each job's typical correction, its weight and its photos corrected.
        let jobs: Vec<(f32, f32, usize)> = votes
            .jobs
            .iter()
            .filter(|((key, _), _)| *key == spec.key)
            .filter_map(|(_, job)| {
                let (typical, weight) = typical(&job.corrections)?;
                Some((typical, weight, job.corrected))
            })
            .collect();
        let photos: usize = jobs.iter().map(|(_, _, corrected)| corrected).sum();
        let shift = pooled(jobs.iter().map(|(typical, weight, _)| (*typical, *weight)));
        let weighed = votes
            .light
            .get(spec.key)
            .and_then(|light| weigh_light(spec, light));
        let held_out_gain = weighed.as_ref().map(|weighed| weighed.gain);
        if let Some(Weighed {
            jobs,
            light: Some(light),
            ..
        }) = weighed
        {
            layer.levers.push(LearnedLever {
                key: spec.key.to_string(),
                shift,
                jobs: jobs as u32,
                photos: photos as u32,
                held_out_gain,
                light: Some(light),
            });
            continue;
        }
        if photos == 0 || same(spec.key, shift, 0.0) {
            continue;
        }
        let agreeing = jobs
            .iter()
            .filter(|(typical, _, corrected)| {
                *corrected >= MIN_JOB_CORRECTIONS
                    && typical.signum() == shift.signum()
                    && !same(spec.key, *typical, 0.0)
            })
            .count();
        let lever = LearnedLever {
            key: spec.key.to_string(),
            shift,
            jobs: agreeing as u32,
            photos: photos as u32,
            held_out_gain,
            light: None,
        };
        if agreeing >= MIN_JOBS {
            layer.levers.push(lever);
        } else {
            layer.waiting.push(lever);
        }
    }
    layer
}

/// The regression on the light weighed against the same regression without
/// the light: each job with [`MIN_JOB_CORRECTIONS`] photos corrected is left
/// out in turn, both are fitted on the other jobs, and their errors on it are
/// summed, each photo by its lever's weight. With everything but the light
/// alike, the light is kept only when it predicts the left-out jobs better;
/// a tie keeps the constant. Kept, it is fitted then on every job. `None`
/// with fewer than [`MIN_LIGHT_CORRECTIONS`] photos corrected, fewer than
/// [`MIN_JOBS`] such jobs, or a fit that cannot be made.
fn weigh_light(spec: &SliderSpec, votes: &[LightVote<'_>]) -> Option<Weighed> {
    let mut corrected: BTreeMap<&str, usize> = BTreeMap::new();
    for vote in votes {
        *corrected.entry(vote.job).or_default() += usize::from(vote.corrected);
    }
    let held: Vec<&str> = corrected
        .iter()
        .filter(|(_, count)| **count >= MIN_JOB_CORRECTIONS)
        .map(|(job, _)| *job)
        .collect();
    if corrected.values().sum::<usize>() < MIN_LIGHT_CORRECTIONS || held.len() < MIN_JOBS {
        return None;
    }
    let (mut light_error, mut flat_error) = (0.0_f32, 0.0_f32);
    for job in &held {
        let (out, kept): (Vec<&LightVote<'_>>, Vec<&LightVote<'_>>) =
            votes.iter().partition(|vote| vote.job == *job);
        let light = fit_light(spec, &kept, true)?;
        let flat = fit_light(spec, &kept, false)?;
        for vote in out {
            let predicted = |fit: &LearnedLight, row: &[f32]| {
                predict_axis(
                    &fit.regression,
                    fit.regression.intercept,
                    fit.support,
                    Some(row),
                )
            };
            light_error += vote.weight * (vote.correction - predicted(&light, vote.row)).abs();
            flat_error += vote.weight * (vote.correction - predicted(&flat, &NO_LIGHT)).abs();
        }
    }
    let gain = if flat_error > 0.0 {
        1.0 - light_error / flat_error
    } else {
        0.0
    };
    let light = if light_error < flat_error {
        Some(fit_light(spec, &votes.iter().collect::<Vec<_>>(), true)?)
    } else {
        None
    };
    Some(Weighed {
        gain,
        jobs: held.len(),
        light,
    })
}

/// The one column the regression without the light reads, with no spread:
/// the fit keeps its intercept, the weighted Huber mean of the corrections.
const NO_LIGHT: [f32; 1] = [0.0];

/// The regression on the light of `votes`, or without it: the Huber ridge
/// the style's own light answer is fitted with, each photo by its lever's
/// weight and its [`LIGHT_HALF_LIFE_PHOTOS`] recency, bounded by the weighted
/// p2–p98 of the corrections as the style's answers are by their support.
fn fit_light(spec: &SliderSpec, votes: &[&LightVote<'_>], light: bool) -> Option<LearnedLight> {
    let rows: Vec<&[f32]> = votes
        .iter()
        .map(|vote| if light { vote.row } else { &NO_LIGHT[..] })
        .collect();
    let corrections: Vec<f32> = votes.iter().map(|vote| vote.correction).collect();
    let weights: Vec<f32> = votes
        .iter()
        .map(|vote| vote.light_recency * vote.weight)
        .collect();
    let travel = spec.max - spec.min;
    let regression = fit_huber_ridge_rows(
        &rows,
        &corrections,
        &weights,
        light_step(spec.key),
        -travel,
        travel,
    )?;
    let values: Vec<(f32, f32)> = corrections.into_iter().zip(weights).collect();
    let lower = weighted_quantile(values.clone(), 0.02)?;
    let upper = weighted_quantile(values, 0.98)?;
    Some(LearnedLight {
        regression,
        support: SliderSupport {
            lower: lower.min(upper),
            upper: lower.max(upper),
        },
    })
}

/// Move a prediction by the learned correction of its kind, colour or
/// black-and-white as the prediction decided. A lever that follows the light
/// answers `light`, the photo's light columns; on a photo whose light is not
/// known it takes its constant shift.
pub(crate) fn apply(
    adjustments: &mut DevelopSettings,
    learned: &LearnedCorrection,
    light: Option<&[f32]>,
) {
    let layer = if adjustments.is_blackwhite() {
        &learned.black_white
    } else {
        &learned.colour
    };
    for spec in learnable() {
        let Some(lever) = layer.levers.iter().find(|lever| lever.key == spec.key) else {
            continue;
        };
        let shift = match &lever.light {
            Some(answer) => predict_axis(&answer.regression, lever.shift, answer.support, light),
            None => lever.shift,
        };
        if let Some(value) = on_scale(spec, (spec.getter)(adjustments))
            .map(|value| value + shift)
            .and_then(|value| on_scale(spec, value))
        {
            (spec.setter)(adjustments, value);
        }
    }
}

/// What the learned correction and the job's corrections added to `own`, the
/// style's value on the photo, to make `developed`, on the levers they moved:
/// the record's [`RecordWrite::shift`].
pub(crate) fn shift(own: &DevelopSettings, developed: &DevelopSettings) -> BTreeMap<String, f32> {
    learnable()
        .filter_map(|spec| {
            let shift = (spec.getter)(developed) - (spec.getter)(own);
            (shift != 0.0).then(|| (spec.key.to_string(), shift))
        })
        .collect()
}

/// The Personal Base on top of the light the Auto decided over it: on each
/// tone lever a write of the Auto holds, the photographer's `edit` of the
/// style, then its `learned` correction, land on the Auto's value as they
/// land on the style's own value in a plan. The write keeps the value left,
/// with what the correction added as its shift, so a correction of the
/// photographer is read against the Auto's value with the edit. The Auto's
/// decision itself is not touched.
pub fn over_auto(
    adjustments: &mut DevelopSettings,
    edit: Option<&StyleEdit>,
    learned: &LearnedCorrection,
) {
    let Some(mut record) = adjustments.record.take() else {
        return;
    };
    let mut own = adjustments.clone();
    if let Some(edit) = edit {
        edit.apply(&mut own);
    }
    let mut corrected = own.clone();
    apply(&mut corrected, learned, None);
    let auto = record
        .writes
        .iter_mut()
        .filter(|write| matches!(write.by, Writer::Auto { .. }));
    for write in auto {
        if let Writer::Auto { personal, .. } = &mut write.by {
            *personal = true;
        }
        for spec in learnable().filter(|spec| TONE_LEVERS.contains(&spec.key)) {
            let Some(written) = write.levers.get_mut(spec.key) else {
                continue;
            };
            let value = (spec.getter)(&corrected);
            *written += value - (spec.getter)(adjustments);
            let shift = value - (spec.getter)(&own);
            if shift != 0.0 {
                write.shift.insert(spec.key.to_string(), shift);
            }
            (spec.setter)(adjustments, value);
        }
    }
    adjustments.record = Some(record);
}
