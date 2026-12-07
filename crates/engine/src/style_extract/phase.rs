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
//
//! Phases of a shoot as a look axis: CLIP groups the run's photos and the
//! declared genre's vocabulary names the groups, so a wedding becomes
//! getting-ready / ceremony / first-dance rather than one averaged LUT.
//! CLIP only groups and names here; it never predicts a slider.
//! What travels in the pack is the group's image centroid, not the prompt: the
//! render side compares image to image, and `model_id` gates the comparison.

use image::DynamicImage;
use redlnx_common::StyleSemanticSignature;
use redlnx_ml::clip::{
    ClipTextual, ClipVisual, DEFAULT_CLIP_MODEL, clip_cache_dir, cosine_similarity,
};

use crate::clip_vocab::{Prompt, Vocabulary, normalized_mean};

/// The look axis phases key on. At render time `phase` resolves before
/// `event`; a pack with no phases keys on `event`.
pub const LOOK_AXIS_PHASE: &str = "phase";

/// Minimum photos backing a phase for its look to enter the pack, as
/// [`super::c2::C2_MIN_CLUSTER_SUPPORT`]: below three a group cannot show its
/// look repeats. Photos of an abstained phase fall back to their `event`
/// cluster. Support, not a chosen count, caps the number of phases.
pub const PHASE_MIN_CLUSTER_SUPPORT: usize = 3;

/// Long side the image is reduced to before CLIP preprocessing. A fixed
/// intermediate keeps the train sample and the render-time query on the same
/// resampling path, so their cosines compare. SigLIP 2 needs a source well
/// above its 384px input: measured over 4571 photos, from 518 px it kept 5.7
/// of its 10 top search results, from 1024 px 8.7.
pub const CLIP_SAMPLE_DIM: u32 = 1024;

/// Cosine floor for a render-time photo to claim a phase prototype, under the
/// loosest members: over 8397 finished JPEGs (concert + wedding) every phase's
/// 5th-percentile member-to-centroid cosine fell in 0.65..0.92. A photo that
/// resembles no phase keeps its `event` key. Holds for SigLIP 2 L/16 (same
/// low tail: p1 0.729 vs 0.727 over 3754 photos).
pub const PHASE_MIN_COSINE: f32 = 0.55;

/// The genre's naming plus the CLIP visual tower, loaded once per run.
pub struct PhaseModel {
    visual: ClipVisual,
    prompts: Vec<Prompt>,
    genre: String,
    status: String,
}

impl PhaseModel {
    /// Load the vocabulary of `genre` and the required CLIP towers. `Ok(None)` =
    /// no vocabulary for that genre (or none declared): the run keeps the
    /// `event` axis, which is not a failure. `Err` = the model is installed but
    /// unusable; the caller reports it.
    pub fn load(genre: &str) -> Result<Option<Self>, String> {
        let Some(vocabulary) = Vocabulary::embedded(genre) else {
            return Ok(None);
        };
        let model_dir = clip_cache_dir(DEFAULT_CLIP_MODEL);
        if !model_dir.join("visual").join("model.onnx").is_file() {
            return Ok(None);
        }
        // Embed label prompts before loading visual weights, so only one tower
        // is resident at a time.
        let prompts = {
            let text = ClipTextual::load(&model_dir)
                .map_err(|error| format!("CLIP text tower load: {error}"))?;
            vocabulary.embed_textual(&text)?
        };
        let visual = ClipVisual::load_accelerated(&model_dir)
            .map_err(|error| format!("CLIP visual tower load: {error}"))?;
        Ok(Some(Self {
            visual,
            prompts,
            genre: vocabulary.genre,
            status: vocabulary.status,
        }))
    }

    pub fn genre(&self) -> &str {
        &self.genre
    }

    /// `curated` or `draft` — the honesty half of a phase distribution.
    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn execution_provider(&self) -> String {
        self.visual.ep()
    }

    pub fn labels(&self) -> usize {
        self.prompts.len()
    }

    /// Embed a batch of already-sampled images ([`clip_sample`]) and name each
    /// one with its top-scoring label, in input order. One failed embedding
    /// fails the batch: a partial batch would misalign the names.
    pub fn name_batch(&self, images: &[DynamicImage]) -> Result<Vec<PhaseHit>, String> {
        let embeddings = self
            .visual
            .embed_images(images)
            .map_err(|error| format!("clip image embed: {error}"))?;
        embeddings
            .into_iter()
            .map(|embedding| {
                let (label, score) = self
                    .top_label(&embedding)
                    .ok_or_else(|| "vocabulary has no labels".to_string())?;
                Ok(PhaseHit {
                    label,
                    score,
                    embedding,
                })
            })
            .collect()
    }

    fn top_label(&self, embedding: &[f32]) -> Option<(String, f32)> {
        self.prompts
            .iter()
            .map(|(label, prompt)| (label.clone(), cosine_similarity(embedding, prompt)))
            .max_by(|left, right| left.1.total_cmp(&right.1))
    }
}

/// One photo's phase: its top label, that raw SigLIP cosine (report only,
/// never a threshold: the band is narrow), and the image embedding.
#[derive(Clone, Debug)]
pub struct PhaseHit {
    pub label: String,
    pub score: f32,
    pub embedding: Vec<f32>,
}

/// The image handed to CLIP: the same bottom crop the colour sample uses (a
/// watermark must not enter either) and a bounded long side.
pub fn clip_sample(img: &DynamicImage, crop_bottom_px: u32) -> DynamicImage {
    let cropped = super::pixels::crop_bottom(img, crop_bottom_px);
    let source = cropped.as_ref().unwrap_or(img);
    // Bound, never enlarge.
    match source.width().max(source.height()) <= CLIP_SAMPLE_DIM {
        true => source.clone(),
        false => source.thumbnail(CLIP_SAMPLE_DIM, CLIP_SAMPLE_DIM),
    }
}

/// The phase's travelling prototype: the L2-normalized centroid of its members'
/// embeddings, stamped with the model that produced them.
pub fn prototype(embeddings: &[Vec<f32>]) -> Option<StyleSemanticSignature> {
    Some(StyleSemanticSignature {
        model_id: DEFAULT_CLIP_MODEL.to_string(),
        embedding: normalized_mean(embeddings)?,
        sample_count: embeddings.len(),
    })
}

/// Mean and 5th percentile of a group's cosines to its own centroid. The p05
/// is what a render-time cosine floor must clear to keep loose members.
pub fn cohesion_stats(embeddings: &[Vec<f32>], centroid: &[f32]) -> (f32, f32) {
    let mut cosines: Vec<f32> = embeddings
        .iter()
        .map(|embedding| cosine_similarity(embedding, centroid))
        .collect();
    if cosines.is_empty() {
        return (0.0, 0.0);
    }
    cosines.sort_by(f32::total_cmp);
    let mean = cosines.iter().sum::<f32>() / cosines.len() as f32;
    (mean, cosines[(cosines.len() as f32 * 0.05) as usize])
}

/// The nearest phase prototype above [`PHASE_MIN_COSINE`], as
/// `(key, cosine)`. Candidates whose `model_id` differs from the querying
/// model are skipped: vectors of two CLIP models are not comparable.
pub fn nearest_prototype<'a, I>(
    embedding: &[f32],
    candidates: I,
    model_id: &str,
) -> Option<(&'a str, f32)>
where
    I: IntoIterator<Item = (&'a str, &'a StyleSemanticSignature)>,
{
    candidates
        .into_iter()
        .filter(|(_, prototype)| {
            prototype.model_id == model_id && prototype.embedding.len() == embedding.len()
        })
        .map(|(key, prototype)| (key, cosine_similarity(embedding, &prototype.embedding)))
        .filter(|(_, cosine)| *cosine >= PHASE_MIN_COSINE)
        .max_by(|left, right| left.1.total_cmp(&right.1))
}
