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

//! Which trained style answers for a job, read continuously off the scene
//! model's scores instead of a top-1 label.
//!
//! A kind is the mean score per `axis:value` on [`KIND_AXES`] over a set of
//! photos: a style's training photos, or a job (the open photo and the ones
//! taken around it). A style covers a job when the two kinds are at least as
//! alike as the style's own training photos are to their mean.

use std::collections::{BTreeMap, HashMap};

use redlnx_common::{SceneSignature, StyleProfile};
use redlnx_ml::scene_labels::{scene_label_for_type, scene_type_from_axes};
use redlnx_ml::scene_multiaxis::prediction_from_flat;

use super::training::weighted_quantile;

/// Scene-model axes that tell the kind of a photo, by the model's own names.
pub const KIND_AXES: [&str; 3] = ["event", "subject", "environment"];

/// How many photos nearest in capture time tell a photo's job together with
/// it.
pub const JOB_NEIGHBOURS: usize = 20;

/// The window around a photo's capture time its job's photos are taken in,
/// the one `Store::job_neighbours` reads.
pub const JOB_GAP_SECS: i64 = 3 * 3600;

/// Share of a style's training photos left farther from its signature than
/// its reach: the lower it is, the wider the style covers.
pub const REACH_QUANTILE: f32 = 0.10;

/// The kind of `photos`, each given as its `ImageFeatures::axis_scores`: the
/// mean score per `axis:value` on [`KIND_AXES`] over the photos the scene
/// model read. Empty when it read none.
pub fn kind_scores<'a>(
    photos: impl IntoIterator<Item = &'a [(String, String, f32)]>,
) -> BTreeMap<String, f32> {
    let mut scores: BTreeMap<String, f32> = BTreeMap::new();
    let mut read = 0usize;
    for axis_scores in photos {
        let mut scored = false;
        for (axis, value, score) in axis_scores {
            if KIND_AXES.contains(&axis.as_str()) && score.is_finite() && *score > 0.0 {
                *scores.entry(format!("{axis}:{value}")).or_default() += score;
                scored = true;
            }
        }
        read += usize::from(scored);
    }
    for score in scores.values_mut() {
        *score /= read as f32;
    }
    scores
}

/// The value of `axis` a kind ([`kind_scores`]) scores highest: the
/// majority of its photos on that axis. `None` when the kind holds no score
/// on it.
pub fn kind_top(kind: &BTreeMap<String, f32>, axis: &str) -> Option<String> {
    let prefix = format!("{axis}:");
    kind.iter()
        .filter_map(|(key, score)| Some((key.strip_prefix(&prefix)?, *score)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(value, _)| value.to_string())
}

fn axis_total(kind: &BTreeMap<String, f32>, prefix: &str) -> f32 {
    kind.iter()
        .filter(|(key, _)| key.starts_with(prefix))
        .map(|(_, score)| *score)
        .sum()
}

/// How alike two kinds are, 0 to 1: the Bhattacharyya coefficient of their
/// score distributions on each of [`KIND_AXES`], each normalised to sum 1,
/// averaged over the axes. An axis either kind has no score on counts 0.
pub fn affinity(a: &BTreeMap<String, f32>, b: &BTreeMap<String, f32>) -> f32 {
    let coefficient = |axis: &&str| {
        let prefix = format!("{axis}:");
        let mass = axis_total(a, &prefix) * axis_total(b, &prefix);
        if mass <= 0.0 {
            return 0.0;
        }
        a.iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .filter_map(|(key, score)| Some((score * b.get(key)?).sqrt()))
            .sum::<f32>()
            / mass.sqrt()
    };
    KIND_AXES.iter().map(coefficient).sum::<f32>() / KIND_AXES.len() as f32
}

/// The signature of a style's training photos: their kind, as reach the
/// [`REACH_QUANTILE`] of each photo's own affinity to it, and the share of
/// each scene type, each photo typed by the scene model's projection of its
/// scores ([`scene_type_from_axes`]), as the Train invitation types a job's
/// photos. `None` when the scene model read none of them.
pub fn scene_signature<'a>(
    photos: impl IntoIterator<Item = &'a [(String, String, f32)]> + Clone,
) -> Option<SceneSignature> {
    let scores = kind_scores(photos.clone());
    let mut affinities = Vec::new();
    let mut scenes: BTreeMap<String, f32> = BTreeMap::new();
    for photo in photos {
        let own = kind_scores([photo]);
        if own.is_empty() {
            continue;
        }
        affinities.push((affinity(&own, &scores), 1.0));
        let scene = scene_type_from_axes(&prediction_from_flat(photo));
        *scenes
            .entry(scene_label_for_type(scene).to_string())
            .or_default() += 1.0;
    }
    let read = affinities.len() as f32;
    for share in scenes.values_mut() {
        *share /= read;
    }
    let reach = weighted_quantile(affinities, REACH_QUANTILE)?;
    Some(SceneSignature {
        scores,
        reach,
        scenes,
    })
}

/// Whether `style` covers a job of kind `job`: the job is within reach of
/// its signature. A style without a signature covers none; a job the scene
/// model did not read has affinity 0 with every style, below any reach.
pub fn covers(style: &StyleProfile, job: &BTreeMap<String, f32>) -> bool {
    style
        .scene_signature
        .as_ref()
        .is_some_and(|signature| affinity(job, &signature.scores) >= signature.reach)
}

/// The style that answers for a job of kind `job`: among the styles that
/// cover it, but those the photographer took out of Auto smart
/// (`StyleProfile::smart_auto_off`), the one the photographer applied to the
/// most photos (`usage`, per pack id), then the one trained on more photos.
/// `None` when none does.
pub fn choose_style<'a>(
    styles: &'a [StyleProfile],
    usage: &HashMap<String, i64>,
    job: &BTreeMap<String, f32>,
) -> Option<&'a StyleProfile> {
    styles
        .iter()
        .filter(|style| !style.smart_auto_off && covers(style, job))
        .max_by_key(|style| {
            let used = style
                .pack_id
                .as_ref()
                .and_then(|pack_id| usage.get(pack_id));
            let trained = style
                .adaptive_model
                .as_ref()
                .map_or(0, |model| model.training_samples);
            (used.copied().unwrap_or(0), trained)
        })
}
