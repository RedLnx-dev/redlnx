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

//! YuNet ONNX face detector for culling.

use crate::cpu_session::load_cpu_session;
use crate::runtime::{InferenceSession, load_session_with_preference};
use image::DynamicImage;
use ndarray::Array4;
use ort::{session::Session, value::TensorRef};
use redlnx_common::{PhotoStyleError, Result};
use std::path::Path;
use std::sync::Mutex;

const DEFAULT_INPUT_SIZE: InputSize = InputSize {
    width: 640,
    height: 640,
};
const CONF_THRESHOLD: f32 = 0.55;
const NMS_THRESHOLD: f32 = 0.30;
const STRIDES: [usize; 3] = [8, 16, 32];

#[derive(Debug, Clone, PartialEq)]
pub struct CullFaceDetection {
    pub score: f32,
    /// Normalized original-image bbox: x, y, width, height.
    pub bbox: [f32; 4],
    /// Normalized original-image landmarks: left eye, right eye, nose, left mouth, right mouth.
    pub landmarks: Option<[[f32; 2]; 5]>,
}

pub struct CullFaceDetector {
    execution_provider: String,
    input_size: InputSize,
    session: Mutex<InferenceSession>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InputSize {
    width: usize,
    height: usize,
}

#[derive(Clone, Copy)]
struct PreprocessMeta {
    original_width: f32,
    original_height: f32,
    scale_x: f32,
    scale_y: f32,
}

struct YunetTensor {
    name: String,
    values: Vec<f32>,
}

#[derive(Clone, Copy)]
enum TensorKind {
    Class,
    Objectness,
    Bbox,
    Keypoints,
}

#[derive(Clone, Copy)]
struct ScaleOutputs {
    stride: usize,
    cls_idx: Option<usize>,
    obj_idx: Option<usize>,
    bbox_idx: Option<usize>,
    keypoints_idx: Option<usize>,
}

impl CullFaceDetector {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Cull face detector model not found: {}",
                model_path.display()
            )));
        }

        let (session, execution_provider) = load_cpu_session(model_path, "cull_face_detector")?;
        Self::with_session(session, execution_provider)
    }

    /// The detector of the face-part masks: the whole graph on the GPU
    /// provider chain, beside the culling detector's CPU session.
    pub fn load_for_masks(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Face detector model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "mask_face_detect")?;
        Self::with_session(session, execution_provider)
    }

    fn with_session(session: InferenceSession, execution_provider: String) -> Result<Self> {
        let input_size = detect_input_size(session.session()?).unwrap_or(DEFAULT_INPUT_SIZE);
        Ok(Self {
            execution_provider,
            input_size,
            session: Mutex::new(session),
        })
    }

    pub fn execution_provider(&self) -> &str {
        &self.execution_provider
    }

    pub fn architecture(&self) -> &'static str {
        "YuNet"
    }

    pub fn input_dimensions(&self) -> (usize, usize) {
        (self.input_size.width, self.input_size.height)
    }

    pub fn detect(&self, image: &DynamicImage) -> Result<Vec<CullFaceDetection>> {
        let (input, meta) = preprocess_image(image, self.input_size);
        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("Failed to lock cull face detector session: {e}"))
        })?;
        let tensors = session.run("Cull face detector inference", |ort_session| {
            let tensor_ref = TensorRef::from_array_view(&input)?;
            let outputs = ort_session.run(ort::inputs![tensor_ref])?;
            outputs
                .iter()
                .map(|(name, value)| {
                    let (_, values) = value.try_extract_tensor::<f32>()?;
                    Ok(YunetTensor {
                        name: name.to_string(),
                        values: values.to_vec(),
                    })
                })
                .collect::<ort::Result<Vec<_>>>()
        })?;

        Ok(decode_yunet_outputs(
            &tensors,
            meta,
            self.input_size,
            CONF_THRESHOLD,
            NMS_THRESHOLD,
        ))
    }
}

fn detect_input_size(session: &Session) -> Option<InputSize> {
    let shape = session.inputs().first()?.dtype().tensor_shape()?;
    if shape.len() < 4 {
        return None;
    }
    let height = shape[shape.len() - 2];
    let width = shape[shape.len() - 1];
    if height <= 0 || width <= 0 {
        return None;
    }
    Some(InputSize {
        width: width as usize,
        height: height as usize,
    })
}

fn preprocess_image(image: &DynamicImage, input_size: InputSize) -> (Array4<f32>, PreprocessMeta) {
    let input_width = input_size.width.max(32);
    let input_height = input_size.height.max(32);
    let original_width = image.width().max(1) as f32;
    let original_height = image.height().max(1) as f32;
    let scale = (input_width as f32 / original_width).min(input_height as f32 / original_height);
    let resized_width = ((original_width * scale).round() as u32).clamp(1, input_width as u32);
    let resized_height = ((original_height * scale).round() as u32).clamp(1, input_height as u32);
    let scale_x = resized_width as f32 / original_width;
    let scale_y = resized_height as f32 / original_height;
    let resized = image
        .resize_exact(
            resized_width,
            resized_height,
            image::imageops::FilterType::Triangle,
        )
        .to_rgb8();
    let mut tensor = Array4::<f32>::zeros((1, 3, input_height, input_width));

    for y in 0..resized_height as usize {
        for x in 0..resized_width as usize {
            let pixel = resized.get_pixel(x as u32, y as u32).0;
            tensor[[0, 0, y, x]] = pixel[2] as f32;
            tensor[[0, 1, y, x]] = pixel[1] as f32;
            tensor[[0, 2, y, x]] = pixel[0] as f32;
        }
    }

    (
        tensor,
        PreprocessMeta {
            original_width,
            original_height,
            scale_x,
            scale_y,
        },
    )
}

fn decode_yunet_outputs(
    tensors: &[YunetTensor],
    meta: PreprocessMeta,
    input_size: InputSize,
    conf_threshold: f32,
    nms_threshold: f32,
) -> Vec<CullFaceDetection> {
    let mut scales = STRIDES
        .iter()
        .map(|stride| ScaleOutputs {
            stride: *stride,
            cls_idx: None,
            obj_idx: None,
            bbox_idx: None,
            keypoints_idx: None,
        })
        .collect::<Vec<_>>();

    for (idx, tensor) in tensors.iter().enumerate() {
        let Some((kind, stride)) = infer_tensor_layout(tensor) else {
            continue;
        };
        if let Some(scale) = scales.iter_mut().find(|scale| scale.stride == stride) {
            match kind {
                TensorKind::Class => scale.cls_idx = Some(idx),
                TensorKind::Objectness => scale.obj_idx = Some(idx),
                TensorKind::Bbox => scale.bbox_idx = Some(idx),
                TensorKind::Keypoints => scale.keypoints_idx = Some(idx),
            }
        }
    }

    let mut detections = Vec::new();
    for scale in scales {
        let (Some(cls_idx), Some(obj_idx), Some(bbox_idx), Some(keypoints_idx)) = (
            scale.cls_idx,
            scale.obj_idx,
            scale.bbox_idx,
            scale.keypoints_idx,
        ) else {
            continue;
        };
        let cls_tensor = &tensors[cls_idx];
        let obj_tensor = &tensors[obj_idx];
        let bbox_tensor = &tensors[bbox_idx];
        let keypoint_tensor = &tensors[keypoints_idx];
        let grid_width = input_size.width / scale.stride;
        let grid_height = input_size.height / scale.stride;
        if grid_width == 0 || grid_height == 0 {
            continue;
        }

        let candidates = grid_width * grid_height;
        for idx in 0..candidates {
            let Some(score) = decode_yunet_score(cls_tensor, obj_tensor, idx) else {
                continue;
            };
            if score < conf_threshold {
                continue;
            }
            let bbox_offset = idx * 4;
            let keypoint_offset = idx * 10;
            if bbox_offset + 3 >= bbox_tensor.values.len()
                || keypoint_offset + 9 >= keypoint_tensor.values.len()
            {
                continue;
            }

            let col = idx % grid_width;
            let row = idx / grid_width;
            let stride = scale.stride as f32;
            let cx = (col as f32 + bbox_tensor.values[bbox_offset]) * stride;
            let cy = (row as f32 + bbox_tensor.values[bbox_offset + 1]) * stride;
            let width = bbox_tensor.values[bbox_offset + 2].exp() * stride;
            let height = bbox_tensor.values[bbox_offset + 3].exp() * stride;
            let x0 = ((cx - width * 0.5) / meta.scale_x).clamp(0.0, meta.original_width);
            let y0 = ((cy - height * 0.5) / meta.scale_y).clamp(0.0, meta.original_height);
            let x1 = ((cx + width * 0.5) / meta.scale_x).clamp(0.0, meta.original_width);
            let y1 = ((cy + height * 0.5) / meta.scale_y).clamp(0.0, meta.original_height);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }

            detections.push(CullFaceDetection {
                score,
                bbox: [
                    (x0 / meta.original_width).clamp(0.0, 1.0),
                    (y0 / meta.original_height).clamp(0.0, 1.0),
                    ((x1 - x0) / meta.original_width).clamp(0.0, 1.0),
                    ((y1 - y0) / meta.original_height).clamp(0.0, 1.0),
                ],
                landmarks: Some(decode_yunet_landmarks(
                    &keypoint_tensor.values,
                    keypoint_offset,
                    col,
                    row,
                    stride,
                    meta,
                )),
            });
        }
    }

    nms(detections, nms_threshold, 12)
}

fn decode_yunet_score(
    cls_tensor: &YunetTensor,
    obj_tensor: &YunetTensor,
    idx: usize,
) -> Option<f32> {
    let cls_score = cls_tensor.values.get(idx).copied()?.clamp(0.0, 1.0);
    let obj_score = obj_tensor.values.get(idx).copied()?.clamp(0.0, 1.0);
    Some((cls_score * obj_score).sqrt().clamp(0.0, 1.0))
}

fn decode_yunet_landmarks(
    values: &[f32],
    offset: usize,
    col: usize,
    row: usize,
    stride: f32,
    meta: PreprocessMeta,
) -> [[f32; 2]; 5] {
    let raw_point = |point_idx: usize| {
        let x = (values[offset + point_idx * 2] + col as f32) * stride / meta.scale_x;
        let y = (values[offset + point_idx * 2 + 1] + row as f32) * stride / meta.scale_y;
        [
            (x / meta.original_width).clamp(0.0, 1.0),
            (y / meta.original_height).clamp(0.0, 1.0),
        ]
    };
    let points = [
        raw_point(0),
        raw_point(1),
        raw_point(2),
        raw_point(3),
        raw_point(4),
    ];
    [points[1], points[0], points[2], points[4], points[3]]
}

fn infer_tensor_layout(tensor: &YunetTensor) -> Option<(TensorKind, usize)> {
    let name = tensor.name.to_ascii_lowercase();
    let stride = STRIDES.into_iter().find(|stride| {
        name.contains(&format!("_{stride}")) || name.contains(&format!("stride{stride}"))
    })?;
    let kind = if name.contains("cls") {
        TensorKind::Class
    } else if name.contains("obj") {
        TensorKind::Objectness
    } else if name.contains("bbox") {
        TensorKind::Bbox
    } else if name.contains("kps") || name.contains("landmark") {
        TensorKind::Keypoints
    } else {
        return None;
    };
    Some((kind, stride))
}

fn nms(
    mut detections: Vec<CullFaceDetection>,
    threshold: f32,
    limit: usize,
) -> Vec<CullFaceDetection> {
    detections.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut kept: Vec<CullFaceDetection> = Vec::new();
    for detection in detections {
        if kept
            .iter()
            .all(|kept_detection| iou(&detection.bbox, &kept_detection.bbox) < threshold)
        {
            kept.push(detection);
            if kept.len() >= limit {
                break;
            }
        }
    }
    kept
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let (ax1, ay1, ax2, ay2) = (a[0], a[1], a[0] + a[2], a[1] + a[3]);
    let (bx1, by1, bx2, by2) = (b[0], b[1], b[0] + b[2], b[1] + b[3]);
    let ix1 = ax1.max(bx1);
    let iy1 = ay1.max(by1);
    let ix2 = ax2.min(bx2);
    let iy2 = ay2.min(by2);
    let intersection = (ix2 - ix1).max(0.0) * (iy2 - iy1).max(0.0);
    let union = a[2] * a[3] + b[2] * b[3] - intersection;
    if union <= 0.0 {
        0.0
    } else {
        intersection / union
    }
}

#[cfg(test)]
#[path = "cull_face_detector_tests.rs"]
mod tests;
