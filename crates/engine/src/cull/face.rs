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

//! Face evidence from the YuNet detector and, when available, the eye-state
//! model: every face within a budget gets its eye state, eye sharpness and
//! face luminance. YuNet returns boxes and landmarks, not eye
//! state or expression.

use image::{DynamicImage, GrayImage};
use redlnx_ml::{CULL_EYE_INPUT_SIZE, CullEyeStateModel, CullFaceDetection, CullFaceDetector};

use super::measure::{Rect, bbox_rect, luminance_stats, sharpness_at_width};
use super::types::{CullFace, EyeState, FaceStatus};

/// Faces measured per frame, largest first: a group portrait fits, and
/// detector confidence does not rank faces (a false face can outscore a real
/// one).
const FACE_BUDGET: usize = 12;
/// P(open) below which an eye counts as closed. The model reads featureless
/// patches (haze, deep shadow) as closed, so only a confident verdict flags;
/// 0.2 is a conservative choice on a small sample, not a calibration.
const EYE_CLOSED_BELOW: f32 = 0.2;
/// Eye crop side as a fraction of the interocular distance. Open Model Zoo's
/// reference consumer crops 1.8x the eye-corner width; an eye is about half
/// the interocular distance wide.
const EYE_CROP_IOD_FRACTION: f32 = 0.9;
/// Smallest eye crop side, in pixels of the analysed frame, that gets a
/// verdict and a sharpness: the model input, so no eye is upscaled into
/// either. Upscaled crops read closed on blurred and distant faces and lose
/// Laplacian energy that a larger face keeps.
const MIN_EYE_CROP_PX: f32 = CULL_EYE_INPUT_SIZE as f32;
/// Head roll beyond which axis-aligned eye crops no longer frame the eye the
/// way the model's training crops do.
const MAX_EYE_ROLL_DEG: f32 = 25.0;
/// Face luminance contrast below which a closed verdict is not trusted: the
/// model reads featureless patches (backlight, haze) as closed eyes.
const MIN_CLOSED_CONTRAST: f32 = 22.0;
/// A closed verdict is trusted only on a frontal, level head. Measured on
/// the YuNet landmarks of 97 faces the model read as closed: real closed eyes
/// sat within these bounds; profiles (the eyes'
/// distance foreshortened), heads bowed over an instrument and painted faces
/// fell outside. Ratios: eye-to-mouth drop over the interocular distance, and
/// where the nose sits between the eye line and the mouth line.
const FRONTAL_DROP: std::ops::RangeInclusive<f32> = 0.8..=1.25;
const LEVEL_NOSE_MAX: f32 = 0.62;
/// Width eye regions are resampled to before measuring sharpness.
const EYE_SHARPNESS_PX: u32 = CULL_EYE_INPUT_SIZE;

/// Detect and measure the faces of one frame. `gray` is `image` as luminance.
pub fn measure_cull_faces(
    detector: Option<&CullFaceDetector>,
    eye_model: Option<&CullEyeStateModel>,
    image: &DynamicImage,
    gray: &GrayImage,
) -> (FaceStatus, Vec<CullFace>) {
    let Some(detector) = detector else {
        return (FaceStatus::NotRun, Vec::new());
    };
    let detections = match detector.detect(image) {
        Ok(detections) => detections,
        Err(error) => {
            tracing::warn!(%error, "cull face detection failed");
            return (FaceStatus::Error, Vec::new());
        }
    };
    let faces = measure_detections(&detections, image, gray, |crop| {
        eye_model.and_then(|model| model.open_probability(crop).ok())
    });
    let status = if faces.is_empty() {
        FaceStatus::NoFace
    } else {
        FaceStatus::Detected
    };
    (status, faces)
}

/// Measure up to `FACE_BUDGET` detections, largest first. `open_probability`
/// answers P(open) for one model-sized crop, `None` when there is no model or
/// it cannot answer.
pub fn measure_detections(
    detections: &[CullFaceDetection],
    image: &DynamicImage,
    gray: &GrayImage,
    mut open_probability: impl FnMut(&image::RgbImage) -> Option<f32>,
) -> Vec<CullFace> {
    let mut detections: Vec<&CullFaceDetection> = detections
        .iter()
        .filter(|detection| detection.score.is_finite())
        .collect();
    let area = |face: &CullFaceDetection| face.bbox[2].max(0.0) * face.bbox[3].max(0.0);
    detections.sort_by(|a, b| area(b).total_cmp(&area(a)));
    detections
        .into_iter()
        .take(FACE_BUDGET)
        .filter_map(|detection| {
            let rect = bbox_rect(gray, detection.bbox)?;
            let (luminance, contrast) = luminance_stats(gray, rect);
            let verdicts: Vec<f32> = eye_crops(detection, image)
                .iter()
                .filter_map(&mut open_probability)
                .filter(|probability| probability.is_finite())
                .collect();
            let eyes = if verdicts.is_empty() {
                EyeState::Unknown
            } else if verdicts.iter().all(|&open| open < EYE_CLOSED_BELOW) {
                // One readable eye is a profile or a half-hidden face, not
                // evidence of a blink.
                if verdicts.len() < 2
                    || contrast < MIN_CLOSED_CONTRAST
                    || !frontal_level(detection, gray)
                {
                    EyeState::Unknown
                } else {
                    EyeState::Closed
                }
            } else {
                EyeState::Open
            };
            let eye_sharpness = eye_squares(detection, gray.width(), gray.height())
                .into_iter()
                .map(|eye| sharpness_at_width(gray, eye, EYE_SHARPNESS_PX))
                .reduce(f32::max);
            Some(CullFace {
                bbox: detection.bbox,
                score: detection.score.clamp(0.0, 1.0),
                eyes,
                eye_sharpness,
                luminance,
                contrast,
            })
        })
        .collect()
}

/// Whether the landmarks describe a frontal, level head (see `FRONTAL_DROP`).
fn frontal_level(face: &CullFaceDetection, gray: &GrayImage) -> bool {
    let Some(landmarks) = face.landmarks else {
        return false;
    };
    let (width, height) = (gray.width() as f32, gray.height() as f32);
    let [left, right, nose, mouth_left, mouth_right] =
        landmarks.map(|[x, y]| (x * width, y * height));
    let interocular = (right.0 - left.0).hypot(right.1 - left.1);
    let eye_y = (left.1 + right.1) / 2.0;
    let drop = (mouth_left.1 + mouth_right.1) / 2.0 - eye_y;
    if interocular <= 0.0 || drop <= 0.0 {
        return false;
    }
    FRONTAL_DROP.contains(&(drop / interocular)) && (nose.1 - eye_y) / drop <= LEVEL_NOSE_MAX
}

/// Model-sized crops centred on each eye landmark; an eye whose crop would be
/// too small, leave the frame, or sit on a strongly rolled head is skipped.
pub fn eye_crops(face: &CullFaceDetection, image: &DynamicImage) -> Vec<image::RgbImage> {
    eye_squares(face, image.width(), image.height())
        .into_iter()
        .map(|[x0, y0, x1, y1]| {
            image
                .crop_imm(x0, y0, x1 - x0, y1 - y0)
                .resize_exact(
                    CULL_EYE_INPUT_SIZE,
                    CULL_EYE_INPUT_SIZE,
                    image::imageops::FilterType::Triangle,
                )
                .to_rgb8()
        })
        .collect()
}

/// The square around each eye landmark that the eye verdict and the eye
/// sharpness both read.
fn eye_squares(face: &CullFaceDetection, width: u32, height: u32) -> Vec<Rect> {
    let Some(landmarks) = face.landmarks else {
        return Vec::new();
    };
    let (width, height) = (width as f32, height as f32);
    let [left, right] = [landmarks[0], landmarks[1]].map(|[x, y]| (x * width, y * height));
    let (dx, dy) = (right.0 - left.0, right.1 - left.1);
    let side = dx.hypot(dy) * EYE_CROP_IOD_FRACTION;
    let roll = dy.atan2(dx).to_degrees();
    let rolled = roll.abs().min(180.0 - roll.abs()) > MAX_EYE_ROLL_DEG;
    if !side.is_finite() || side < MIN_EYE_CROP_PX || rolled {
        return Vec::new();
    }
    [left, right]
        .into_iter()
        .filter_map(|(cx, cy)| {
            let (x0, y0) = (cx - side / 2.0, cy - side / 2.0);
            let inside = x0 >= 0.0 && y0 >= 0.0 && x0 + side <= width && y0 + side <= height;
            inside.then(|| {
                let (x0, y0, side) = (x0 as u32, y0 as u32, side as u32);
                [x0, y0, x0 + side, y0 + side]
            })
        })
        .collect()
}
