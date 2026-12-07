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

//! The canonical alter-ego document: one portable JSON file.
//!
//! Two blocks, one per consumer:
//! - `parametric`: the per-photo slider plane ([`AdaptiveRegressionModel`]).
//!   The XMP sidecar consumer reads only this block.
//! - `looks`: scene-conditional LUT entries. The render resolves each
//!   `layer.lut_ref` to a `.cube` file stored next to this JSON.
//!
//! Looks are keyed by native axis name: `(axis, value)` strings such as
//! `("event", "wedding")`, never positional indices or `SceneType`.
//!
//! `schema_version` versions the format, `model_kind` names the predictor
//! family, `sources` records what the alter-ego was distilled from. Every
//! field defaults on deserialize, so additive fields round-trip through older
//! builds; a field is added together with its producer.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::{ADAPTIVE_MODEL_KIND_LINEAR_V1, AdaptiveRegressionModel, LookLayer};

/// Schema generation of the alter-ego file format (independent from the
/// feature-schema version inside [`AdaptiveRegressionModel`]).
pub const ALTER_EGO_SCHEMA_VERSION: u32 = 1;

/// Canonical on-disk file name. The `.cube` LUT assets live next to it.
pub const ALTER_EGO_FILE_NAME: &str = "alter_ego.json";

fn default_alter_ego_schema_version() -> u32 {
    ALTER_EGO_SCHEMA_VERSION
}

fn default_alter_ego_model_kind() -> String {
    ADAPTIVE_MODEL_KIND_LINEAR_V1.to_string()
}

/// What the alter-ego was distilled from. A producer that does not know
/// a counter leaves it at 0 / empty rather than inventing one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrainingSourceCount {
    pub source: String,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub included: u32,
}

/// Genres a photographer can declare for a source the app cannot read the
/// context of. The list is the curated CLIP vocabularies (`crates/engine/assets/clip_vocab/`),
/// so shoots have one naming.
pub const DECLARED_CONTEXT_GENRES: &[&str] = &[
    "wedding",
    "concert",
    "event",
    "family",
    "performance",
    "sport",
    "work",
];

/// What the photographer declared the material is, when the material cannot
/// say it. Stored verbatim, never inferred.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeclaredContext {
    /// One of [`DECLARED_CONTEXT_GENRES`], or empty when not declared.
    #[serde(default)]
    pub genre: String,
    /// Free text in the photographer's own words.
    #[serde(default)]
    pub note: String,
}

impl DeclaredContext {
    pub fn is_empty(&self) -> bool {
        self.genre.trim().is_empty() && self.note.trim().is_empty()
    }

    /// Normalized copy: an unknown genre is dropped rather than stored as a
    /// key nothing can read back.
    pub fn normalized(&self) -> Self {
        let genre = self.genre.trim().to_ascii_lowercase();
        Self {
            genre: match DECLARED_CONTEXT_GENRES.contains(&genre.as_str()) {
                true => genre,
                false => String::new(),
            },
            note: self.note.trim().to_string(),
        }
    }

    /// One-line form for a report or a badge.
    pub fn label(&self) -> String {
        match (self.genre.as_str(), self.note.as_str()) {
            ("", note) => note.to_string(),
            (genre, "") => genre.to_string(),
            (genre, note) => format!("{genre} — {note}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProvenanceSummary {
    /// Photos that entered the extraction/training run.
    #[serde(default)]
    pub total_photos: u32,
    /// Photos excluded as Untouched (never worked on — absence of data).
    #[serde(default)]
    pub excluded_untouched: u32,
    /// Photos excluded because they use an AI adaptive camera profile: an
    /// automatic look, not the photographer's choice.
    #[serde(default)]
    pub excluded_adaptive_profile: u32,
    /// Photos excluded because their develop state is what RedLnx's own
    /// writers left (the develop's record) and no lever was corrected since:
    /// training must not learn from its own output.
    #[serde(default)]
    pub excluded_bridge_applied: u32,
    /// Preset-bulk groups collapsed to one look observation each.
    #[serde(default)]
    pub preset_bulk_groups: u32,
    /// Redundant preset-bulk members removed after retaining one deterministic
    /// look observation per exact group.
    #[serde(default)]
    pub preset_bulk_collapsed_members: u32,
    /// Recency half-life applied to sample weights, in days. 0 = none applied.
    #[serde(default)]
    pub recency_half_life_days: f32,
    /// Training source: `"xmp"`, `"jpeg"`, `"lrcat"`, `"lrcat-jpg"`,
    /// `"jpg-pairs"`, `"jpg-only"`, … Empty = unknown.
    #[serde(default)]
    pub source: String,
    /// Per-carrier counts when one run mixes catalog-native develops and XMP.
    /// `source` above remains the backwards-compatible aggregate label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_counts: Vec<TrainingSourceCount>,
    /// Source C grade detected at ingest (C1/C2/C3). `None` = old pack or
    /// RAW-backed source (Source A/B).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_grade: Option<crate::SourceGrade>,
    /// Photos whose EXIF `Software` stamp is a known editor signature (Source C
    /// heuristic 1). Reported as a heuristic, never used as a certain filter.
    #[serde(default)]
    pub software_edited: u32,
    /// Photos whose EXIF software stamp is a non-editor (camera firmware)
    /// string: straight out of camera, zero look weight in C2/C3 mining.
    #[serde(default)]
    pub software_sooc: u32,
    /// Photos with no EXIF software stamp: indeterminate, half look weight.
    #[serde(default)]
    pub software_unknown: u32,
    /// The photographer's own declaration about this source. Empty on every
    /// source that carries its context (catalog, XMP) and on old packs.
    #[serde(default, skip_serializing_if = "DeclaredContext::is_empty")]
    pub declared_context: DeclaredContext,
}

/// Canonical string form of a native look key: `"axis:value"` (e.g.
/// `"event:wedding"`), shared by the extractor's cluster keys and the runtime
/// look lookup.
pub fn native_look_key(axis: &str, value: &str) -> String {
    format!("{axis}:{value}")
}

/// One scene-conditional look, keyed by the native `(axis, value)` pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookEntry {
    /// Native axis name, e.g. `"event"`.
    pub axis: String,
    /// Native axis value, e.g. `"wedding"`.
    pub value: String,
    /// The LUT reference + blend weight the render layer consumes.
    pub layer: LookLayer,
    /// Photos that backed this look (cluster support).
    #[serde(default)]
    pub support: u32,
    /// Cluster consistency in `0.0..=1.0`.
    #[serde(default)]
    pub consistency: f32,
    /// support×consistency group weight from extraction.
    #[serde(default)]
    pub weight: f32,
    /// True when the LUT was fitted from per-pixel raw→edit pairs (capture
    /// path); false = distributional bake.
    #[serde(default)]
    pub fitted: bool,
    /// Which input side the mapping was learned against (declared at
    /// extraction, never reconstructed). `None` = old pack; readers fall back
    /// to [`crate::LookBase::infer`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<crate::LookBase>,
    /// In-sample ΔE OkLab p50 of the shipped LUT vs the photographer's own
    /// pixels. Only present when the group brought pixel pairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residual_de_p50: Option<f32>,
    /// Same, p95.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residual_de_p95: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_quality: Option<f32>,
    /// Centroid of the CLIP embeddings of the photos behind this look, so a
    /// photo finds the key by cosine rather than by taxonomy value. Written
    /// only by the phase layer; `model_id` gates the comparison, since two
    /// CLIP models' vectors are not comparable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prototype: Option<crate::StyleSemanticSignature>,
}

impl LookEntry {
    /// This entry's canonical `"axis:value"` key (see [`native_look_key`]).
    pub fn key(&self) -> String {
        native_look_key(&self.axis, &self.value)
    }
}

/// The alter-ego document. See the module docs for the layout contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterEgo {
    #[serde(default = "default_alter_ego_schema_version")]
    pub schema_version: u32,
    /// Unix seconds of the write that produced this document. 0 = unknown.
    #[serde(default)]
    pub created_at_unix: i64,
    /// Parametric predictor family (mirrors `parametric.model_kind` so a
    /// reader can dispatch without descending into the block).
    #[serde(default = "default_alter_ego_model_kind")]
    pub model_kind: String,
    #[serde(default)]
    pub sources: ProvenanceSummary,
    /// The parametric plane. An all-default model (no feature schema)
    /// means "no parametric trained yet"; see [`Self::has_parametric`].
    #[serde(default)]
    pub parametric: AdaptiveRegressionModel,
    #[serde(default)]
    pub looks: Vec<LookEntry>,
}

impl Default for AlterEgo {
    fn default() -> Self {
        Self {
            schema_version: ALTER_EGO_SCHEMA_VERSION,
            created_at_unix: 0,
            model_kind: default_alter_ego_model_kind(),
            sources: ProvenanceSummary::default(),
            parametric: AdaptiveRegressionModel::default(),
            looks: Vec::new(),
        }
    }
}

impl AlterEgo {
    /// True when a trained parametric model is present (it records its
    /// feature schema).
    pub fn has_parametric(&self) -> bool {
        !self.parametric.feature_names.is_empty()
    }

    /// Returns a copy with the parametric block replaced.
    pub fn with_parametric(mut self, parametric: AdaptiveRegressionModel) -> Self {
        self.model_kind = parametric.model_kind.clone();
        self.parametric = parametric;
        self
    }

    /// Builder: returns a copy with the looks replaced.
    pub fn with_looks(mut self, looks: Vec<LookEntry>) -> Self {
        self.looks = looks;
        self
    }

    /// Builder: returns a copy with the sources block replaced.
    pub fn with_sources(mut self, sources: ProvenanceSummary) -> Self {
        self.sources = sources;
        self
    }

    /// Merge for the two writers of the canonical file: a writer that
    /// produced only its own block keeps the other writer's block from the
    /// `existing` document instead of clobbering it. Returns a new document.
    pub fn merged_preserving(self, existing: Option<AlterEgo>) -> Self {
        let Some(existing) = existing else {
            return self;
        };
        let mut merged = self;
        if !merged.has_parametric() && existing.has_parametric() {
            merged.model_kind = existing.model_kind.clone();
            merged.parametric = existing.parametric;
        }
        if merged.looks.is_empty() && !existing.looks.is_empty() {
            merged.looks = existing.looks;
        }
        // The honesty block follows the last writer that recorded one; a
        // writer with no summary keeps the existing record.
        if merged.sources == ProvenanceSummary::default() {
            merged.sources = existing.sources;
        }
        merged
    }

    /// Write the document as pretty JSON to `path`.
    pub fn save(&self, path: &Path) -> crate::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(|e| {
            crate::PhotoStyleError::Config(format!("Failed to serialize alter-ego: {}", e))
        })?;
        std::fs::write(path, json).map_err(crate::PhotoStyleError::Io)?;
        Ok(())
    }

    /// Read a document from `path`.
    pub fn load(path: &Path) -> crate::Result<Self> {
        let json = std::fs::read_to_string(path).map_err(crate::PhotoStyleError::Io)?;
        serde_json::from_str(&json).map_err(|e| {
            crate::PhotoStyleError::Config(format!("Failed to deserialize alter-ego: {}", e))
        })
    }
}

#[cfg(test)]
#[path = "alter_ego_tests.rs"]
mod tests;
