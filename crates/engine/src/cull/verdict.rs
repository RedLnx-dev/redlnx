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

//! The verdict: inside each series the frames are compared with each other,
//! never with fixed quality bands (Chang et al. 2016: absolute scores give
//! near-identical values to near-identical frames).
//!
//! Subjects are the faces at least half the size of the largest face of the
//! series, so the same people count in every frame: a posed group is all
//! subjects, guests far behind a couple are not. Frames rank by, in order:
//! readable subjects (not washed out or too dark), subjects with closed eyes,
//! subjects whose open eyes are not seen (turned away, covered, missing), a
//! coarse band of focus relative to the sharpest frame, then that focus
//! ratio. Focus is the sharpest subject eye when every frame has one
//! measurable, else the whole frame.
//!
//! A reject needs a fault the best frame does not have that the evidence
//! reads: a missing subject face, an unreadable subject. Focus relative to
//! the series only ranks: the photographer delivered as many of the frames it
//! found softer as of the others, at every ratio. What the evidence cannot
//! settle makes a frame uncertain instead: a subject whose eyes it cannot
//! see, more closed eyes than the best (a blink reads like a laugh, a look
//! down or a hug, and most such frames were delivered). An uncertain frame is
//! ranked and keeps its reasons but is never proposed for rejection. The best
//! frame is never a reject, so every
//! series keeps a keeper; a photo outside any series is a reject only when
//! its subject is nearly black. Frames that differ only in what the evidence
//! cannot see (expression, moment) stay alternatives: that choice is the
//! photographer's. So does a twin of the best (same scene by SigLIP, same
//! eyes): what tells twins apart is a threshold crossed by a hair, and the
//! photographer delivered about half of the twins a fault used to reject.

use std::path::Path;

use super::series::{SERIES_SAME_SCENE_COSINE, group_cull_series};
use super::types::{
    CullEvidence, CullFace, CullReason, CullRole, CullVerdict, EyeState, FaceStatus,
};
use crate::burst_builder::cosine;

/// Detector confidence a face needs to count as a subject.
const SUBJECT_MIN_SCORE: f32 = 0.6;
/// A subject is at least this share of the series' largest face area.
const SUBJECT_AREA_RATIO: f32 = 0.5;
/// Smallest face area, as a share of the frame, that can be a subject.
const SUBJECT_MIN_AREA: f32 = 0.001;
/// Focus ratios to the series' sharpest frame below which a frame ranks after
/// the sharper ones, in two bands.
const FOCUS_BAND: f32 = 0.85;
const FOCUS_LOST: f32 = 0.6;
/// Subject faces brighter than this mean with less contrast than this are
/// unreadable (flare, blown highlights); darker than the floor, likewise.
const WASHED_OUT_LUMA: f32 = 180.0;
const WASHED_OUT_CONTRAST: f32 = 25.0;
const TOO_DARK_LUMA: f32 = 30.0;
/// A photo outside any series has no better frame to compare with: it is
/// proposed for rejection only when its subject is nearly black. Above this
/// floor a dark subject was delivered as often as not (stage light).
const NEARLY_BLACK_LUMA: f32 = 10.0;

struct Facts {
    face_error: bool,
    subjects: u32,
    open: u32,
    closed: u32,
    /// Subjects whose eyes the evidence could not read.
    unknown: u32,
    /// Sharpest measurable subject eye, if any.
    eye_focus: Option<f32>,
    frame_focus: f32,
    washed_out: bool,
    too_dark: bool,
    nearly_black: bool,
}

impl Facts {
    fn unreadable(&self) -> bool {
        self.washed_out || self.too_dark
    }

    fn quality_reasons(&self, reasons: &mut Vec<CullReason>) {
        if self.washed_out {
            reasons.push(CullReason::SubjectWashedOut);
        }
        if self.too_dark {
            reasons.push(CullReason::SubjectTooDark);
        }
    }
}

fn largest_face(evidence: &CullEvidence) -> f32 {
    evidence
        .faces
        .iter()
        .map(CullFace::area)
        .fold(0.0, f32::max)
}

/// Faces that count as subjects against a reference face area.
fn subjects(evidence: &CullEvidence, largest: f32) -> Vec<&CullFace> {
    if largest < SUBJECT_MIN_AREA {
        return Vec::new();
    }
    evidence
        .faces
        .iter()
        .filter(|face| {
            face.score >= SUBJECT_MIN_SCORE && face.area() >= largest * SUBJECT_AREA_RATIO
        })
        .collect()
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

fn facts(evidence: &CullEvidence, largest: f32) -> Facts {
    let subjects = subjects(evidence, largest);
    let count = |state: EyeState| subjects.iter().filter(|face| face.eyes == state).count() as u32;
    let luminance = median(subjects.iter().map(|face| face.luminance).collect());
    let contrast = median(subjects.iter().map(|face| face.contrast).collect());
    Facts {
        face_error: evidence.face_status == FaceStatus::Error,
        subjects: subjects.len() as u32,
        open: count(EyeState::Open),
        closed: count(EyeState::Closed),
        unknown: count(EyeState::Unknown),
        // The sharpest subject: focus lands on someone, and one face measured
        // badly must not sink a sharp frame.
        eye_focus: subjects
            .iter()
            .filter_map(|face| face.eye_sharpness)
            .reduce(f32::max)
            .map(|focus| focus.max(0.0)),
        frame_focus: evidence.frame.sharpness.max(0.0),
        washed_out: luminance
            .zip(contrast)
            .is_some_and(|(luminance, contrast)| {
                luminance > WASHED_OUT_LUMA && contrast < WASHED_OUT_CONTRAST
            }),
        too_dark: luminance.is_some_and(|luminance| luminance < TOO_DARK_LUMA),
        nearly_black: luminance.is_some_and(|luminance| luminance < NEARLY_BLACK_LUMA),
    }
}

/// One verdict per input photo, in input order. Each photo comes with its
/// SigLIP embedding when the catalog has one (see [`group_cull_series`]).
pub fn judge_cull_frames(photos: &[(&Path, &CullEvidence, Option<&[f32]>)]) -> Vec<CullVerdict> {
    let mut verdicts: Vec<CullVerdict> = photos
        .iter()
        .map(|(_, evidence, _)| {
            let facts = facts(evidence, largest_face(evidence));
            let mut reasons = Vec::new();
            facts.quality_reasons(&mut reasons);
            CullVerdict {
                series: None,
                series_size: 1,
                rank: 1,
                role: if facts.face_error {
                    CullRole::Uncertain
                } else if facts.nearly_black {
                    CullRole::Reject
                } else {
                    CullRole::Single
                },
                reasons,
                subjects: facts.subjects,
                subjects_closed: facts.closed,
                sharpness_ratio: None,
            }
        })
        .collect();

    let captures: Vec<_> = photos
        .iter()
        .map(|(path, evidence, embedding)| (*path, &evidence.capture, *embedding))
        .collect();
    for (series_index, frames) in group_cull_series(&captures).into_iter().enumerate() {
        let lead = |frame: &Vec<usize>| photos[frame[0]].1;
        let largest = frames
            .iter()
            .map(|frame| largest_face(lead(frame)))
            .fold(0.0, f32::max);
        let facts: Vec<Facts> = frames
            .iter()
            .map(|frame| facts(lead(frame), largest))
            .collect();
        // Compare subject eyes among frames that have a measurable eye instead
        // of degrading the whole series to whole-frame sharpness when one frame
        // has a turned or undetected face. Frames without a measurable eye
        // still fall back to whole-frame focus relative to the series.
        let sharpest_eye = facts.iter().filter_map(|f| f.eye_focus).fold(0.0, f32::max);
        let sharpest_frame = facts.iter().map(|f| f.frame_focus).fold(0.0, f32::max);
        // The lower middle count across frames whose face detector ran cleanly:
        // a detector error must not lower the expected open-eye count, and in a
        // two-frame series neither frame makes the other's faces unseen.
        let usual_open = {
            let mut open: Vec<u32> = facts
                .iter()
                .filter(|f| !f.face_error)
                .map(|f| f.open)
                .collect();
            open.sort_unstable();
            open.get(open.len().saturating_sub(1) / 2)
                .copied()
                .unwrap_or(0) as f32
        };
        let ratio = |f: &Facts| {
            if let Some(eye) = f.eye_focus
                && sharpest_eye > 0.0
            {
                eye / sharpest_eye
            } else if sharpest_frame > 0.0 {
                f.frame_focus / sharpest_frame
            } else {
                1.0
            }
        };
        let band = |f: &Facts| u8::from(ratio(f) < FOCUS_BAND) + u8::from(ratio(f) < FOCUS_LOST);
        // Subjects whose open eyes this frame does not show, against what the
        // series usually shows: one frame catching an extra face neither wins
        // on it nor flags all the others. A face that is there with eyes the
        // evidence cannot read is a doubt; only a missing face is a fault.
        let unseen = |f: &Facts| {
            if f.face_error {
                0
            } else {
                (usual_open - f.open as f32).max(0.0) as u32
            }
        };
        let hidden = |f: &Facts| unseen(f).saturating_sub(f.closed);
        let missing = |f: &Facts| hidden(f).saturating_sub(f.unknown);

        let mut order: Vec<usize> = (0..frames.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&facts[a], &facts[b]);
            (
                a.face_error,
                a.unreadable(),
                a.closed,
                unseen(a),
                a.eye_focus.is_none(),
                band(a),
            )
                .cmp(&(
                    b.face_error,
                    b.unreadable(),
                    b.closed,
                    unseen(b),
                    b.eye_focus.is_none(),
                    band(b),
                ))
                .then(ratio(b).total_cmp(&ratio(a)))
        });
        let best = &facts[order[0]];
        let embedding = |frame: usize| frames[frame].iter().find_map(|&index| photos[index].2);
        let twin = |frame: usize| {
            let f = &facts[frame];
            f.open == best.open
                && f.closed == best.closed
                && embedding(frame)
                    .zip(embedding(order[0]))
                    .and_then(|(a, b)| cosine(a, b))
                    .is_some_and(|similarity| similarity >= SERIES_SAME_SCENE_COSINE)
        };

        for (position, &frame) in order.iter().enumerate() {
            let f = &facts[frame];
            let mut reasons = Vec::new();
            let role = if position == 0 {
                if facts.iter().any(|other| other.closed > f.closed) {
                    reasons.push(CullReason::EyesOpen);
                }
                if facts.iter().any(|other| {
                    !other.face_error
                        && other.closed >= f.closed
                        && unseen(other) >= unseen(f)
                        && band(other) > band(f)
                }) {
                    reasons.push(CullReason::InFocus);
                }
                f.quality_reasons(&mut reasons);
                CullRole::Best
            } else {
                if f.closed > best.closed {
                    reasons.push(CullReason::EyesClosed { faces: f.closed });
                }
                if hidden(f) > 0 {
                    reasons.push(CullReason::SubjectHidden { faces: hidden(f) });
                }
                if band(f) > 0 {
                    reasons.push(CullReason::SofterThanSeries { ratio: ratio(f) });
                }
                f.quality_reasons(&mut reasons);
                if f.face_error {
                    CullRole::Uncertain
                } else if twin(frame) {
                    CullRole::Alternative
                } else if missing(f) > 0 || (f.unreadable() && !best.unreadable()) {
                    CullRole::Reject
                } else if f.closed > best.closed || hidden(f) > 0 {
                    CullRole::Uncertain
                } else {
                    CullRole::Alternative
                }
            };
            for &index in &frames[frame] {
                verdicts[index] = CullVerdict {
                    series: Some(series_index as u32 + 1),
                    series_size: frames.len() as u32,
                    rank: position as u32 + 1,
                    role,
                    reasons: reasons.clone(),
                    subjects: f.subjects,
                    subjects_closed: f.closed,
                    sharpness_ratio: Some(ratio(f)),
                };
            }
        }
    }
    verdicts
}
