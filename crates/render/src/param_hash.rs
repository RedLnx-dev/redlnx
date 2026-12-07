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
// Param-subset hashing for the preview checkpoint caches: each hash covers the
// params a pipeline segment consumes. A field consumed upstream but missing
// from a hash serves a stale checkpoint (wrong pixels); an extra field only
// over-invalidates. When in doubt, include it.

use std::hash::{Hash, Hasher};

use redlnx_common::DevelopSettings;

use crate::op_table::{Cut, param_key_for_cut};

/// Hash of the params consumed at or before the spatial checkpoint.
/// Equal hashes give a bit-identical `render_to_checkpoint` buffer from the
/// same base, so only the tail re-runs.
///
/// The subset is folded through `Debug`, whose float output is the shortest
/// round-trip repr (equal values ⇔ equal strings). In-process key only, never
/// persisted, so Debug stability across builds does not matter.
pub fn checkpoint_params_hash(adj: &DevelopSettings) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!(
        // Ops at or before ClarityDehaze (enabled-gated) plus the canonical
        // Opposed tag (legacy aliases render the same). Exposure lives in the
        // tone tail, so an exposure-only edit reuses this checkpoint.
        "{}|{:?}",
        param_key_for_cut(Cut::ClarityDehaze, adj),
        redlnx_common::HlReconMode::Opposed,
    )
    .hash(&mut h);
    h.finish()
}

/// Hash of what the dehaze row reads, save its own amount: every param at or
/// before the spatial checkpoint with the amount zeroed. Two edits with equal hashes hand haze removal the same
/// input from the same base, so the frame-global ambient measured on one
/// serves the other ([`crate::preview::PreviewCheckpoint::dehaze_ambient_for`]).
pub fn dehaze_input_params_hash(adj: &DevelopSettings) -> u64 {
    let mut keyed = adj.clone();
    keyed.dehaze = 0;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!(
        "{}|{:?}",
        param_key_for_cut(Cut::ClarityDehaze, &keyed),
        redlnx_common::HlReconMode::Opposed,
    )
    .hash(&mut h);
    h.finish()
}

/// Hash of the economic sub-cut (everything before clarity/texture/dehaze).
/// An edit touching only those three, or exposure (tone tail), reuses the
/// economic buffer and skips NR/lens/WB/profile.
///
/// Its param key is a strict prefix of [`checkpoint_params_hash`]'s, so equal
/// full-checkpoint hash ⇒ equal economic hash: the two cache tiers never
/// disagree.
pub fn economic_params_hash(adj: &DevelopSettings) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!(
        // Economic rows come first in the chain, so this is a strict prefix of
        // `param_key_for_cut(ClarityDehaze)`.
        "{}|{:?}",
        param_key_for_cut(Cut::Economic, adj),
        redlnx_common::HlReconMode::Opposed,
    )
    .hash(&mut h);
    h.finish()
}

/// Hash of what the starved-chroma row reads: the economic hash with the one
/// row after it (defringe) reset. Two edits with equal hashes hand the row the
/// same input from the same base, so the shrink threshold a whole-frame cut
/// measured on one serves a region of the other.
pub fn starved_chroma_input_params_hash(adj: &DevelopSettings) -> u64 {
    let mut keyed = adj.clone();
    keyed.lens_corrections.defringe = Default::default();
    economic_params_hash(&keyed)
}

/// Hash of the params consumed at or before the tonescale checkpoint: the
/// spatial checkpoint plus the middle tail, without the levers that only drive
/// `render_tonescale_tail` (exposure, contrast, highlights, shadows, whites,
/// blacks, chroma_contrast, tonal_zones, tone curve). A lever drag reuses the
/// buffer and re-runs only the exact tail; it cannot be baked into a LUT
/// because the `tone_log` gain is spatial (EIGF). Exposure stays keyed when a
/// develop row reads it (`op_table::develop_reads_exposure`).
///
/// The levers are zeroed on a clone and the whole struct is folded through
/// `Debug`, so new middle-tail fields are keyed automatically.
pub fn tonescale_checkpoint_params_hash(adj: &DevelopSettings) -> u64 {
    let mut keyed = adj.clone();
    if !crate::op_table::develop_reads_exposure(adj) {
        keyed.exposure = 0.0;
    }
    keyed.contrast = 0;
    keyed.highlights = 0;
    keyed.shadows = 0;
    keyed.whites = 0;
    keyed.blacks = 0;
    keyed.chroma_contrast = 0;
    // Custom tonal zones are tail levers too (chroma map + zone weights on the
    // same EV plane), so moving a boundary must reuse the tonescale checkpoint.
    keyed.tonal_zones = Default::default();
    keyed.bleach_bypass = Default::default();
    keyed.colorize = Default::default();
    keyed.split_toning = Default::default();
    // The tone curve runs in `render_tonescale_tail`, after the CAM ODT.
    keyed.tone_curve = Vec::new();
    keyed.tone_curve_settings = Default::default();
    keyed.hl_recon_mode = redlnx_common::HlReconMode::Opposed;
    // A neutral or disabled Point Color sample renders as absent and its id
    // and swatch never render: a fresh pick must not cost the middle tail.
    keyed
        .masks
        .iter_mut()
        .for_each(crate::operators::masks::key_point_colors);
    // crs: Point Colors not yet translated render through the frame samples,
    // and their translation reads the tone: key what renders.
    keyed.native_point_colors = crate::operators::colour::native_point_color::render_key(
        &crate::operators::colour::crs_point_color::frame_samples(adj),
    );
    // The Mood's record of its positions: the levers already carry the Mood.
    keyed.mood = None;
    // Who wrote each lever: the render never reads it.
    keyed.record = None;
    // The colour panels the editor shows: the render never reads them.
    keyed.colour_mode = Default::default();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Params stay a whole-struct Debug fold: field-complete by construction,
    // unlike a per-row `param_key_for_cut(MiddleTail)`.
    format!("{keyed:?}").hash(&mut h);
    h.finish()
}

/// Hash of the edit inputs of the full-canvas region analysis
/// (`pipeline::RegionAnalysis`), which the tonescale checkpoint leaves out. The
/// canvas identity is already in the checkpoint slot; this keys the tail
/// levers: the four band levers gate the EV map and shape the coarse tone the
/// analysis carries, exposure keys the EV plane, and every
/// `ChromaScaleParams` field keys the chroma map.
pub fn region_analysis_params_hash(adj: &DevelopSettings) -> u64 {
    let tone = crate::operators::colour::tone_log::levers_active(
        adj.highlights as f32 / 100.0,
        adj.shadows as f32 / 100.0,
        crate::pipeline::scene_whites(adj),
        adj.blacks as f32 / 100.0,
    );
    let chroma = crate::pipeline::chroma_scale_params(adj);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tone.hash(&mut h);
    if tone {
        adj.exposure.to_bits().hash(&mut h);
        // The device analysis carries the canvas's coarse tone, which the
        // levers' values shape.
        [adj.highlights, adj.shadows, adj.whites, adj.blacks].hash(&mut h);
    }
    if chroma.is_active() {
        format!("{chroma:?}").hash(&mut h);
    }
    h.finish()
}

pub fn sharpening_native_source_hash(adj: &DevelopSettings) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for op in crate::op_table::OPERATOR_CHAIN {
        if op.name == "sharpening" {
            // The row's own params key the basis, not the source.
            break;
        }
        if !(op.enabled)(adj) {
            continue;
        }
        op.name.hash(&mut hash);
        (op.param_key)(adj).hash(&mut hash);
    }
    hash.finish()
}

#[cfg(test)]
#[path = "param_hash_tests.rs"]
mod tests;
