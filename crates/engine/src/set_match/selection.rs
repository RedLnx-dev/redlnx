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
// "Match the set" as a plan: from a selection with its current develop
// states to a [`BatchPlan`] the bridge previews, commits (journal + the
// develop's record) and rolls back. The apply always goes through
// `commit_batch`; the levers the match moved are the match's on the record,
// not the photographer's.

use std::path::PathBuf;

use redlnx_common::{DevelopSettings, Writer};

use super::stats_tap::{TapReading, photo_tap_reading};
use super::{
    PhotoId, SetMatchDelta, SetMatchOptions, SetMatchOutcome, SetPhotoStats, solve_set_match,
};
use crate::batch_plan::{
    BatchPlan, PLAN_SCHEMA_VERSION, PlanEntry, PlanGroup, PlanSource, sidecar_fingerprint_for_raw,
};
use crate::predict_style::{StyleDecision, StyleVerdict};

/// Provenance pack id of a set-match plan: recognizable in the journal, and
/// what names the plan's writer on the develop's record.
pub const SET_MATCH_PACK_ID: &str = "set-match";
const SET_MATCH_MODEL_ID: &str = "set-match-s1";

/// Delta quantum before composing into a plan: tap renders carry run-to-run
/// ULP noise (per-thread FTZ state in the shared rayon pool). Snapping to
/// 1e-4 EV / lever units (0.1 mired / 0.1 tint, rounded downstream anyway)
/// keeps plans byte-identical, 2+ orders of magnitude below the solver's
/// convergence scale (0.015 EV RMSE).
const DELTA_QUANTUM: f32 = 1e-4;

/// Quantized copy of a solver delta — the only form that enters a plan.
pub(crate) fn quantize_delta(delta: &SetMatchDelta) -> SetMatchDelta {
    let snap = |v: f32| (v / DELTA_QUANTUM).round() * DELTA_QUANTUM;
    SetMatchDelta {
        exposure_ev: snap(delta.exposure_ev),
        levers: delta.levers.map(snap),
        mired: (delta.mired * 10.0).round() / 10.0,
        tint: (delta.tint * 10.0).round() / 10.0,
        clamped: delta.clamped,
        outlier: delta.outlier,
    }
}

/// One selected photo with its current develop state.
#[derive(Debug, Clone)]
pub struct UniformSetPhoto {
    pub id: PhotoId,
    pub raw_path: PathBuf,
    /// Current adjustments (sidecar/catalog merge base); neutral if none.
    pub base: DevelopSettings,
}

/// A committable plan, or the multi-environment refusal (per-cluster ids,
/// never an average).
#[derive(Debug)]
pub enum UniformSetOutcome {
    Plan(Box<UniformSetPlan>),
    MultiEnvironment {
        clusters: Vec<Vec<PhotoId>>,
        gap_frac: f32,
    },
}

/// The committable result: the bridge plan plus the transparency data the
/// UI shows before confirm (anchor, per-photo deltas, warning).
#[derive(Debug)]
pub struct UniformSetPlan {
    pub plan: BatchPlan,
    pub anchor: PhotoId,
    pub hetero_warning: bool,
    pub per_photo: Vec<(PhotoId, SetMatchDelta)>,
    /// Tap stats at plan time (the "before" of the convergence report).
    pub stats_before: Vec<SetPhotoStats>,
}

/// Match the set for a selection: tap each photo's stats, solve, compose the
/// deltas onto the current states, and wrap everything as a [`BatchPlan`].
/// `hero` = user-chosen anchor index. The photos are tapped side by side as
/// `decode` admits them.
pub fn uniform_set_plan(
    photos: &[UniformSetPhoto],
    hero: Option<usize>,
    decode: &crate::photo_threads::DecodeAdmission<'_>,
) -> Result<UniformSetOutcome, String> {
    let readings: Vec<TapReading> =
        crate::photo_threads::map_on(decode.threads, photos.len(), |index| {
            let photo = &photos[index];
            let _memory = (decode.admit)(&photo.raw_path).ok_or("cancelled")?;
            photo_tap_reading(&photo.raw_path, &photo.base)
        })
        .into_iter()
        .collect::<Result<_, _>>()?;
    Ok(uniform_set_plan_from_readings(photos, &readings, hero))
}

/// The pure half of [`uniform_set_plan`] (no decode/render), on given
/// readings.
pub fn uniform_set_plan_from_readings(
    photos: &[UniformSetPhoto],
    readings: &[TapReading],
    hero: Option<usize>,
) -> UniformSetOutcome {
    debug_assert_eq!(photos.len(), readings.len());
    let stats: Vec<SetPhotoStats> = readings
        .iter()
        .zip(photos)
        .map(|(reading, photo)| {
            let mut stats = reading.stats.clone();
            stats.photo = photo.id.clone();
            stats
        })
        .collect();
    let set_plan = match solve_set_match(
        &stats,
        &SetMatchOptions {
            hero,
            allow_split: true,
        },
    ) {
        SetMatchOutcome::MultiEnvironment { clusters, gap_frac } => {
            return UniformSetOutcome::MultiEnvironment {
                clusters: clusters
                    .iter()
                    .map(|cluster| {
                        cluster
                            .iter()
                            .map(|&index| photos[index].id.clone())
                            .collect()
                    })
                    .collect(),
                gap_frac,
            };
        }
        SetMatchOutcome::Matched(plan) => plan,
    };

    let per_photo: Vec<(PhotoId, SetMatchDelta)> = set_plan
        .per_photo
        .iter()
        .map(|(id, delta)| (id.clone(), quantize_delta(delta)))
        .collect();
    let entries: Vec<PlanEntry> = photos
        .iter()
        .zip(readings)
        .zip(&per_photo)
        .map(|((photo, reading), (_, delta))| {
            let (adjustments, decision) = if delta.is_zero() {
                (
                    photo.base.clone(),
                    StyleDecision::Abstain {
                        reason: "zero delta — already at the anchor".to_string(),
                    },
                )
            } else {
                let mut matched = delta.apply_to(&photo.base, reading.as_shot_kelvin);
                crate::develop_record::stamp_moved(&photo.base, &mut matched, Writer::SetMatch);
                (matched, StyleDecision::Apply)
            };
            PlanEntry {
                photo: photo.id.clone(),
                raw_path: photo.raw_path.to_string_lossy().into_owned(),
                verdict: StyleVerdict {
                    adjustments,
                    confidence: 1.0,
                    decision,
                    shift: Default::default(),
                    light: None,
                },
                sidecar_fingerprint: sidecar_fingerprint_for_raw(&photo.raw_path),
                group: "set-match-001".to_string(),
            }
        })
        .collect();

    let (applied, abstained) =
        entries
            .iter()
            .fold((0, 0), |(a, s), entry| match entry.verdict.decision {
                StyleDecision::Apply => (a + 1, s),
                _ => (a, s + 1),
            });
    let mut folders: Vec<String> = photos
        .iter()
        .filter_map(|photo| {
            photo
                .raw_path
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
        })
        .collect();
    folders.sort();
    folders.dedup();
    let group = PlanGroup {
        id: "set-match-001".to_string(),
        folders,
        photos: photos.iter().map(|photo| photo.id.clone()).collect(),
        applied,
        prior: 0,
        abstained,
    };

    // Deterministic plan identity: the deltas ARE the pack content.
    let delta_text: String = per_photo
        .iter()
        .map(|(id, delta)| {
            format!(
                "{id}:{:.6}:{:.6}:{:.6}:{:.6}:{:.6}:{:.6}:{:.6};",
                delta.exposure_ev,
                delta.levers[0],
                delta.levers[1],
                delta.levers[2],
                delta.levers[3],
                delta.mired,
                delta.tint
            )
        })
        .collect();
    let plan = BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::FixedPreset,
        pack_id: SET_MATCH_PACK_ID.to_string(),
        pack_hash: redlnx_core::content_identity::fingerprint_bytes_tagged(delta_text.as_bytes()),
        model_id: SET_MATCH_MODEL_ID.to_string(),
        seam_version: crate::lr_seam::TRANSLATION_SEAM_VERSION.to_string(),
        entries,
        groups: vec![group],
        work_anchors: 0,
    };
    let anchor = photos[set_plan.anchor].id.clone();
    UniformSetOutcome::Plan(Box::new(UniformSetPlan {
        plan,
        anchor,
        hetero_warning: set_plan.hetero_warning,
        per_photo,
        stats_before: stats,
    }))
}
