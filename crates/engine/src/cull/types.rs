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

//! Data carried through the cull: the persisted per-photo evidence (capture
//! facts, frame measures, faces) and the per-photo verdict a series yields.

use serde::{Deserialize, Serialize};

/// Version of the [`CullEvidence`] contract. Bump when a field changes meaning
/// or source: rows persisted under an older schema are recomputed, never
/// reinterpreted.
pub const CULL_EVIDENCE_SCHEMA: u32 = 5;

/// Everything the verdict reads for one photo. The semantic stage persists it
/// and the cull session reuses it, so both evaluate the same inputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CullEvidence {
    pub schema: u32,
    pub capture: CullCapture,
    pub frame: FrameMeasures,
    pub face_status: FaceStatus,
    /// Detected faces, largest first, within the measurement budget.
    pub faces: Vec<CullFace>,
    /// Fingerprint of the face-detector model behind `faces`; `None` when no
    /// detector was available.
    pub face_model: Option<String>,
    /// Fingerprint of the eye-state model behind [`CullFace::eyes`]; `None`
    /// when it did not run.
    pub eye_model: Option<String>,
}

/// The capture facts series grouping reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CullCapture {
    /// EXIF `DateTimeOriginal` as unix seconds.
    pub timestamp: Option<f64>,
    pub focal_length: Option<f32>,
    /// 8x8 average hash of the analysed frame.
    pub hash: u64,
}

/// Whole-frame measures on the analysed frame. Sharpness is only comparable
/// between frames analysed at the same size, which is why the verdict reads
/// it relative to the series and never against a fixed threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameMeasures {
    pub sharpness: f32,
    /// Fractions of pixels at the top and bottom of the luminance range.
    pub highlight_clipping: f32,
    pub shadow_clipping: f32,
}

/// What the face detector established. Absence of a model, absence of faces
/// and an inference error are distinct outcomes, never folded into defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceStatus {
    #[default]
    NotRun,
    NoFace,
    Detected,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EyeState {
    /// No eye-state model, or no eye crop the model can read.
    #[default]
    Unknown,
    Open,
    Closed,
}

/// One detected face with the measures taken on it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CullFace {
    /// Normalized x, y, width, height.
    pub bbox: [f32; 4],
    pub score: f32,
    pub eyes: EyeState,
    /// Sharpness around the sharper eye; `None` when no eye crop reaches the
    /// eye-state model input (a small, rolled or cut-off face).
    pub eye_sharpness: Option<f32>,
    /// Mean and standard deviation of the face box luminance, 0-255.
    pub luminance: f32,
    pub contrast: f32,
}

impl CullFace {
    pub fn area(&self) -> f32 {
        self.bbox[2].max(0.0) * self.bbox[3].max(0.0)
    }
}

/// Where a photo stands after the verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CullRole {
    /// First of its series.
    Best,
    /// Kept in the series, ranked below the best.
    Alternative,
    /// Proposed for rejection, with at least one reason.
    Reject,
    /// Ranked below the best with a doubt the evidence cannot settle (eyes
    /// not readable, eyes closed): not proposed for rejection, the reasons
    /// say what is in doubt.
    Uncertain,
    /// No series: nothing to compare it with.
    Single,
}

/// Why a photo holds its role. Codes, not prose: the UI words them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum CullReason {
    /// Subjects with closed eyes where a sibling frame has fewer.
    EyesClosed { faces: u32 },
    /// Fewer subject faces visible than the series shows elsewhere.
    SubjectHidden { faces: u32 },
    /// Subject focus as a fraction of the sharpest frame of the series.
    SofterThanSeries { ratio: f32 },
    /// Subject faces too bright and flat to read (flare, blown highlights).
    SubjectWashedOut,
    /// Subject faces too dark to read.
    SubjectTooDark,
    /// The best frame won on eyes: a sibling has subjects with closed eyes.
    EyesOpen,
    /// The best frame won on focus: a sibling with no fewer faults is softer.
    InFocus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CullVerdict {
    /// Series index, shared by every frame of one series; `None` for singles.
    pub series: Option<u32>,
    pub series_size: u32,
    /// 1-based position inside the series (1 for singles).
    pub rank: u32,
    pub role: CullRole,
    pub reasons: Vec<CullReason>,
    /// Faces judged as subjects, and how many of them have closed eyes.
    pub subjects: u32,
    pub subjects_closed: u32,
    /// Subject (or frame) focus relative to the sharpest frame of the series.
    pub sharpness_ratio: Option<f32>,
}
