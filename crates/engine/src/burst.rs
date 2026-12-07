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

//! Timestamp-only burst grouping for dataset import.
//!
//! A burst is a run of near-simultaneous frames from the same folder (continuous
//! shooting). When every frame of a burst enters the training set the scene is
//! over-represented and biases the classifier, so dataset import keeps one frame
//! per burst and excludes the rest from the golden export (without deleting them).
//!
//! Timestamp-only: no quality ranking and no perceptual-hash similarity. The
//! scene classifier must still train on technically bad frames (motion blur,
//! soft focus), so dedup removes temporal doubles only. The culling tool reuses
//! this grouper and adds version families and a framing split in
//! [`crate::cull::group_cull_series`].

use std::path::PathBuf;

/// One frame considered for burst grouping. Only the path and EXIF capture time
/// are needed — reading the timestamp is decode-free, so import stays light.
#[derive(Clone, Debug)]
pub struct BurstFrame {
    pub path: PathBuf,
    /// EXIF `DateTimeOriginal` as unix seconds. Frames without a timestamp are
    /// never grouped (they pass through standalone).
    pub timestamp: Option<f64>,
}

/// A detected burst: two or more near-simultaneous frames from one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurstGroup {
    /// Stable label, e.g. `"burst-001"`.
    pub group_id: String,
    /// Index into the input slice of the representative kept for the set.
    pub pick: usize,
    /// Indices into the input slice of all members (including the pick), in
    /// chronological order.
    pub members: Vec<usize>,
}

/// Group frames into bursts by EXIF-timestamp proximity within the same parent
/// folder. Two frames join the same burst when they share a parent directory and
/// the gap to the previous frame in the run is `<= max_gap_secs`.
///
/// - Frames without a timestamp are never grouped.
/// - The representative ([`BurstGroup::pick`]) is the earliest frame (first
///   chronological) — no aesthetic/quality ranking.
/// - Singletons produce no [`BurstGroup`].
///
/// Pure: timestamps in, group assignments out. EXIF reading is the caller's job.
pub fn group_bursts_by_timestamp(frames: &[BurstFrame], max_gap_secs: f64) -> Vec<BurstGroup> {
    // Order timestamped frames by (parent dir, timestamp, path) so each burst is
    // a contiguous run we can scan once.
    let mut order: Vec<usize> = (0..frames.len())
        .filter(|&i| frames[i].timestamp.is_some())
        .collect();
    order.sort_by(|&a, &b| {
        frames[a]
            .path
            .parent()
            .cmp(&frames[b].path.parent())
            .then_with(|| {
                frames[a]
                    .timestamp
                    .partial_cmp(&frames[b].timestamp)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| frames[a].path.cmp(&frames[b].path))
    });

    let mut groups = Vec::new();
    let mut counter = 0usize;
    let mut run_start = 0usize;
    while run_start < order.len() {
        let mut run_end = run_start + 1;
        while run_end < order.len() {
            let prev = order[run_end - 1];
            let cur = order[run_end];
            let same_folder = frames[prev].path.parent() == frames[cur].path.parent();
            // Both are timestamped (filtered above); unwrap is safe.
            let gap = (frames[cur].timestamp.unwrap() - frames[prev].timestamp.unwrap()).abs();
            if same_folder && gap <= max_gap_secs {
                run_end += 1;
            } else {
                break;
            }
        }
        if run_end - run_start > 1 {
            counter += 1;
            let members: Vec<usize> = order[run_start..run_end].to_vec();
            let pick = members[0]; // order is timestamp-ascending → earliest first
            groups.push(BurstGroup {
                group_id: format!("burst-{counter:03}"),
                pick,
                members,
            });
        }
        run_start = run_end;
    }
    groups
}
