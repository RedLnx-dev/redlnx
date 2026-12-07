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

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use redlnx_catalog::{CaptureTimeBackfillCandidate, CaptureTimeUpdate};
use redlnx_interop::lrcat::{LrcatImageRecord, parse_capture_time};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct CaptureTimeBackfillPlan {
    pub rows: usize,
    pub correctable_from_lrcat: usize,
    pub correctable_from_exif: usize,
    pub already_correct: usize,
    pub irrecoverable: usize,
    pub updates_required: usize,
    pub applied: u64,
    #[serde(skip)]
    pub updates: Vec<CaptureTimeUpdate>,
}

pub fn build_capture_time_backfill_plan(
    candidates: &[CaptureTimeBackfillCandidate],
    images: &[LrcatImageRecord],
    mut exif_capture_time: impl FnMut(&Path) -> Option<DateTime<Utc>>,
) -> CaptureTimeBackfillPlan {
    let lrcat_times: HashMap<String, DateTime<Utc>> = images
        .iter()
        .filter(|image| image.master_image.is_none())
        .filter_map(|image| {
            let path = image.raw_path.as_deref()?;
            let value = image.capture_date.as_deref()?;
            has_time_precision(value)
                .then(|| parse_capture_time(value))
                .flatten()
                .map(|capture_time| (normalize_windows_path(path), capture_time))
        })
        .collect();

    let mut plan = CaptureTimeBackfillPlan {
        rows: candidates.len(),
        correctable_from_lrcat: 0,
        correctable_from_exif: 0,
        already_correct: 0,
        irrecoverable: 0,
        updates_required: 0,
        applied: 0,
        updates: Vec::new(),
    };

    for candidate in candidates {
        let lrcat_time = lrcat_times
            .get(&normalize_windows_path(&candidate.path))
            .copied();
        let (capture_time, from_lrcat) = match lrcat_time {
            Some(capture_time) => (Some(capture_time), true),
            None => (exif_capture_time(Path::new(&candidate.path)), false),
        };
        let Some(capture_time) = capture_time else {
            plan.irrecoverable += 1;
            continue;
        };
        if candidate.capture_ts == Some(capture_time) {
            plan.already_correct += 1;
            continue;
        }
        if from_lrcat {
            plan.correctable_from_lrcat += 1;
        } else {
            plan.correctable_from_exif += 1;
        }
        plan.updates.push(CaptureTimeUpdate {
            asset_id: candidate.asset_id,
            capture_ts: capture_time,
        });
    }
    plan.updates_required = plan.updates.len();
    plan
}

fn has_time_precision(value: &str) -> bool {
    let value = value.trim();
    value.len() > 10 && matches!(value.as_bytes().get(10), Some(b'T' | b' '))
}

fn normalize_windows_path(path: &str) -> String {
    path.trim().replace('\\', "/").to_lowercase()
}
