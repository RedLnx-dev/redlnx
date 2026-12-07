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

//! The single evaluation path: the cull session, the semantic stage and the
//! Library auto-cull build [`CullEvidence`] here, so a persisted row and a
//! live analysis cannot disagree.

use image::DynamicImage;
use redlnx_ml::{CullEyeStateModel, CullFaceDetector};

use super::face::measure_cull_faces;
use super::measure::frame_measures;
use super::series::average_hash;
use super::types::{CULL_EVIDENCE_SCHEMA, CullCapture, CullEvidence, FaceStatus};

/// Fingerprints of the face-detector and eye-state models an analysis runs
/// with; `None` for a model that is not available.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CullModelIds {
    pub face: Option<String>,
    pub eye: Option<String>,
}

/// The models one analysis runs, each when available.
#[derive(Clone, Copy, Default)]
pub struct CullModels<'a> {
    pub detector: Option<&'a CullFaceDetector>,
    pub eye: Option<&'a CullEyeStateModel>,
}

/// Measure one decoded frame. `timestamp` and `focal_length` come from the
/// photo's EXIF.
pub fn analyze_cull_frame(
    image: &DynamicImage,
    timestamp: Option<f64>,
    focal_length: Option<f32>,
    models: CullModels<'_>,
    ids: &CullModelIds,
) -> CullEvidence {
    let gray = image.to_luma8();
    let (face_status, faces) = measure_cull_faces(models.detector, models.eye, image, &gray);
    CullEvidence {
        schema: CULL_EVIDENCE_SCHEMA,
        capture: CullCapture {
            timestamp,
            focal_length,
            hash: average_hash(image),
        },
        frame: frame_measures(&gray),
        face_status,
        faces,
        face_model: ids.face.clone(),
        eye_model: ids.eye.clone(),
    }
}

impl CullEvidence {
    /// Whether a persisted record can stand in for a fresh analysis made with
    /// the given models. A detector error (or a run before a detector existed)
    /// is never reused so a transient failure gets re-measured.
    pub fn is_current(&self, ids: &CullModelIds) -> bool {
        self.schema == CULL_EVIDENCE_SCHEMA
            && self.face_model == ids.face
            && self.eye_model == ids.eye
            && self.face_status != FaceStatus::Error
            && !(ids.face.is_some() && self.face_status == FaceStatus::NotRun)
    }
}
