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
// C2 pair fit: SOOC→edited JPEG pairs. Pairs follow the grade detector's convention (same stem + edit
// suffix) plus the EXIF-software discriminator, and feed `lut_fit` in its
// own domain: decoded JPEG + inverse sRGB is display-linear sRGB [0,1], the
// runtime LUT's. No pseudo-scene, no tone-map inversion.

use std::collections::BTreeMap;
use std::path::PathBuf;

use redlnx_common::sooc_base_stem;

use super::{GroupFit, LookPrior};
use crate::adaptive_model::software_provenance::SoftwareProvenance;

/// Minimum images backing a C2 cluster for its look to enter the pack.
/// One paired image already clears the pixel gate (`lut_fit::MIN_PAIRS`
/// counts pixels), so the floor is per image: below 3 a cluster cannot show
/// its look repeats (`cluster::SINGLETON_CONSISTENCY`).
pub const C2_MIN_CLUSTER_SUPPORT: usize = 3;

/// One SOOC→edit file pair ready for pixel pairing.
#[derive(Clone, Debug, PartialEq)]
pub struct C2PairFiles {
    pub sooc: PathBuf,
    pub edit: PathBuf,
    /// The edit side's EXIF-software look weight (1.0 edited / 0.5 unknown),
    /// carried onto the labeled image like the bake flow's provenance weight.
    pub edit_weight: f32,
}

/// Outcome of the pairing pass — every input file accounted for.
#[derive(Clone, Debug, Default)]
pub struct C2Pairing {
    /// Valid SOOC→edit pairs (pixel pairing still geometry-gated later).
    pub pairs: Vec<C2PairFiles>,
    /// Suffix-matched pairs excluded for ambiguity (duplicate stems, or the
    /// EXIF discriminator contradicting a side); never used as look material.
    pub ambiguous: usize,
    /// Non-pair look material (edited/unknown files that are no side of
    /// any valid pair) with its provenance weight, for the bake.
    pub unpaired_look: Vec<(PathBuf, f32)>,
}

fn stem_of(path: &std::path::Path) -> Option<String> {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
}

/// Build the C2 pairs from the folder's files + their EXIF-software
/// classes:
/// - pair convention = the grade detector's: the edit stem strips a
///   recognized edit suffix to an existing stem ([`sooc_base_stem`]);
/// - a stem on more than one file (subfolder duplicates) makes every pair
///   touching it ambiguous, excluded and counted;
/// - the EXIF discriminator must not contradict the convention: a "SOOC"
///   side stamped by a known editor, or an "edit" side stamped by camera
///   firmware, is ambiguous. `Unknown` never blocks.
pub fn pair_c2_files(files: &[(PathBuf, SoftwareProvenance)]) -> C2Pairing {
    let mut stem_count: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_stem: BTreeMap<String, usize> = BTreeMap::new();
    for (index, (path, _)) in files.iter().enumerate() {
        if let Some(stem) = stem_of(path) {
            *stem_count.entry(stem.clone()).or_default() += 1;
            by_stem.insert(stem, index);
        }
    }

    let mut pairing = C2Pairing::default();
    let mut in_valid_pair = vec![false; files.len()];
    for (edit_index, (edit_path, edit_class)) in files.iter().enumerate() {
        let Some(edit_stem) = stem_of(edit_path) else {
            continue;
        };
        let Some(base) = sooc_base_stem(&edit_stem).map(str::to_string) else {
            continue;
        };
        let Some(&sooc_index) = by_stem.get(&base) else {
            continue; // edit suffix without its SOOC base: plain look material
        };
        let duplicate_stems =
            stem_count.get(&edit_stem).copied().unwrap_or(0) > 1 || stem_count[&base] > 1;
        let sooc_class = files[sooc_index].1;
        let exif_contradiction =
            sooc_class == SoftwareProvenance::Edited || *edit_class == SoftwareProvenance::Sooc;
        if duplicate_stems || exif_contradiction {
            pairing.ambiguous += 1;
            continue;
        }
        in_valid_pair[edit_index] = true;
        in_valid_pair[sooc_index] = true;
        pairing.pairs.push(C2PairFiles {
            sooc: files[sooc_index].0.clone(),
            edit: edit_path.clone(),
            edit_weight: edit_class.look_weight(),
        });
    }

    for (index, (path, class)) in files.iter().enumerate() {
        let weight = class.look_weight();
        if !in_valid_pair[index] && weight > 0.0 {
            pairing.unpaired_look.push((path.clone(), weight));
        }
    }
    pairing
}

/// The abstention floor: clusters below `floor` supporting images stay out
/// of the pack, fitted or baked. Returns the surviving prior/fits plus the
/// dropped keys for the report; inputs untouched.
pub fn apply_support_floor(
    prior: &LookPrior,
    fits: &[GroupFit],
    floor: usize,
) -> (LookPrior, Vec<GroupFit>, Vec<String>) {
    let mut dropped = Vec::new();
    let clusters = prior
        .clusters
        .iter()
        .filter(|c| {
            let keep = c.cluster.support >= floor;
            if !keep {
                dropped.push(c.key.clone());
            }
            keep
        })
        .cloned()
        .collect();
    let fits = fits
        .iter()
        .filter(|f| !dropped.contains(&f.key))
        .cloned()
        .collect();
    (
        LookPrior {
            neutral: prior.neutral,
            clusters,
        },
        fits,
        dropped,
    )
}

#[cfg(test)]
#[path = "c2_tests.rs"]
mod tests;
