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

//! Which photos of a job the photographer is asked to correct by hand, and
//! which are corrected already. The job's corrections reach its other photos
//! through the anchors ([`crate::adaptive_model::work_anchors`]); how much
//! they take off depends on which photos carry them. Measured on real jobs:
//! one photo per chronological band of equal count, drawn at random inside
//! the band, took more colour error off a job of several parts than as many
//! first photos, and as much on a single evening. The photo nearest the
//! middle of its band, and one photo per part first, are not measured.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use serde::Serialize;

/// Photos suggested when the caller asks for no count.
pub const SUGGESTED_CORRECTIONS: usize = 5;

/// A part's day starts this many hours after midnight, so an evening that
/// passes midnight is one part.
const PART_DAY_START_HOURS: i64 = 6;

/// One photo of the job.
pub struct JobPhoto<'a> {
    pub path: &'a str,
    pub folder: &'a str,
    /// The capture time as the catalog keeps it, the camera's wall clock
    /// stored as UTC. A photo without one is never suggested.
    pub capture: Option<DateTime<Utc>>,
    /// The develop it opens on shows the photographer's hand
    /// ([`crate::adaptive_model::work_anchors::is_hand_edit`]).
    pub corrected: bool,
}

/// One photo to correct, or corrected already.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedCorrection {
    pub path: String,
    pub folder: String,
    /// The day of its part ([`PART_DAY_START_HOURS`]).
    pub day: NaiveDate,
    /// The chronological band it stands for, 0 the earliest; `None` for the
    /// photo picked for its part.
    pub band: Option<usize>,
    pub corrected: bool,
}

/// What [`suggest_corrections`] answers for a job.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectionSuggestions {
    /// In capture order.
    pub photos: Vec<SuggestedCorrection>,
    /// The job's parts: its photos with a capture time by folder and day.
    pub parts: usize,
    /// The suggested photos corrected by hand already.
    pub covered: usize,
    /// The job's photos without a capture time.
    pub untimed: usize,
}

/// The day of the part of a photo taken at `capture`: the date
/// [`PART_DAY_START_HOURS`] earlier.
fn part_day(capture: DateTime<Utc>) -> NaiveDate {
    (capture - TimeDelta::hours(PART_DAY_START_HOURS)).date_naive()
}

/// `count` photos of `photos` to correct by hand. When the photos with a
/// capture time span several parts (one folder on one day, the day starting
/// at [`PART_DAY_START_HOURS`]), one photo per part first, the largest parts
/// when there are more parts than `count`; the remaining picks, and every
/// pick of a job of one part, one per chronological band of equal count over
/// the whole job. Inside a part or a band the photo corrected already nearest
/// the middle of its capture span stands for it, else the photo nearest that
/// middle; a photo picked once is not picked again. Ties go to the earlier
/// photo, then to the path.
pub fn suggest_corrections(photos: &[JobPhoto<'_>], count: usize) -> CorrectionSuggestions {
    let mut timed: Vec<(DateTime<Utc>, &JobPhoto<'_>)> = photos
        .iter()
        .filter_map(|photo| Some((photo.capture?, photo)))
        .collect();
    timed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.path.cmp(b.1.path)));
    let mut parts: BTreeMap<(&str, NaiveDate), Vec<usize>> = BTreeMap::new();
    for (index, (capture, photo)) in timed.iter().enumerate() {
        parts
            .entry((photo.folder, part_day(*capture)))
            .or_default()
            .push(index);
    }
    let mut picks: Vec<(usize, Option<usize>)> = Vec::new();
    if parts.len() > 1 {
        let mut largest: Vec<&Vec<usize>> = parts.values().collect();
        largest.sort_by(|a, b| {
            b.len()
                .cmp(&a.len())
                .then_with(|| a.first().cmp(&b.first()))
        });
        for members in largest.into_iter().take(count) {
            if let Some(index) = pick(&timed, members, &picks) {
                picks.push((index, None));
            }
        }
    }
    let bands = (count - picks.len()).min(timed.len());
    for band in 0..bands {
        let members: Vec<usize> =
            (band * timed.len() / bands..(band + 1) * timed.len() / bands).collect();
        if let Some(index) = pick(&timed, &members, &picks) {
            picks.push((index, Some(band)));
        }
    }
    picks.sort_unstable();
    let suggested: Vec<SuggestedCorrection> = picks
        .into_iter()
        .map(|(index, band)| {
            let (capture, photo) = timed[index];
            SuggestedCorrection {
                path: photo.path.to_string(),
                folder: photo.folder.to_string(),
                day: part_day(capture),
                band,
                corrected: photo.corrected,
            }
        })
        .collect();
    CorrectionSuggestions {
        covered: suggested.iter().filter(|photo| photo.corrected).count(),
        photos: suggested,
        parts: parts.len(),
        untimed: photos.len() - timed.len(),
    }
}

/// The photo standing for `members` (indices into `timed`, in capture
/// order), as [`suggest_corrections`] picks it; `None` when every member is
/// picked already.
fn pick(
    timed: &[(DateTime<Utc>, &JobPhoto<'_>)],
    members: &[usize],
    picks: &[(usize, Option<usize>)],
) -> Option<usize> {
    let first = timed[*members.first()?].0;
    let middle = first + (timed[*members.last()?].0 - first) / 2;
    members
        .iter()
        .copied()
        .filter(|index| !picks.iter().any(|(picked, _)| picked == index))
        .min_by_key(|&index| {
            let (capture, photo) = timed[index];
            (!photo.corrected, (capture - middle).abs(), index)
        })
}
