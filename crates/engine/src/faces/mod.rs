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

//! The people index's grouping, on the CPU over exact similarities held in
//! RAM. Inside an event the reliable faces (Seed) are clustered by average
//! linkage under cannot-links and the smaller ones (Attach) join a cluster
//! only by a clear margin; across events a group joins a person through its
//! best faces. Thresholds, margins and the order of the steps were measured
//! on reference events against eye-made labels.

mod event;
mod hac;
mod people;

pub use event::{EventFaces, FaceLinks, group_event};
pub use hac::{Dissimilarity, average_linkage, average_linkage_watched};
pub use people::{
    EventGroup, GroupedEvent, KnownPrototypes, PersonRef, assign_people, group_similarity,
    people_of_groups,
};

/// One face as the grouping reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceInput {
    /// The photo, for the cannot-link of two faces of one photo.
    pub photo: u32,
    pub score: f32,
    /// Distance between the eyes on a 2048 px long side.
    pub eye_px: f32,
    /// The head's turn in degrees, either side.
    pub yaw: f32,
    /// The recognizer's vector length before its normalization.
    pub norm: f32,
}

/// The recognizer whose vectors are grouped: the thresholds are its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recognizer {
    ArcFaceR50,
    SFace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupingParams {
    pub seed_score: f32,
    pub seed_eye_px: f32,
    pub seed_yaw: f32,
    /// Vectors shorter than this are too uncertain to cluster.
    pub seed_norm: f32,
    pub attach_score: f32,
    pub attach_eye_px: f32,
    /// An Attach face's best group beats its second by at least this much.
    pub attach_margin: f32,
    /// Quantile of the similarities of two faces of one photo (two people)
    /// that sets the face threshold.
    pub threshold_quantile: f64,
    /// The face threshold of a catalog with too few such pairs.
    pub default_threshold: f32,
    /// A group joins a person at this similarity of their best faces...
    pub person_threshold: f32,
    /// ...ahead of the next person by this much.
    pub person_margin: f32,
}

/// Same-photo pairs below which the calibration falls back to the default.
pub const MIN_CALIBRATION_PAIRS: usize = 500;

impl GroupingParams {
    /// Seed from YOLOv8n-face score 0.5, 16 px between the eyes at 2048 and
    /// 50 degrees of turn; Attach from 10 px. The norm floors are the 20th
    /// percentile of the labelled faces, the defaults the pooled same-photo
    /// quantiles, all measured on reference events.
    pub fn for_recognizer(recognizer: Recognizer) -> Self {
        let (seed_norm, threshold_quantile, default_threshold, person_threshold, person_margin) =
            match recognizer {
                Recognizer::ArcFaceR50 => (19.22, 0.999, 0.307, 0.45, 0.05),
                Recognizer::SFace => (7.28, 0.995, 0.385, 0.55, 0.10),
            };
        Self {
            seed_score: 0.5,
            seed_eye_px: 16.0,
            seed_yaw: 50.0,
            seed_norm,
            attach_score: 0.0,
            attach_eye_px: 10.0,
            attach_margin: 0.05,
            threshold_quantile,
            default_threshold,
            person_threshold,
            person_margin,
        }
    }

    pub fn is_seed(&self, face: &FaceInput) -> bool {
        face.score >= self.seed_score
            && face.eye_px >= self.seed_eye_px
            && face.yaw.abs() < self.seed_yaw
            && face.norm >= self.seed_norm
    }

    pub fn is_attach(&self, face: &FaceInput) -> bool {
        !self.is_seed(face) && face.score >= self.attach_score && face.eye_px >= self.attach_eye_px
    }

    /// The face threshold of a catalog from the similarities of its pairs of
    /// Seed faces in one photo: their `threshold_quantile`, interpolated
    /// linearly between ranks, or the default below
    /// [`MIN_CALIBRATION_PAIRS`].
    pub fn calibrated_threshold(&self, mut same_photo: Vec<f32>) -> f32 {
        if same_photo.len() < MIN_CALIBRATION_PAIRS {
            return self.default_threshold;
        }
        same_photo.sort_by(f32::total_cmp);
        let rank = self.threshold_quantile * (same_photo.len() - 1) as f64;
        let (low, high) = (rank.floor() as usize, rank.ceil() as usize);
        let weight = rank - low as f64;
        (f64::from(same_photo[low]) * (1.0 - weight) + f64::from(same_photo[high]) * weight) as f32
    }
}

/// Cosine of two unit vectors, summed in eight lanes so it vectorizes.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    let (head_a, tail_a) = a.as_chunks::<8>();
    let (head_b, tail_b) = b.split_at(head_a.len() * 8);
    for (x, y) in head_a.iter().zip(head_b.as_chunks::<8>().0) {
        for ((lane, x), y) in lanes.iter_mut().zip(x).zip(y) {
            *lane += x * y;
        }
    }
    lanes.iter().sum::<f32>() + tail_a.iter().zip(tail_b).map(|(x, y)| x * y).sum::<f32>()
}
