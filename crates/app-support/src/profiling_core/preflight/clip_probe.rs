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

//! Does CLIP see more than our scene model, and where?
//!
//! A measurement, not a product surface. It scores the library's own stored
//! vectors (never re-embedded, so it measures the index the product queries)
//! against two prompt sets, beside the multi-axis scene model's output:
//!
//!   * the scene model's axis values, for agreement on a shared label space;
//!   * a genre vocabulary the scene taxonomy cannot express (getting ready,
//!     ceremony, speech, first dance, …), from `crates/engine/assets/clip_vocab/`.
//!
//! SigLIP cosines sit in a narrow band and their absolute value means nothing:
//! only ranking and top-1 margin carry information. The report leads with
//! margins and agreement rates and shows vocabulary as a softmax share;
//! `probe.json` keeps the raw cosines.

use std::collections::BTreeMap;
use std::path::Path;

use redlnx_ml::clip::{ClipTextual, DEFAULT_CLIP_MODEL, clip_cache_dir, cosine_similarity};
use serde::Serialize;

use super::semantic_index;
use crate::profiling_core::sample_dump::DumpedSample;

mod render;

pub use redlnx_engine::clip_vocab::{DEFAULT_VOCABULARY, Prompt, Vocabulary};

/// Display scale of the per-photo softmax over the vocabulary: an unscaled
/// softmax over cosines a few hundredths apart is flat. The exported towers
/// lack the learned logit scale, so this is SigLIP's canonical magnitude. It
/// never changes the ranking.
const SOFTMAX_SCALE: f32 = 100.0;

/// Prompt set per scene axis, keyed by axis name.
type AxisPrompts = BTreeMap<String, Vec<Prompt>>;

/// The three axes the per-photo table shows. The remaining heads are
/// conditional subtypes (sport/perf/concert) that fire on every photo whatever
/// the event is, so they belong in the aggregate table, not next to a thumb.
const PRIMARY_AXES: &[&str] = &["subject", "environment", "event"];

#[derive(Debug, Clone, Serialize)]
pub struct AxisAgreement {
    pub axis: String,
    pub values: usize,
    pub agreed: usize,
    pub total: usize,
    pub agreement_pct: f32,
    /// Mean top-1 margin of the CLIP ranking over this axis' values.
    pub clip_mean_margin: f32,
    pub scene_mean_margin: f32,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VocabularyHit {
    pub label: String,
    pub top1_photos: usize,
    /// Raw SigLIP cosine, averaged over the photos this label won.
    pub mean_score: f32,
    /// The same photos' softmax share of this label — the readable number.
    pub mean_share: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhotoComparison {
    pub file_name: String,
    pub raw_path: String,
    pub thumb: Option<String>,
    /// Per primary axis: (axis, scene top-1, scene score, clip top-1, clip margin).
    pub axes: Vec<(String, String, f32, String, f32)>,
    /// Top vocabulary labels as (label, softmax share over the whole vocabulary).
    pub vocabulary_top: Vec<(String, f32)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeSummary {
    pub photos: usize,
    pub embedded: usize,
    pub model_id: String,
    pub genre: String,
    pub vocabulary_status: String,
    pub vocabulary_labels: usize,
    pub axes: Vec<AxisAgreement>,
    pub vocabulary: Vec<VocabularyHit>,
    pub vocabulary_mean_margin: f32,
    #[serde(skip)]
    pub comparisons: Vec<PhotoComparison>,
}

/// Run the probe over a dumped sample set and write `index.html` + `probe.json`
/// (+ `thumbs/`) into `out_dir`.
pub fn run(
    samples: &[DumpedSample],
    out_dir: &Path,
    workers: usize,
    vocabulary: &Vocabulary,
) -> Result<ProbeSummary, String> {
    std::fs::create_dir_all(out_dir.join("thumbs"))
        .map_err(|error| format!("cannot create '{}': {error}", out_dir.display()))?;

    let paths: Vec<String> = samples
        .iter()
        .map(|sample| sample.raw_path.clone())
        .collect();
    let embeddings = semantic_index::clip_embeddings(&paths)?;
    if embeddings.is_empty() {
        return Err("no CLIP embedding found for the sampled photos".to_string());
    }

    let engine = ClipTextual::load(&clip_cache_dir(DEFAULT_CLIP_MODEL))
        .map_err(|error| format!("CLIP text tower unavailable: {error}"))?;
    let axis_vocabulary = axis_vocabulary(samples);
    let axis_prompts = embed_axis_prompts(&engine, &axis_vocabulary)?;
    let genre_prompts = vocabulary.embed_textual(&engine)?;

    let thumbs = super::extract_thumbs(out_dir, samples, workers);
    let mut comparisons = Vec::new();
    let mut agreement: BTreeMap<String, (usize, usize, f32, f32)> = BTreeMap::new();
    let mut genre_counts: BTreeMap<String, (usize, f32, f32)> = BTreeMap::new();
    let mut genre_margins = Vec::new();

    for (sample, thumb) in samples.iter().zip(thumbs) {
        let Some(image) = embeddings.get(&sample.raw_path) else {
            continue;
        };
        let scene = scene_tops(sample);
        let mut axes = Vec::new();
        for axis in axis_vocabulary.keys() {
            let Some(prompts) = axis_prompts.get(axis) else {
                continue;
            };
            let clip = rank(image, prompts);
            let (clip_top, clip_margin) = top_and_margin(&clip);
            let (scene_top, scene_score, scene_margin) = scene
                .get(axis)
                .cloned()
                .unwrap_or_else(|| ("-".to_string(), 0.0, 0.0));
            let entry = agreement.entry(axis.clone()).or_insert((0, 0, 0.0, 0.0));
            entry.1 += 1;
            if clip_top == scene_top {
                entry.0 += 1;
            }
            entry.2 += clip_margin;
            entry.3 += scene_margin;
            if PRIMARY_AXES.contains(&axis.as_str()) {
                axes.push((axis.clone(), scene_top, scene_score, clip_top, clip_margin));
            }
        }
        axes.sort_by_key(|(axis, ..)| {
            PRIMARY_AXES
                .iter()
                .position(|primary| primary == axis)
                .unwrap_or(usize::MAX)
        });

        let genre = rank(image, &genre_prompts);
        let (_, genre_margin) = top_and_margin(&genre);
        genre_margins.push(genre_margin);
        let shares = softmax(&genre);
        let vocabulary_top: Vec<(String, f32)> = shares.iter().take(3).cloned().collect();
        if let (Some((label, cosine)), Some((_, share))) = (genre.first(), shares.first()) {
            let entry = genre_counts.entry(label.clone()).or_insert((0, 0.0, 0.0));
            entry.0 += 1;
            entry.1 += cosine;
            entry.2 += share;
        }

        comparisons.push(PhotoComparison {
            file_name: Path::new(&sample.raw_path)
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| sample.raw_path.clone()),
            raw_path: sample.raw_path.clone(),
            thumb,
            axes,
            vocabulary_top,
        });
    }

    let axes: Vec<AxisAgreement> = agreement
        .into_iter()
        .map(
            |(axis, (agreed, total, clip_margin, scene_margin))| AxisAgreement {
                values: axis_vocabulary
                    .get(&axis)
                    .map(|values| values.len())
                    .unwrap_or(0),
                agreement_pct: if total > 0 {
                    agreed as f32 / total as f32 * 100.0
                } else {
                    0.0
                },
                clip_mean_margin: mean(clip_margin, total),
                scene_mean_margin: mean(scene_margin, total),
                primary: PRIMARY_AXES.contains(&axis.as_str()),
                axis,
                agreed,
                total,
            },
        )
        .collect();
    let hits: Vec<VocabularyHit> = genre_counts
        .into_iter()
        .map(|(label, (photos, score_sum, share_sum))| VocabularyHit {
            label,
            top1_photos: photos,
            mean_score: mean(score_sum, photos),
            mean_share: mean(share_sum, photos),
        })
        .collect();

    let summary = ProbeSummary {
        photos: comparisons.len(),
        embedded: embeddings.len(),
        model_id: DEFAULT_CLIP_MODEL.to_string(),
        genre: vocabulary.genre.clone(),
        vocabulary_status: vocabulary.status.clone(),
        vocabulary_labels: vocabulary.labels.len(),
        axes,
        vocabulary: hits,
        vocabulary_mean_margin: mean(genre_margins.iter().sum::<f32>(), genre_margins.len()),
        comparisons,
    };

    let json = serde_json::to_vec_pretty(&summary).map_err(|error| error.to_string())?;
    std::fs::write(out_dir.join("probe.json"), json).map_err(|error| error.to_string())?;
    std::fs::write(out_dir.join("index.html"), render::render(&summary))
        .map_err(|error| error.to_string())?;
    Ok(summary)
}

/// Every `(axis, values)` the scene model emitted; the dump carries the full
/// per-axis distribution, so no model reload is needed.
fn axis_vocabulary(samples: &[DumpedSample]) -> BTreeMap<String, Vec<String>> {
    let mut vocabulary: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for sample in samples {
        for (axis, value, _) in &sample.axis_scores {
            let values = vocabulary.entry(axis.clone()).or_default();
            if !values.contains(value) {
                values.push(value.clone());
            }
        }
    }
    for values in vocabulary.values_mut() {
        values.sort();
    }
    vocabulary
}

fn embed_axis_prompts(
    engine: &ClipTextual,
    vocabulary: &BTreeMap<String, Vec<String>>,
) -> Result<AxisPrompts, String> {
    vocabulary
        .iter()
        .map(|(axis, values)| {
            let prompts = values
                .iter()
                .map(|value| {
                    let text = format!("a photo of {}", value.replace('-', " "));
                    engine
                        .embed_text(&text)
                        .map(|vector| (value.clone(), vector))
                        .map_err(|error| format!("clip text embed '{text}': {error}"))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok((axis.clone(), prompts))
        })
        .collect()
}

/// Scene model top-1 per axis, with the margin over the runner-up.
fn scene_tops(sample: &DumpedSample) -> BTreeMap<String, (String, f32, f32)> {
    let mut per_axis: BTreeMap<String, Vec<(String, f32)>> = BTreeMap::new();
    for (axis, value, score) in &sample.axis_scores {
        per_axis
            .entry(axis.clone())
            .or_default()
            .push((value.clone(), *score));
    }
    per_axis
        .into_iter()
        .map(|(axis, mut scores)| {
            scores.sort_by(|left, right| right.1.total_cmp(&left.1));
            let (value, score) = scores[0].clone();
            let margin = score - scores.get(1).map(|(_, next)| *next).unwrap_or(0.0);
            (axis, (value, score, margin))
        })
        .collect()
}

fn rank(image: &[f32], prompts: &[Prompt]) -> Vec<(String, f32)> {
    let mut scored: Vec<(String, f32)> = prompts
        .iter()
        .map(|(label, text)| (label.clone(), cosine_similarity(image, text)))
        .collect();
    scored.sort_by(|left, right| right.1.total_cmp(&left.1));
    scored
}

/// Scaled softmax over a ranked list, keeping its order.
fn softmax(ranked: &[(String, f32)]) -> Vec<(String, f32)> {
    let top = ranked
        .iter()
        .map(|(_, score)| *score)
        .fold(f32::NEG_INFINITY, f32::max);
    let exponentials: Vec<f32> = ranked
        .iter()
        .map(|(_, score)| ((score - top) * SOFTMAX_SCALE).exp())
        .collect();
    let total: f32 = exponentials.iter().sum();
    ranked
        .iter()
        .zip(exponentials)
        .map(|((label, _), value)| {
            let share = if total > 0.0 { value / total } else { 0.0 };
            (label.clone(), share)
        })
        .collect()
}

fn top_and_margin(ranked: &[(String, f32)]) -> (String, f32) {
    let top = ranked
        .first()
        .map(|(label, _)| label.clone())
        .unwrap_or_default();
    let margin = match (ranked.first(), ranked.get(1)) {
        (Some((_, best)), Some((_, next))) => best - next,
        _ => 0.0,
    };
    (top, margin)
}

fn mean(sum: f32, count: usize) -> f32 {
    if count == 0 { 0.0 } else { sum / count as f32 }
}
