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

//! Event pooling: groups a selection into events (folders close in content
//! and contiguous in time), so preview, coherence review and abstention work
//! per event while writes stay per photo.
//!
//! Deterministic: ordered containers, total-order sorts with id tie-breaks,
//! no wall-clock reads. Same input → same groups, byte for byte.
//!
//! Algorithm:
//! 1. Bucket photos by folder; inside a folder, sort by (capture time, id)
//!    and split on time gaps larger than [`EVENT_TIME_GAP_SECS`]. Photos
//!    without a capture time form one separate per-folder segment.
//! 2. Merge segments of DIFFERENT folders into one event only when they are
//!    time-contiguous AND both folders carry a mean CLIP embedding whose
//!    cosine similarity clears [`FOLDER_MERGE_MIN_COSINE`]. Without
//!    embeddings the fallback is time+folder alone: no cross-folder merge.
//! 3. Events are ordered by (earliest capture time, folder, first id) and
//!    numbered `event-001`, `event-002`, …

use std::collections::BTreeMap;

/// Time gap that closes an event inside a folder: two consecutive shots
/// further apart than this belong to different events (e.g. ceremony vs
/// reception in the same card dump).
pub const EVENT_TIME_GAP_SECS: i64 = 45 * 60;

/// Minimum cosine similarity between two folders' mean embeddings for their
/// time-contiguous segments to pool into one event. Measured for SigLIP 2
/// L/16: the value keeping the share of mean-embedding pairs above it that
/// SigLIP's 0.86 had (30% of 2926 pairs of 60-photo blocks).
pub const FOLDER_MERGE_MIN_COSINE: f32 = 0.853;

/// One photo as the grouper sees it. `index` is the caller's position for the
/// photo (index into the selection), returned in the groups.
#[derive(Debug, Clone)]
pub struct GroupingPhoto<'a> {
    pub index: usize,
    pub id: &'a str,
    pub folder: &'a str,
    /// Capture time, seconds since epoch (EXIF / catalog). `None` groups by
    /// folder alone.
    pub capture_ts: Option<i64>,
    /// Optional CLIP embedding for the content-proximity merge.
    pub embedding: Option<&'a [f32]>,
}

/// One detected event: selection indices of its photos, in (time, id) order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventGroup {
    /// Member photos as indices into the input selection.
    pub photo_indices: Vec<usize>,
    /// Folders contributing to the event, sorted, deduplicated.
    pub folders: Vec<String>,
    /// Earliest capture time in the event, `None` for untimed groups.
    pub start_ts: Option<i64>,
}

/// A folder-local, time-contiguous run of photos (step 1 output).
struct Segment {
    folder: String,
    /// (capture_ts, id, selection index), sorted.
    members: Vec<(Option<i64>, String, usize)>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
}

/// Group a selection into events. See the module docs for the algorithm and
/// the determinism contract.
pub fn group_events(photos: &[GroupingPhoto<'_>]) -> Vec<EventGroup> {
    let segments = folder_segments(photos);
    let merged = merge_contiguous_segments(segments, &folder_mean_embeddings(photos));

    let mut groups: Vec<EventGroup> = merged
        .into_iter()
        .map(|segments| {
            let mut members: Vec<(Option<i64>, String, usize)> = segments
                .iter()
                .flat_map(|segment| segment.members.iter().cloned())
                .collect();
            members.sort_by(|a, b| ts_key(a.0).cmp(&ts_key(b.0)).then_with(|| a.1.cmp(&b.1)));
            let mut folders: Vec<String> = segments
                .iter()
                .map(|segment| segment.folder.clone())
                .collect();
            folders.sort();
            folders.dedup();
            EventGroup {
                start_ts: members.iter().filter_map(|member| member.0).min(),
                photo_indices: members.into_iter().map(|member| member.2).collect(),
                folders,
            }
        })
        .collect();

    // Total order: earliest time, then folder set, then first id.
    groups.sort_by(|a, b| {
        ts_key(a.start_ts)
            .cmp(&ts_key(b.start_ts))
            .then_with(|| a.folders.cmp(&b.folders))
            .then_with(|| a.photo_indices.cmp(&b.photo_indices))
    });
    groups
}

/// Map each photo to a deterministic per-event key from [`group_events`], so
/// delta-from-preset matching and the folder prior scope to the event (e.g.
/// two cards or two days pooled) rather than one folder.
///
/// `photos` may be a subset of the caller's samples (photos without a folder
/// key stay out and keep scope `None`); each [`GroupingPhoto::index`] must be
/// `< total` and indexes the returned vector. Deterministic: the key embeds
/// the group's ordinal in [`group_events`]' total order plus its folder set.
pub fn event_scope_keys(photos: &[GroupingPhoto<'_>], total: usize) -> Vec<Option<String>> {
    let mut scopes = vec![None; total];
    for (ordinal, group) in group_events(photos).into_iter().enumerate() {
        let key = format!("event-{:03}|{}", ordinal + 1, group.folders.join("+"));
        // `photo_indices` carry the caller-provided `GroupingPhoto::index`
        // values, so they address the full sample range directly.
        for index in group.photo_indices {
            scopes[index] = Some(key.clone());
        }
    }
    scopes
}

/// `None` capture times sort AFTER every timed photo (untimed groups last).
fn ts_key(ts: Option<i64>) -> (u8, i64) {
    match ts {
        Some(value) => (0, value),
        None => (1, 0),
    }
}

/// Step 1: per-folder, time-split segments. BTreeMap keeps folder iteration
/// ordered; members are sorted (ts, id) before splitting.
fn folder_segments(photos: &[GroupingPhoto<'_>]) -> Vec<Segment> {
    let mut by_folder: BTreeMap<&str, Vec<&GroupingPhoto<'_>>> = BTreeMap::new();
    for photo in photos {
        by_folder.entry(photo.folder).or_default().push(photo);
    }

    let mut segments = Vec::new();
    for (folder, mut members) in by_folder {
        members.sort_by(|a, b| {
            ts_key(a.capture_ts)
                .cmp(&ts_key(b.capture_ts))
                .then_with(|| a.id.cmp(b.id))
        });

        let mut timed: Vec<&GroupingPhoto<'_>> = Vec::new();
        let mut untimed: Vec<&GroupingPhoto<'_>> = Vec::new();
        for photo in members {
            match photo.capture_ts {
                Some(_) => timed.push(photo),
                None => untimed.push(photo),
            }
        }

        let mut current: Vec<&GroupingPhoto<'_>> = Vec::new();
        for photo in timed {
            if let (Some(last), Some(ts)) = (
                current.last().and_then(|prev| prev.capture_ts),
                photo.capture_ts,
            ) && ts - last > EVENT_TIME_GAP_SECS
            {
                segments.push(segment_from(folder, &current));
                current.clear();
            }
            current.push(photo);
        }
        if !current.is_empty() {
            segments.push(segment_from(folder, &current));
        }
        if !untimed.is_empty() {
            segments.push(segment_from(folder, &untimed));
        }
    }
    segments
}

fn segment_from(folder: &str, photos: &[&GroupingPhoto<'_>]) -> Segment {
    Segment {
        folder: folder.to_string(),
        members: photos
            .iter()
            .map(|photo| (photo.capture_ts, photo.id.to_string(), photo.index))
            .collect(),
        start_ts: photos.iter().filter_map(|photo| photo.capture_ts).min(),
        end_ts: photos.iter().filter_map(|photo| photo.capture_ts).max(),
    }
}

/// Mean embedding per folder, over the photos that carry one. A folder with
/// mixed embedding dimensions gets none, so it never merges.
fn folder_mean_embeddings(photos: &[GroupingPhoto<'_>]) -> BTreeMap<String, Vec<f32>> {
    let mut sums: BTreeMap<String, (Vec<f64>, usize)> = BTreeMap::new();
    for photo in photos {
        let Some(embedding) = photo.embedding else {
            continue;
        };
        let entry = sums
            .entry(photo.folder.to_string())
            .or_insert_with(|| (vec![0.0; embedding.len()], 0));
        if entry.0.len() != embedding.len() {
            entry.1 = usize::MAX; // poison: mixed dims, folder opts out
            continue;
        }
        if entry.1 == usize::MAX {
            continue;
        }
        for (accumulator, value) in entry.0.iter_mut().zip(embedding.iter()) {
            *accumulator += f64::from(*value);
        }
        entry.1 += 1;
    }
    sums.into_iter()
        .filter(|(_, (_, count))| *count != usize::MAX && *count > 0)
        .map(|(folder, (sum, count))| {
            (
                folder,
                sum.into_iter().map(|v| (v / count as f64) as f32).collect(),
            )
        })
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += f64::from(*x) * f64::from(*y);
        norm_a += f64::from(*x) * f64::from(*x);
        norm_b += f64::from(*y) * f64::from(*y);
    }
    if norm_a <= 0.0 || norm_b <= 0.0 {
        return None;
    }
    Some((dot / (norm_a.sqrt() * norm_b.sqrt())) as f32)
}

/// Step 2: pool time-contiguous segments of content-close folders. Segments
/// are scanned in (start time, folder) order; a segment joins the current
/// event when it starts within [`EVENT_TIME_GAP_SECS`] of the event's end and
/// its folder is content-close to a different folder already in the event.
/// Same-folder segments never re-merge; untimed segments never merge.
fn merge_contiguous_segments(
    mut segments: Vec<Segment>,
    folder_means: &BTreeMap<String, Vec<f32>>,
) -> Vec<Vec<Segment>> {
    segments.sort_by(|a, b| {
        ts_key(a.start_ts)
            .cmp(&ts_key(b.start_ts))
            .then_with(|| a.folder.cmp(&b.folder))
    });

    let mut events: Vec<Vec<Segment>> = Vec::new();
    for segment in segments {
        let joins = match (events.last(), segment.start_ts) {
            (Some(event), Some(start)) => {
                let event_end = event.iter().filter_map(|s| s.end_ts).max();
                match event_end {
                    Some(end) if start.saturating_sub(end) <= EVENT_TIME_GAP_SECS => {
                        event.iter().any(|member| {
                            folders_content_close(&member.folder, &segment.folder, folder_means)
                        })
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if joins {
            events.last_mut().expect("joins implies last").push(segment);
        } else {
            events.push(vec![segment]);
        }
    }
    events
}

/// Cross-folder content proximity: both folders carry a mean embedding and
/// their cosine clears the gate. Same-folder segments never re-merge.
fn folders_content_close(a: &str, b: &str, folder_means: &BTreeMap<String, Vec<f32>>) -> bool {
    if a == b {
        return false;
    }
    match (folder_means.get(a), folder_means.get(b)) {
        (Some(mean_a), Some(mean_b)) => {
            cosine(mean_a, mean_b).is_some_and(|c| c >= FOLDER_MERGE_MIN_COSINE)
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "event_grouping_tests.rs"]
mod tests;
