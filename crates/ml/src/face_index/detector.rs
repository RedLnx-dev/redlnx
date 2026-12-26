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

//! YOLOv8n-face (derronqi's WIDER FACE weights) at a fixed 4x3x1024x1024
//! input: each photo letterboxed into the square, centred on grey 114, RGB
//! over 255. Its three heads give per cell 64 box-distance bins (four sides of
//! 16), the face logit and five points (x, y, visibility).

use crate::inference_session::finite_output;
use crate::runtime::{InferenceSession, load_session_with_preference};
use image::RgbImage;
use ort::session::SessionOutputs;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::Path;
use std::sync::Mutex;

use super::resize::resize_rgb;

/// Side of the square input.
pub const DETECTOR_SIDE: usize = 1024;
/// Photos per Run; a shorter batch is padded with grey.
pub const DETECTOR_BATCH: usize = 4;
/// Faces scoring lower are not kept; the grouping seeds from 0.5.
const SCORE_THRESHOLD: f32 = 0.4;
const NMS_IOU: f32 = 0.45;
const PAD: f32 = 114.0 / 255.0;
const BINS: usize = 16;
const SCORE_CHANNEL: usize = 4 * BINS;
const CHANNELS: usize = SCORE_CHANNEL + 1 + 15;
const STRIDES: [usize; 3] = [8, 16, 32];

#[derive(Debug, Clone, PartialEq)]
pub struct IndexedFace {
    pub score: f32,
    /// Normalized to the image: x, y, width, height.
    pub bbox: [f32; 4],
    /// Normalized to the image, in the ArcFace template's order: the eye on
    /// the image's left, the one on its right, the nose tip, the mouth corner
    /// on the left, the one on the right. A point of a face at the frame's
    /// edge may fall just outside it.
    pub landmarks: [[f32; 2]; 5],
}

impl IndexedFace {
    /// The five points in the pixels of a `width` x `height` frame.
    pub fn points(&self, width: u32, height: u32) -> [[f32; 2]; 5] {
        self.landmarks
            .map(|[x, y]| [x * width as f32, y * height as f32])
    }
}

pub struct FaceIndexDetector {
    execution_provider: String,
    state: Mutex<RunState>,
}

/// The session and the batch it reads, kept from one Run to the next.
struct RunState {
    session: InferenceSession,
    input: Vec<f32>,
}

/// One slot of the input: three planes of the square.
const SLOT: usize = 3 * DETECTOR_SIDE * DETECTOR_SIDE;

/// A photo letterboxed into one slot of the detector's input. Built where the
/// photo is decoded, so the feeder of the device only copies it into the
/// batch.
pub struct DetectorInput {
    planes: Vec<f32>,
    letterbox: Letterbox,
}

impl DetectorInput {
    /// `image` fitted into the square, its scale rounded as Python's `round`
    /// (half to even) does in the reference pipeline, and centred on grey.
    pub fn new(image: &RgbImage) -> Self {
        let (width, height) = image.dimensions();
        let scale = fit_scale(width, height);
        let fit = |length: u32| {
            ((f64::from(length) * scale).round_ties_even() as u32).clamp(1, DETECTOR_SIDE as u32)
        };
        let fitted = resize_rgb(image, fit(width), fit(height));
        let mut planes = vec![PAD; SLOT];
        let letterbox = letterbox(&mut planes, &fitted, scale as f32, (width, height));
        Self { planes, letterbox }
    }

    /// The bytes it holds.
    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(self.planes.as_slice())
    }
}

/// Where a photo sits in its slot of the input.
struct Letterbox {
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

/// One head's output: `[batch, CHANNELS, side, side]` for one stride.
struct Head<'a> {
    stride: usize,
    side: usize,
    values: &'a [f32],
}

impl FaceIndexDetector {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Face index detector model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "face_index_detect")?;
        let side = DETECTOR_SIDE as i64;
        let fixed = session.session()?.inputs().first().is_some_and(|input| {
            input.dtype().tensor_shape().is_some_and(|shape| {
                shape
                    .iter()
                    .copied()
                    .eq([DETECTOR_BATCH as i64, 3, side, side])
            })
        });
        if !fixed {
            return Err(PhotoStyleError::Inference(format!(
                "{} does not take a fixed [{DETECTOR_BATCH}, 3, {side}, {side}] input",
                model_path.display()
            )));
        }
        Ok(Self {
            execution_provider,
            state: Mutex::new(RunState {
                session,
                input: Vec::new(),
            }),
        })
    }

    pub fn execution_provider(&self) -> &str {
        &self.execution_provider
    }

    /// The faces of up to [`DETECTOR_BATCH`] photos, one list per photo, the
    /// highest score first.
    pub fn detect(&self, photos: &[&DetectorInput]) -> Result<Vec<Vec<IndexedFace>>> {
        if photos.len() > DETECTOR_BATCH {
            return Err(PhotoStyleError::Inference(format!(
                "face index detector takes {DETECTOR_BATCH} photos a Run, got {}",
                photos.len()
            )));
        }
        let mut state = self.state.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("face index detector lock poisoned: {error}"))
        })?;
        let RunState { session, input } = &mut *state;
        input.resize(DETECTOR_BATCH * SLOT, PAD);
        let mut filled = photos.iter();
        for slot in input.as_chunks_mut::<SLOT>().0 {
            match filled.next() {
                Some(photo) => slot.copy_from_slice(&photo.planes),
                None => slot.fill(PAD),
            }
        }
        let shape = [DETECTOR_BATCH, 3, DETECTOR_SIDE, DETECTOR_SIDE];
        // The heads are decoded in place, while the Run's outputs live.
        session.run("Face index detection", |ort_session| {
            let tensor = TensorRef::from_array_view((shape, input.as_slice()))?;
            let outputs = ort_session.run(ort::inputs![tensor])?;
            let heads = heads(&outputs)?;
            for head in &heads {
                finite_output(head.values)?;
            }
            Ok(photos
                .iter()
                .enumerate()
                .map(|(slot, photo)| decode(&heads, slot, &photo.letterbox))
                .collect())
        })
    }
}

fn fit_scale(width: u32, height: u32) -> f64 {
    let side = DETECTOR_SIDE as f64;
    (side / f64::from(width)).min(side / f64::from(height))
}

/// Centre `resized`, fitted at `scale` from a photo of the given size, in
/// `slot`, its three planes of the input.
fn letterbox(
    slot: &mut [f32],
    resized: &RgbImage,
    scale: f32,
    (photo_width, photo_height): (u32, u32),
) -> Letterbox {
    let width = resized.width() as usize;
    let left = (DETECTOR_SIDE - width) / 2;
    let top = (DETECTOR_SIDE - resized.height() as usize) / 2;
    let (planes, _) = slot.as_chunks_mut::<{ DETECTOR_SIDE * DETECTOR_SIDE }>();
    for (channel, plane) in planes.iter_mut().enumerate() {
        let (rows, _) = plane.as_chunks_mut::<DETECTOR_SIDE>();
        for (row, pixels) in rows
            .iter_mut()
            .skip(top)
            .zip(resized.as_raw().chunks_exact(width * 3))
        {
            for (value, pixel) in row[left..left + width]
                .iter_mut()
                .zip(pixels.as_chunks::<3>().0)
            {
                *value = f32::from(pixel[channel]) / 255.0;
            }
        }
    }
    Letterbox {
        scale,
        left: left as f32,
        top: top as f32,
        width: photo_width as f32,
        height: photo_height as f32,
    }
}

/// The three heads by stride, whatever the graph's output order, read where
/// the Run left them.
fn heads<'a>(outputs: &'a SessionOutputs<'_>) -> ort::Result<Vec<Head<'a>>> {
    let tensors = (0..outputs.len())
        .map(|index| outputs[index].try_extract_tensor::<f32>())
        .collect::<ort::Result<Vec<_>>>()?;
    STRIDES
        .iter()
        .map(|&stride| {
            let side = DETECTOR_SIDE / stride;
            let want = [DETECTOR_BATCH, CHANNELS, side, side].map(|dim| dim as i64);
            tensors
                .iter()
                .find(|(shape, _)| shape.iter().copied().eq(want))
                .map(|&(_, values)| Head {
                    stride,
                    side,
                    values,
                })
                .ok_or_else(|| {
                    ort::Error::new(format!(
                        "face index detector has no {want:?} head for stride {stride}"
                    ))
                })
        })
        .collect()
}

struct Candidate {
    score: f32,
    corners: [f32; 4],
    points: [[f32; 2]; 5],
}

fn decode(heads: &[Head<'_>], slot: usize, letterbox: &Letterbox) -> Vec<IndexedFace> {
    let logit_floor = (SCORE_THRESHOLD / (1.0 - SCORE_THRESHOLD)).ln() - 1e-3;
    let to_image = |x: f32, y: f32| {
        [
            (x - letterbox.left) / letterbox.scale,
            (y - letterbox.top) / letterbox.scale,
        ]
    };
    let mut candidates = Vec::new();
    for head in heads {
        let cells = head.side * head.side;
        let base = slot * CHANNELS * cells;
        let stride = head.stride as f32;
        for cell in 0..cells {
            let channel = |index: usize| head.values[base + index * cells + cell];
            let logit = channel(SCORE_CHANNEL);
            if logit < logit_floor {
                continue;
            }
            let score = 1.0 / (1.0 + (-logit).exp());
            if score < SCORE_THRESHOLD {
                continue;
            }
            let (gx, gy) = ((cell % head.side) as f32, (cell / head.side) as f32);
            let side = |index: usize| distance(|bin| channel(index * BINS + bin));
            let (cx, cy) = (gx + 0.5, gy + 0.5);
            let [x0, y0] = to_image((cx - side(0)) * stride, (cy - side(1)) * stride);
            let [x1, y1] = to_image((cx + side(2)) * stride, (cy + side(3)) * stride);
            let points = std::array::from_fn(|point| {
                let at = SCORE_CHANNEL + 1 + point * 3;
                to_image(
                    (channel(at) * 2.0 + gx) * stride,
                    (channel(at + 1) * 2.0 + gy) * stride,
                )
            });
            let corners = [
                x0.clamp(0.0, letterbox.width),
                y0.clamp(0.0, letterbox.height),
                x1.clamp(0.0, letterbox.width),
                y1.clamp(0.0, letterbox.height),
            ];
            if corners[2] > corners[0] && corners[3] > corners[1] {
                candidates.push(Candidate {
                    score,
                    corners,
                    points,
                });
            }
        }
    }
    suppress(candidates)
        .into_iter()
        .map(|face| {
            let [x0, y0, x1, y1] = face.corners;
            IndexedFace {
                score: face.score,
                bbox: [
                    x0 / letterbox.width,
                    y0 / letterbox.height,
                    (x1 - x0) / letterbox.width,
                    (y1 - y0) / letterbox.height,
                ],
                landmarks: face
                    .points
                    .map(|[x, y]| [x / letterbox.width, y / letterbox.height]),
            }
        })
        .collect()
}

/// The expected distance of one side's 16 bins: their softmax over 0..16.
fn distance(bin: impl Fn(usize) -> f32) -> f32 {
    let peak = (0..BINS).map(&bin).fold(f32::NEG_INFINITY, f32::max);
    let (mut total, mut weighted) = (0.0, 0.0);
    for index in 0..BINS {
        let weight = (bin(index) - peak).exp();
        total += weight;
        weighted += weight * index as f32;
    }
    weighted / total
}

/// Greedy non-maximum suppression, highest score first.
fn suppress(mut candidates: Vec<Candidate>) -> Vec<Candidate> {
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Candidate> = Vec::new();
    for candidate in candidates {
        if kept
            .iter()
            .all(|face| overlap(&face.corners, &candidate.corners) < NMS_IOU)
        {
            kept.push(candidate);
        }
    }
    kept
}

fn overlap(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let width = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let height = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = width * height;
    let area = |c: &[f32; 4]| (c[2] - c[0]) * (c[3] - c[1]);
    inter / (area(a) + area(b) - inter + 1e-9)
}
