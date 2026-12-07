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

//! Series grouping: which frames compete with each other. Three relations, in
//! order:
//!
//! 1. versions — RAW, JPEG and edited derivatives (`-Migliorato-NR`,
//!    `-Enhanced`, `-Edit`) of one capture (same folder, original stem and
//!    capture time) are one frame, represented by the original. Numeric
//!    suffixes are kept: `normalized_version_stem` also strips them, which
//!    would merge sequence-named frames shot within the same second;
//! 2. time — frames of one folder captured within `SERIES_MAX_GAP_SECS` of
//!    each other ([`group_bursts_by_timestamp`]); no timestamp, no series;
//! 3. framing — inside a time run, consecutive frames stay together while
//!    they show the same scene. With image embeddings for both, a cosine of
//!    at least `SERIES_SAME_SCENE_COSINE` is the same scene and one below
//!    `SERIES_OTHER_SCENE_COSINE` is not; in between, and without embeddings,
//!    their average hashes must stay within `SERIES_MAX_HASH_DISTANCE` bits
//!    and the focal length change by less than `SERIES_MAX_FOCAL_CHANGE`.
//!
//! The cosine bounds are measured on one wedding (1187 consecutive pairs
//! within 3 s) and not calibrated beyond it: under SigLIP, at 0.96 and above
//! the photographer kept at most one frame in nine pairs out of ten; sampled
//! pairs below 0.90 were other moments or compositions (a turned subject,
//! someone entering the frame). SigLIP 2 L/16 spreads the same pairs higher:
//! 0.974 and 0.926 leave the same shares of the 1970 consecutive pairs of that
//! wedding and a concert above each bound (43% and 85%).

use image::DynamicImage;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::types::CullCapture;
use crate::burst::{BurstFrame, group_bursts_by_timestamp};
use crate::burst_builder::{cosine, original_version_stem};

pub const SERIES_MAX_GAP_SECS: f64 = 3.0;
const SERIES_MAX_HASH_DISTANCE: u32 = 14;
const SERIES_MAX_FOCAL_CHANGE: f32 = 0.15;
pub(super) const SERIES_SAME_SCENE_COSINE: f32 = 0.974;
const SERIES_OTHER_SCENE_COSINE: f32 = 0.926;

/// One photo as series grouping reads it: path, capture facts and, when the
/// catalog has one, its image embedding.
pub type SeriesInput<'a> = (&'a Path, &'a CullCapture, Option<&'a [f32]>);

pub fn average_hash(image: &DynamicImage) -> u64 {
    let gray = image
        .resize_exact(8, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let mean = gray.pixels().map(|p| p[0] as u32).sum::<u32>() as f32 / 64.0;
    let mut hash = 0u64;
    for (idx, pixel) in gray.pixels().enumerate() {
        if pixel[0] as f32 >= mean {
            hash |= 1u64 << idx;
        }
    }
    hash
}

pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Series of two or more frames in capture order; each frame lists the input
/// indices of its versions, the original first. Photos outside every series
/// are singles. Independent of the input order.
pub fn group_cull_series(frames: &[SeriesInput<'_>]) -> Vec<Vec<Vec<usize>>> {
    let families = version_families(frames);
    let bursts: Vec<BurstFrame> = families
        .iter()
        .map(|family| BurstFrame {
            path: frames[family[0]].0.to_path_buf(),
            timestamp: frames[family[0]].1.timestamp,
        })
        .collect();
    let capture = |family: usize| frames[families[family][0]].1;
    let embedding = |family: usize| families[family].iter().find_map(|&index| frames[index].2);
    let same_scene = |a: usize, b: usize| {
        let similarity = embedding(a)
            .zip(embedding(b))
            .and_then(|(a, b)| cosine(a, b));
        same_framing(capture(a), capture(b), similarity)
    };
    let anchored = |start: usize, candidate: usize| match embedding(start)
        .zip(embedding(candidate))
        .and_then(|(a, b)| cosine(a, b))
    {
        Some(similarity) => similarity >= SERIES_OTHER_SCENE_COSINE,
        None => same_framing(capture(start), capture(candidate), None),
    };
    let mut series = Vec::new();
    for run in group_bursts_by_timestamp(&bursts, SERIES_MAX_GAP_SECS) {
        let mut chains: Vec<Vec<usize>> = Vec::new();
        for &family in &run.members {
            match chains.last_mut() {
                Some(chain)
                    if same_scene(*chain.last().unwrap(), family) && anchored(chain[0], family) =>
                {
                    chain.push(family);
                }
                _ => chains.push(vec![family]),
            }
        }
        series.extend(
            chains
                .into_iter()
                .filter(|chain| chain.len() > 1)
                .map(|chain| {
                    chain
                        .iter()
                        .map(|&family| families[family].clone())
                        .collect()
                }),
        );
    }
    series
}

fn same_framing(a: &CullCapture, b: &CullCapture, similarity: Option<f32>) -> bool {
    match similarity {
        Some(cosine) if cosine >= SERIES_SAME_SCENE_COSINE => return true,
        Some(cosine) if cosine < SERIES_OTHER_SCENE_COSINE => return false,
        _ => {}
    }
    let zoomed = match (a.focal_length, b.focal_length) {
        (Some(a), Some(b)) if a > 0.0 && b > 0.0 => {
            (a - b).abs() / a.min(b) > SERIES_MAX_FOCAL_CHANGE
        }
        _ => false,
    };
    !zoomed && hamming_distance(a.hash, b.hash) <= SERIES_MAX_HASH_DISTANCE
}

/// Indices grouped by capture: folder, original stem and exact capture time.
/// Each family lists originals before derivatives, then by path, so its first
/// index is a stable representative measured like its siblings: a denoised
/// derivative reads sharper than the camera file it came from.
fn version_families(frames: &[SeriesInput<'_>]) -> Vec<Vec<usize>> {
    let mut families: BTreeMap<(Option<PathBuf>, String, Option<u64>), Vec<usize>> =
        BTreeMap::new();
    for (index, (path, capture, _)) in frames.iter().enumerate() {
        let key = (
            path.parent().map(PathBuf::from),
            original_version_stem(path),
            capture.timestamp.map(f64::to_bits),
        );
        families.entry(key).or_default().push(index);
    }
    let derived = |path: &Path| {
        path.file_stem().is_some_and(|stem| {
            stem.to_string_lossy().to_lowercase() != original_version_stem(path)
        })
    };
    families
        .into_values()
        .map(|mut family| {
            family.sort_by(|&a, &b| {
                derived(frames[a].0)
                    .cmp(&derived(frames[b].0))
                    .then_with(|| frames[a].0.cmp(frames[b].0))
            });
            family
        })
        .collect()
}
