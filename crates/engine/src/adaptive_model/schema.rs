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

//! Feature-schema registry and by-name alignment for the adaptive model.
//!
//! The feature vector is assembled from ordered, named blocks (base image
//! stats → camera context → exposure). Block order and arity are declared only
//! here, and the schema a trained model records in `feature_names` derives
//! from them.
//!
//! A new block is registered in [`FEATURE_BLOCKS`] and emitted at the same
//! position in `features::feature_vector_with_context`.

use super::{BASE_FEATURE_NAMES, CAMERA_CONTEXT_FEATURE_NAMES};

/// One named block of the feature vector.
pub(crate) struct FeatureBlock {
    /// Stable block name; drives generated column names and diagnostics.
    pub name: &'static str,
    /// Number of columns the block contributes.
    pub arity: usize,
}

pub(crate) const EXPOSURE_FEATURE_NAMES: [&str; 12] = [
    "exposure:ev",
    "exposure:shadow_clipping",
    "exposure:highlight_clipping",
    "exposure:shadow_detail",
    "exposure:highlight_detail",
    "exposure:midtone_balance",
    "exposure:cdf_p05",
    "exposure:cdf_p25",
    "exposure:cdf_p50",
    "exposure:cdf_p75",
    "exposure:cdf_p95",
    "exposure:present",
];

/// Ordered registry of the const-arity blocks of the feature vector; the order is the assembly order in
/// `features::feature_vector_with_context`, whose `debug_assert` guards the
/// prefix length.
///
/// The `axis` block is data-driven: one column per `(axis, value)` the scene
/// model emits, from [`axis_columns`], appended after these blocks.
pub(crate) const FEATURE_BLOCKS: &[FeatureBlock] = &[
    FeatureBlock {
        name: "base",
        arity: BASE_FEATURE_NAMES.len(),
    },
    FeatureBlock {
        name: "camera_context",
        arity: CAMERA_CONTEXT_FEATURE_NAMES.len(),
    },
    FeatureBlock {
        name: "exposure",
        arity: EXPOSURE_FEATURE_NAMES.len(),
    },
];

/// Columns in the const prefix, before the `axis` block.
pub(crate) fn assembled_feature_len() -> usize {
    FEATURE_BLOCKS.iter().map(|block| block.arity).sum()
}

/// Ordered column names of a single block.
fn block_column_names(block: &FeatureBlock) -> Vec<String> {
    match block.name {
        "base" => BASE_FEATURE_NAMES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        "camera_context" => CAMERA_CONTEXT_FEATURE_NAMES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        "exposure" => EXPOSURE_FEATURE_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        // A const block registered without a name mapping gets positional names.
        other => (0..block.arity)
            .map(|i| format!("{other}:slot_{i}"))
            .collect(),
    }
}

/// Ordered names of the const assembled prefix, without the axis block. Used
/// by the `*_for` builders.
pub(crate) fn assembled_feature_names() -> Vec<String> {
    FEATURE_BLOCKS.iter().flat_map(block_column_names).collect()
}

/// `axis`-block columns for one image from the scene model's `axis_scores`,
/// sorted by axis then value: `(axis:<axis>:<value>, score)`. Pairs are unique
/// (the decoder ranks distinct values per axis), so nothing is deduped.
pub(crate) fn axis_columns(axis_scores: &[(String, String, f32)]) -> Vec<(String, f32)> {
    let mut entries: Vec<&(String, String, f32)> = axis_scores.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries
        .into_iter()
        .map(|(axis, value, score)| (format!("axis:{axis}:{value}"), *score))
        .collect()
}

/// Full assembled names for one image: the const prefix + the data-driven axis
/// block (canonical order). The schema a trained model records in
/// `feature_names`.
pub(crate) fn assembled_feature_names_for(axis_scores: &[(String, String, f32)]) -> Vec<String> {
    let mut names = assembled_feature_names();
    names.extend(axis_columns(axis_scores).into_iter().map(|(name, _)| name));
    names
}
