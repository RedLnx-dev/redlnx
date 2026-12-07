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

//! True-frame culling bursts: collapse file versions, then group by time.
//!
//! The builder is pure and deliberately knows nothing about catalog storage.
//! Callers project a folder or event into [`CullFrameInput`] values, including
//! decoded pick/reject bits and an optional embedding.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::burst::{BurstFrame, group_bursts_by_timestamp};

/// The 0.85 gate retains 99.5% of 400 audited real derivative families (p1 0.878).
/// It holds for SigLIP 2 L/16: 428 families all clear it (p1 0.909, October 2026).
pub const VERSION_MIN_COSINE: f32 = 0.85;

/// One catalog asset before file-version collapse.
#[derive(Debug, Clone, PartialEq)]
pub struct CullFrameInput {
    pub asset_id: Uuid,
    pub path: PathBuf,
    pub kind: String,
    pub timestamp: Option<f64>,
    pub picked: bool,
    pub rejected: bool,
    pub embedding: Option<Vec<f32>>,
}

/// A collapsed derivative or alternate file for the same photographic frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CullVersion {
    pub asset_id: Uuid,
    pub path: PathBuf,
    pub version_of: Uuid,
    pub picked: bool,
    pub rejected: bool,
}

/// One distinct photographic frame after version collapse.
#[derive(Debug, Clone, PartialEq)]
pub struct CullFrame {
    pub asset_id: Uuid,
    pub path: PathBuf,
    pub timestamp: Option<f64>,
    pub picked: bool,
    pub rejected: bool,
    pub versions: Vec<CullVersion>,
}

/// A temporal burst of at least two distinct photographic frames.
#[derive(Debug, Clone, PartialEq)]
pub struct CullBurst {
    pub burst_id: String,
    pub members: Vec<CullFrame>,
    /// Representative frame ids whose file family contains a pick flag.
    pub picked: Vec<Uuid>,
    /// Representative frame ids whose file family contains a reject flag.
    pub rejected: Vec<Uuid>,
    /// Representative frame ids with neither flag anywhere in the family.
    pub unflagged: Vec<Uuid>,
}

/// Full deterministic result, including the pre-grouping frame projection for
/// diagnostics and smoke accounting.
#[derive(Debug, Clone, PartialEq)]
pub struct CullBuild {
    pub distinct_frames: Vec<CullFrame>,
    pub bursts: Vec<CullBurst>,
    pub versions_collapsed: usize,
}

#[derive(Debug)]
struct FrameFamily {
    representative: CullFrameInput,
    versions: Vec<CullFrameInput>,
}

/// Collapse file versions, then reuse the engine's timestamp burst grouper.
pub fn build_cull_bursts(inputs: &[CullFrameInput], max_gap_secs: f64) -> CullBuild {
    let (distinct_frames, versions_collapsed) = collapse_versions(inputs);
    let temporal_inputs: Vec<BurstFrame> = distinct_frames
        .iter()
        .map(|frame| BurstFrame {
            path: frame.path.clone(),
            timestamp: frame.timestamp,
        })
        .collect();
    let bursts = group_bursts_by_timestamp(&temporal_inputs, max_gap_secs)
        .into_iter()
        .map(|group| {
            let members: Vec<CullFrame> = group
                .members
                .into_iter()
                .map(|index| distinct_frames[index].clone())
                .collect();
            let picked = members
                .iter()
                .filter(|frame| frame.picked)
                .map(|frame| frame.asset_id)
                .collect();
            let rejected = members
                .iter()
                .filter(|frame| frame.rejected)
                .map(|frame| frame.asset_id)
                .collect();
            let unflagged = members
                .iter()
                .filter(|frame| !frame.picked && !frame.rejected)
                .map(|frame| frame.asset_id)
                .collect();
            CullBurst {
                burst_id: group.group_id,
                members,
                picked,
                rejected,
                unflagged,
            }
        })
        .collect();

    CullBuild {
        distinct_frames,
        bursts,
        versions_collapsed,
    }
}

fn collapse_versions(inputs: &[CullFrameInput]) -> (Vec<CullFrame>, usize) {
    let mut candidates: BTreeMap<(PathBuf, String), Vec<CullFrameInput>> = BTreeMap::new();
    for input in inputs {
        let folder = input
            .path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_path_buf();
        candidates
            .entry((folder, normalized_version_stem(&input.path)))
            .or_default()
            .push(input.clone());
    }

    let mut families = Vec::new();
    for (_, mut same_stem) in candidates {
        same_stem.sort_by(representative_order);
        let mut stem_families: Vec<FrameFamily> = Vec::new();
        for candidate in same_stem {
            if let Some(family) = stem_families
                .iter_mut()
                .find(|family| embeddings_allow_collapse(&family.representative, &candidate))
            {
                family.versions.push(candidate);
            } else {
                stem_families.push(FrameFamily {
                    representative: candidate,
                    versions: Vec::new(),
                });
            }
        }
        families.extend(stem_families);
    }

    let versions_collapsed = families.iter().map(|family| family.versions.len()).sum();
    let mut frames: Vec<CullFrame> = families.into_iter().map(family_into_frame).collect();
    frames.sort_by(|a, b| {
        timestamp_order(a.timestamp, b.timestamp)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.asset_id.cmp(&b.asset_id))
    });
    (frames, versions_collapsed)
}

fn family_into_frame(mut family: FrameFamily) -> CullFrame {
    family.versions.sort_by(representative_order);
    let picked = family.representative.picked || family.versions.iter().any(|asset| asset.picked);
    let rejected =
        family.representative.rejected || family.versions.iter().any(|asset| asset.rejected);
    let representative_id = family.representative.asset_id;
    CullFrame {
        asset_id: representative_id,
        path: family.representative.path,
        timestamp: family.representative.timestamp,
        picked,
        rejected,
        versions: family
            .versions
            .into_iter()
            .map(|version| CullVersion {
                asset_id: version.asset_id,
                path: version.path,
                version_of: representative_id,
                picked: version.picked,
                rejected: version.rejected,
            })
            .collect(),
    }
}

fn representative_order(a: &CullFrameInput, b: &CullFrameInput) -> std::cmp::Ordering {
    representative_rank(a)
        .cmp(&representative_rank(b))
        .then_with(|| a.path.cmp(&b.path))
        .then_with(|| a.asset_id.cmp(&b.asset_id))
}

fn representative_rank(input: &CullFrameInput) -> (u8, u8) {
    let raw_rank = u8::from(!input.kind.eq_ignore_ascii_case("raw"));
    let stem = input
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let derived_rank = u8::from(stem != normalized_version_stem(&input.path));
    (raw_rank, derived_rank)
}

fn embeddings_allow_collapse(a: &CullFrameInput, b: &CullFrameInput) -> bool {
    match (a.embedding.as_deref(), b.embedding.as_deref()) {
        (Some(a), Some(b)) => cosine(a, b).is_some_and(|value| value > VERSION_MIN_COSINE),
        _ => true,
    }
}

pub(crate) fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let (mut dot, mut norm_a, mut norm_b) = (0.0f64, 0.0f64, 0.0f64);
    for (a, b) in a.iter().zip(b.iter()) {
        dot += f64::from(*a) * f64::from(*b);
        norm_a += f64::from(*a) * f64::from(*a);
        norm_b += f64::from(*b) * f64::from(*b);
    }
    (norm_a > 0.0 && norm_b > 0.0).then(|| (dot / (norm_a.sqrt() * norm_b.sqrt())) as f32)
}

fn timestamp_order(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Base stem used to detect alternate versions of one photographic frame.
///
/// Matching is case-insensitive. From the first `-Migliorato*`, `-Enhanced*`
/// or `-Edit*` token onward is removed; trailing numeric copy suffixes such as
/// `-2` are also removed. Both rules repeat so `IMG-Edit-NR-2` becomes `img`.
pub fn normalized_version_stem(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let mut parts: Vec<&str> = stem.split('-').collect();
    while parts.len() > 1
        && parts
            .last()
            .is_some_and(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    {
        parts.pop();
    }
    truncate_derivative(&mut parts);
    parts.join("-").to_ascii_lowercase()
}

/// Lowercase stem with the derivative suffix (`-Migliorato*`, `-Enhanced*`,
/// `-Edit*` onward) removed and numeric suffixes kept: `DSF001-Enhanced-NR`
/// is `dsf001`, `DSF001-2` stays itself.
pub(crate) fn original_version_stem(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut parts: Vec<&str> = stem.split('-').collect();
    truncate_derivative(&mut parts);
    parts.join("-").to_lowercase()
}

fn truncate_derivative(parts: &mut Vec<&str>) {
    if let Some(index) = parts.iter().enumerate().skip(1).find_map(|(index, part)| {
        let part = part.to_ascii_lowercase();
        (part.starts_with("migliorato") || part.starts_with("enhanced") || part.starts_with("edit"))
            .then_some(index)
    }) {
        parts.truncate(index);
    }
}

#[cfg(test)]
#[path = "burst_builder_tests.rs"]
mod tests;
