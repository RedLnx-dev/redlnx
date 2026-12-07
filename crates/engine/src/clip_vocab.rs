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
//! One genre's naming of a shoot: the keys a photographer sorts by —
//! getting-ready, soundcheck, first-dance — each backed by prompts CLIP scores
//! an image against. Several prompts are an ENSEMBLE, averaged and
//! re-normalized, so a label does not hang on one phrasing.
//! Two readers: the train names its phases from the embedded copy, the probe
//! reads an arbitrary file. `status` says whether a human has ever looked.

use std::collections::BTreeSet;
use std::path::Path;

use redlnx_ml::clip::{ClipEngine, ClipTextual};
use serde::{Deserialize, Serialize};

/// Curated wedding vocabulary, the default of the CLIP probe.
pub const DEFAULT_VOCABULARY: &str = "crates/engine/assets/clip_vocab/wedding.json";

/// One candidate label and the embedding of its prompt ensemble.
pub type Prompt = (String, Vec<f32>);

/// The genre vocabularies compiled into the binary. An installed app has no
/// repo tree, and the phase names are decided at train time, so the files
/// travel in the executable instead of being resolved from disk. The genre
/// names ARE [`redlnx_common::DECLARED_CONTEXT_GENRES`].
const EMBEDDED: &[(&str, &str)] = &[
    ("wedding", include_str!("../assets/clip_vocab/wedding.json")),
    ("concert", include_str!("../assets/clip_vocab/concert.json")),
    ("event", include_str!("../assets/clip_vocab/event.json")),
    ("family", include_str!("../assets/clip_vocab/family.json")),
    (
        "performance",
        include_str!("../assets/clip_vocab/performance.json"),
    ),
    ("sport", include_str!("../assets/clip_vocab/sport.json")),
    ("work", include_str!("../assets/clip_vocab/work.json")),
];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Label {
    pub key: String,
    pub prompts: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Vocabulary {
    pub genre: String,
    /// `curated` = read by a photographer on real photos of that genre; `draft` =
    /// extracted from the taxonomy and never looked at. A draft vocabulary
    /// names phases as plausibly as its prompts happen to be written.
    pub status: String,
    pub labels: Vec<Label>,
}

impl Vocabulary {
    /// The compiled-in vocabulary for a declared genre. `None` = no vocabulary
    /// for that name, which is what an undeclared source reads as.
    pub fn embedded(genre: &str) -> Option<Self> {
        let genre = genre.trim().to_ascii_lowercase();
        let (_, text) = EMBEDDED.iter().find(|(name, _)| *name == genre)?;
        // The blobs are compiled in from the repo: a parse or validation
        // failure is a broken build, not a runtime condition.
        let vocabulary: Self = serde_json::from_str(text)
            .unwrap_or_else(|error| panic!("embedded vocabulary '{genre}' is invalid: {error}"));
        vocabulary
            .validate(Path::new(&genre))
            .unwrap_or_else(|error| panic!("{error}"));
        Some(vocabulary)
    }

    /// Read a vocabulary from an arbitrary file. There is deliberately no
    /// fallback: a probe that silently scores a dictionary other than the one
    /// it was pointed at measures nothing.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read vocabulary '{}': {error}", path.display()))?;
        let vocabulary: Self = serde_json::from_str(&text)
            .map_err(|error| format!("invalid vocabulary '{}': {error}", path.display()))?;
        vocabulary.validate(path)?;
        Ok(vocabulary)
    }

    fn validate(&self, path: &Path) -> Result<(), String> {
        let where_ = path.display();
        if self.labels.is_empty() {
            return Err(format!("vocabulary '{where_}' has no labels"));
        }
        let mut seen = BTreeSet::new();
        for label in &self.labels {
            if label.key.trim().is_empty() {
                return Err(format!(
                    "vocabulary '{where_}' has a label with an empty key"
                ));
            }
            if !seen.insert(label.key.as_str()) {
                return Err(format!(
                    "vocabulary '{where_}' repeats the label '{}'",
                    label.key
                ));
            }
            if label.prompts.is_empty() || label.prompts.iter().any(|text| text.trim().is_empty()) {
                return Err(format!(
                    "vocabulary '{where_}' label '{}' has an empty prompt",
                    label.key
                ));
            }
        }
        Ok(())
    }

    /// One embedding per label: the mean of its prompt embeddings, re-normalized.
    pub fn embed(&self, engine: &ClipEngine) -> Result<Vec<Prompt>, String> {
        self.embed_with(|text| engine.embed_text(text).map_err(|error| error.to_string()))
    }

    pub fn embed_textual(&self, engine: &ClipTextual) -> Result<Vec<Prompt>, String> {
        self.embed_with(|text| engine.embed_text(text).map_err(|error| error.to_string()))
    }

    fn embed_with(
        &self,
        embed: impl Fn(&str) -> Result<Vec<f32>, String>,
    ) -> Result<Vec<Prompt>, String> {
        self.labels
            .iter()
            .map(|label| {
                let embeddings = label
                    .prompts
                    .iter()
                    .map(|text| {
                        embed(text).map_err(|error| format!("clip text embed '{text}': {error}"))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let ensemble = normalized_mean(&embeddings)
                    .ok_or_else(|| format!("label '{}' embedded to a zero vector", label.key))?;
                Ok((label.key.clone(), ensemble))
            })
            .collect()
    }
}

/// Mean of equal-width vectors, re-normalized to unit length. `None` when the
/// widths disagree or the mean is degenerate — cosine is undefined there.
pub fn normalized_mean(embeddings: &[Vec<f32>]) -> Option<Vec<f32>> {
    let width = embeddings.first()?.len();
    let mut mean = vec![0.0f32; width];
    for embedding in embeddings {
        if embedding.len() != width {
            return None;
        }
        for (slot, value) in mean.iter_mut().zip(embedding) {
            *slot += value;
        }
    }
    let norm = mean.iter().map(|value| value * value).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= f32::EPSILON {
        return None;
    }
    Some(mean.into_iter().map(|value| value / norm).collect())
}
