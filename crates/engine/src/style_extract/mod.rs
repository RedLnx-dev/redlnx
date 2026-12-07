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
//! Outputs-only look extractor.
//!
//! Input: a folder of finished JPGs (no RAW, XMP or catalogue). Output: a
//! scene-conditional prior look, one Layer-2 [`LookLayer`] (3D-LUT reference and
//! blend weight) per scene cluster: the colour/tone signature recovered
//! from pixels as a cold-start prior.
//!
//! Pipeline:
//!   1. [`labeler`]   — classify each JPG -> scene cluster key.
//!   2. [`pixels`]    — decode + downsample -> scene-linear sRGB.
//!   3. [`signature`] — per-cluster distributional fingerprint in OkLab.
//!   4. [`neutral`]   — the canonical neutral reference (the delta anchor).
//!   5. [`transfer`]  — neutral -> cluster colour/tone map (per-band OkLab).
//!   6. [`lut`]       — bake the map into a `Lut3D`, emit the `LookLayer`.
//!   7. [`cluster`]   — aggregate per-image signatures + confidence weight.
//!
//! Limits:
//!   * Colour + tone only: not the per-photo hand (Layer-1 parametric) nor
//!     spatial style (Layer-3: masks, local contrast, grain, dodge/burn).
//!   * Distributional: per-luma-band OkLab moment match + a tonal curve; not
//!     hue-selective, not optimal transport.
//!   * Without the RAW, edit and scene colour cannot be separated: the neutral
//!     reference is a canonical approximation and scene clustering the
//!     mitigation. A cluster look carries both, which a cold-start prior
//!     tolerates.
//!
//! Produces, never modifies, [`LookLayer`].

pub mod c2;
pub mod cluster;
pub mod folder;
pub mod labeler;
pub mod lut;
pub mod lut_fit;
pub mod neutral;
pub mod pairs;
pub mod phase;
pub mod pixels;
pub mod reference_match;
pub mod signature;
pub mod transfer;

use std::collections::BTreeMap;
use std::path::PathBuf;

use redlnx_common::{LookEntry, LookLayer};
use redlnx_render::Lut3D;

pub use cluster::ClusterSignature;
pub use labeler::{FixedLabeler, SceneClassifierLabeler, SceneLabeler};
pub use neutral::NeutralReference;
pub use signature::LookSignature;

/// Tunables for an extraction run.
#[derive(Clone, Copy, Debug)]
pub struct ExtractOptions {
    /// 3D-LUT side length.
    pub lut_size: usize,
    /// Long-side cap for the per-image colour sample (thumbnail).
    pub max_sample_dim: u32,
    /// Bottom strip excluded from finished-JPEG pixel sampling.
    pub crop_bottom_px: u32,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            lut_size: lut::DEFAULT_LUT_SIZE,
            max_sample_dim: 256,
            crop_bottom_px: 0,
        }
    }
}

/// One image reduced to its cluster key + sampled scene-linear pixels, the
/// unit the prior is built from (no disk, no ONNX).
#[derive(Clone, Debug)]
pub struct LabeledImage {
    pub key: String,
    pub pixels: Vec<[f32; 3]>,
    pub source: Option<PathBuf>,
    /// EXIF-software provenance weight of the photo as look material
    /// (`SoftwareProvenance::look_weight`): 1.0 = edited/full signal. Scales
    /// the cluster's layer confidence, never its support/consistency floors.
    pub provenance_weight: f32,
}

/// The extracted look for one scene-cluster: the aggregated signature, the
/// baked LUT, and the `LookLayer` reference the render layer consumes.
#[derive(Clone, Debug)]
pub struct ClusterLook {
    pub key: String,
    pub cluster: ClusterSignature,
    pub lut: Lut3D,
    pub layer: LookLayer,
}

/// The scene-conditional prior look: a `ClusterLook` per scene, plus the
/// neutral reference it was all measured against.
#[derive(Clone, Debug)]
pub struct LookPrior {
    pub neutral: NeutralReference,
    pub clusters: Vec<ClusterLook>,
}

/// The native axis the look extractor keys on (alter-ego contract D2).
pub const LOOK_AXIS_EVENT: &str = "event";

/// Canonical cluster-key form for a native `(axis, value)` pair — the shared
/// [`redlnx_common::native_look_key`] format.
pub fn native_key(axis: &str, value: &str) -> String {
    redlnx_common::native_look_key(axis, value)
}

/// Split a cluster key back into its native `(axis, value)` pair. A key
/// without the `axis:` prefix (flat labeler fallback) maps to the event axis,
/// so the persisted schema never carries flat keys.
pub fn axis_value_for_key(key: &str) -> (String, String) {
    match key.split_once(':') {
        Some((axis, value)) if !axis.is_empty() && !value.is_empty() => {
            (axis.to_string(), value.to_string())
        }
        _ => (LOOK_AXIS_EVENT.to_string(), key.to_string()),
    }
}

/// The alter-ego `looks` block for a built prior: one [`LookEntry`] per
/// cluster, keyed `(axis, value)` native, with fit-report numbers when the
/// LUT was fitted. `fits` may be empty (JPEG-only bake): entries then read
/// `fitted: false` with no residuals. The pack's `grade` sets each entry's
/// `base`, persisted so readers never re-infer: fitted under C2 =
/// `sooc-jpeg`, fitted otherwise = `redlnx-neutral`, baked =
/// `canonical-neutral`. `prototypes` (by cluster key) let a render-time photo
/// find a phase by cosine; empty when keying on the scene alone.
pub fn look_entries(
    prior: &LookPrior,
    fits: &[GroupFit],
    grade: Option<redlnx_common::SourceGrade>,
    prototypes: &BTreeMap<String, redlnx_common::StyleSemanticSignature>,
) -> Vec<LookEntry> {
    prior
        .clusters
        .iter()
        .map(|c| {
            let (axis, value) = axis_value_for_key(&c.key);
            let fit = fits.iter().find(|f| f.key == c.key);
            let with_pairs = fit.filter(|f| f.pairs > 0);
            let fitted = fit.map(|f| f.fitted).unwrap_or(false);
            LookEntry {
                axis,
                value,
                layer: c.layer.clone(),
                support: c.cluster.support as u32,
                consistency: c.cluster.consistency,
                weight: c.cluster.weight,
                fitted,
                base: Some(redlnx_common::LookBase::infer(fitted, grade)),
                residual_de_p50: with_pairs.map(|f| f.residual_p50),
                residual_de_p95: with_pairs.map(|f| f.residual_p95),
                fit_quality: None,
                prototype: prototypes.get(&c.key).cloned(),
            }
        })
        .collect()
}

/// Filesystem-/id-safe slug for a scene key (the `.cube` filename stem).
pub fn slug(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// A stable `lut_ref` id for a scene key (resolved to a cube by the render layer).
pub fn lut_ref_for(key: &str) -> String {
    format!("extracted/{}", slug(key))
}

/// Per-cluster accumulator over a run's images. Keeps signatures and
/// provenance weights, never pixels (kilobytes, not gigabytes). `BTreeMap`
/// keeps cluster order stable across runs.
#[derive(Debug, Default)]
pub struct SignatureGroups {
    grouped: BTreeMap<String, Vec<LookSignature>>,
    weights: BTreeMap<String, Vec<f32>>,
}

impl SignatureGroups {
    /// Add one image's sampled scene-linear pixels under its cluster key. An
    /// empty sample contributes nothing.
    pub fn push(&mut self, key: &str, pixels: &[[f32; 3]], provenance_weight: f32) {
        if pixels.is_empty() {
            return;
        }
        self.push_signature(
            key,
            signature::signature_from_linear(pixels),
            provenance_weight,
        );
    }

    /// Add an already reduced image. The folder run holds every signature
    /// until final keys are known (a phase under the support floor sends its
    /// photos back to `event`).
    pub fn push_signature(&mut self, key: &str, signature: LookSignature, provenance_weight: f32) {
        self.grouped
            .entry(key.to_string())
            .or_default()
            .push(signature);
        self.weights
            .entry(key.to_string())
            .or_default()
            .push(provenance_weight);
    }

    pub fn is_empty(&self) -> bool {
        self.grouped.is_empty()
    }

    /// Aggregate + bake every cluster distributionally.
    pub fn bake(self, opts: &ExtractOptions) -> LookPrior {
        let (prior, _) = self.bake_with_pairs(&BTreeMap::new(), opts);
        prior
    }

    /// Aggregate; a group whose pixel pairs reach [`lut_fit::MIN_PAIRS`] gets
    /// its LUT fitted from them, any other group the distributional bake with
    /// its support×consistency weight.
    pub fn bake_with_pairs(
        self,
        pairs_by_key: &BTreeMap<String, Vec<lut_fit::PixelPair>>,
        opts: &ExtractOptions,
    ) -> (LookPrior, Vec<GroupFit>) {
        let neutral = NeutralReference::default();
        let weights = self.weights;
        let mut fits = Vec::new();
        let clusters = self
            .grouped
            .into_iter()
            .map(|(key, sigs)| {
                let cluster = cluster::aggregate(&sigs);
                let pairs = pairs_by_key.get(&key).map(Vec::as_slice).unwrap_or(&[]);

                let (mut lut, fitted, trim_fraction) = if pairs.len() >= lut_fit::MIN_PAIRS {
                    let report = lut_fit::fit_lut_report(pairs, opts.lut_size, &Default::default());
                    let trim = report.trim_fraction();
                    (report.lut, true, trim)
                } else {
                    (
                        lut::bake_look_lut(&neutral, &cluster.signature, opts.lut_size),
                        false,
                        0.0,
                    )
                };
                lut.title = Some(match fitted {
                    true => format!("redlnx extracted look: {key} (capture fit)"),
                    false => format!("redlnx extracted look: {key}"),
                });

                let (residual_p50, residual_p95) = group_residuals(&lut, pairs);
                fits.push(GroupFit {
                    key: key.clone(),
                    pairs: pairs.len(),
                    fitted,
                    trim_fraction,
                    residual_p50,
                    residual_p95,
                });

                let confidence = provenance_confidence(weights.get(&key));
                let layer = lut::look_layer(lut_ref_for(&key), cluster.weight * confidence);
                ClusterLook {
                    key,
                    cluster,
                    lut,
                    layer,
                }
            })
            .collect();

        (LookPrior { neutral, clusters }, fits)
    }
}

impl FromIterator<LabeledImage> for SignatureGroups {
    fn from_iter<I: IntoIterator<Item = LabeledImage>>(images: I) -> Self {
        let mut groups = Self::default();
        for image in images {
            groups.push(&image.key, &image.pixels, image.provenance_weight);
        }
        groups
    }
}

/// Mean EXIF-software provenance weight of a cluster's images: all-edited =
/// 1.0, unknown provenance blends in more gently. Multiplies the layer weight
/// after aggregation; the support×consistency floors are untouched.
fn provenance_confidence(weights: Option<&Vec<f32>>) -> f32 {
    let Some(weights) = weights.filter(|w| !w.is_empty()) else {
        return 1.0;
    };
    (weights.iter().sum::<f32>() / weights.len() as f32).clamp(0.0, 1.0)
}

/// One group's fit outcome — the per-group line of the `--fit` report.
#[derive(Clone, Debug)]
pub struct GroupFit {
    pub key: String,
    /// Pixel pairs the group brought to the fit.
    pub pairs: usize,
    /// True when the pair fit produced the LUT; false = bake fallback (thin
    /// group or no pairs).
    pub fitted: bool,
    /// Total trimmed fraction (bin gate + residual re-trim); 0 on the
    /// bake path.
    pub trim_fraction: f32,
    /// In-sample ΔE OkLab of lut(input) vs target over the group's pairs,
    /// whichever path produced the LUT.
    pub residual_p50: f32,
    pub residual_p95: f32,
}

/// Build the prior from already-labeled, already-sampled images, grouped by
/// key and aggregated. The pure core (no disk, no ONNX): a group whose pairs
/// reach [`lut_fit::MIN_PAIRS`] gets its LUT fitted from them; any other group
/// the distributional bake.
pub fn build_prior_with_pairs(
    images: Vec<LabeledImage>,
    pairs_by_key: &BTreeMap<String, Vec<lut_fit::PixelPair>>,
    opts: &ExtractOptions,
) -> (LookPrior, Vec<GroupFit>) {
    images
        .into_iter()
        .collect::<SignatureGroups>()
        .bake_with_pairs(pairs_by_key, opts)
}

/// In-sample ΔE percentiles of `lut` over `pairs` ((0, 0) when the
/// group brought no pairs — the JPEG-only flow).
fn group_residuals(lut: &Lut3D, pairs: &[lut_fit::PixelPair]) -> (f32, f32) {
    if pairs.is_empty() {
        return (0.0, 0.0);
    }
    let inputs: Vec<[f32; 3]> = pairs.iter().map(|p| p.0).collect();
    let targets: Vec<[f32; 3]> = pairs.iter().map(|p| p.1).collect();
    lut_fit::delta_e_percentiles(&lut_fit::apply_lut(lut, &inputs), &targets)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
