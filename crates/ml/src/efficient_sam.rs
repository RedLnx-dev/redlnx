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

//! EfficientSAM-Ti point/box prompted segmentation.
//!
//! The Apache-2.0 April 2025 OpenCV export is distributed through
//! `RedLnx-deps/redlnx-runtime-deps`, not this repository. Its fixed contract is
//! RGB FP32 `[1,3,1024,1024]`, up to six prompt entries, three candidate mask
//! logits, and three predicted IoUs. RedLnx keeps the highest-IoU candidate as
//! a soft sigmoid weight map and restores the source aspect ratio before the
//! raster enters the shared mask seam.

use crate::raster_map::{aspect_true_dimensions, resample_square};
use crate::runtime::{InferenceSession, load_session_with_preference};
use ndarray::{Array3, Array4};
use ort::value::TensorRef;
use rayon::prelude::*;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const INPUT_SIZE: usize = 1024;
const MAX_PROMPTS: usize = 6;
const CANDIDATES: usize = 3;

#[derive(Debug, Clone, Copy)]
pub struct SamPromptPoint {
    pub x: f32,
    pub y: f32,
    pub positive: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SamPromptBox {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Debug, Clone)]
pub struct SamPrompt {
    pub points: Vec<SamPromptPoint>,
    pub selection_box: Option<SamPromptBox>,
}

#[derive(Debug, Clone)]
pub struct ClickSelectionMap {
    pub width: u32,
    pub height: u32,
    pub weights: Vec<f32>,
    pub predicted_iou: f32,
}

pub struct EfficientSamSegmenter {
    model_path: PathBuf,
    execution_provider: String,
    session: Mutex<InferenceSession>,
}

impl EfficientSamSegmenter {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "EfficientSAM model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "mask_efficient_sam")?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            execution_provider,
            session: Mutex::new(session),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn execution_provider(&self) -> String {
        self.session
            .lock()
            .map(|session| session.provider().to_string())
            .unwrap_or_else(|_| self.execution_provider.clone())
    }

    pub fn select(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
    ) -> Result<ClickSelectionMap> {
        validate_image(rgb, width, height)?;
        let (image, coordinates, labels) = preprocess(rgb, width, height, prompt)?;
        let mut session = self.session.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("EfficientSAM session lock poisoned: {error}"))
        })?;
        let (selected_logits, predicted_iou) =
            session.run("EfficientSAM inference", |ort_session| {
                let image = TensorRef::from_array_view(&image)?;
                let coordinates = TensorRef::from_array_view(&coordinates)?;
                let labels = TensorRef::from_array_view(&labels)?;
                let outputs = ort_session.run(ort::inputs![
                    "batched_images" => image,
                    "batched_point_coords" => coordinates,
                    "batched_point_labels" => labels,
                ])?;
                let (mask_shape, mask_logits) =
                    outputs["output_masks"].try_extract_tensor::<f32>()?;
                let (iou_shape, predicted_ious) =
                    outputs["iou_predictions"].try_extract_tensor::<f32>()?;
                Ok(
                    select_mask(mask_shape, mask_logits, iou_shape, predicted_ious)
                        .map(|(logits, iou)| (logits.to_vec(), iou)),
                )
            })??;
        // Only the selected plane survives ORT output release; decode outside the session lock.
        drop(session);
        Ok(decode_selected_logits(
            &selected_logits,
            predicted_iou,
            width,
            height,
        ))
    }
}

pub(crate) fn validate_image(rgb: &[u8], width: u32, height: u32) -> Result<()> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .unwrap_or(0);
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err(PhotoStyleError::Inference(format!(
            "EfficientSAM input buffer mismatch: {} bytes for {width}x{height}",
            rgb.len()
        )));
    }
    Ok(())
}

fn preprocess(
    rgb: &[u8],
    width: u32,
    height: u32,
    prompt: &SamPrompt,
) -> Result<(Array4<f32>, Array4<f32>, Array3<f32>)> {
    validate_prompt(prompt)?;
    let source = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(width, height, rgb)
        .expect("image length validated before preprocessing");
    let resized = image::imageops::resize(
        &source,
        INPUT_SIZE as u32,
        INPUT_SIZE as u32,
        image::imageops::FilterType::Triangle,
    );
    let pixels = INPUT_SIZE * INPUT_SIZE;
    let interleaved = resized.as_raw();
    let mut planar = vec![0.0_f32; pixels * 3];
    planar
        .par_chunks_mut(pixels)
        .enumerate()
        .for_each(|(channel, plane)| {
            for (index, value) in plane.iter_mut().enumerate() {
                *value = interleaved[index * 3 + channel] as f32 / 255.0;
            }
        });
    let image =
        Array4::from_shape_vec((1, 3, INPUT_SIZE, INPUT_SIZE), planar).map_err(|error| {
            PhotoStyleError::Inference(format!("EfficientSAM image shape: {error}"))
        })?;

    let mut coordinates = Array4::<f32>::zeros((1, 1, MAX_PROMPTS, 2));
    let mut labels = Array3::<f32>::from_elem((1, 1, MAX_PROMPTS), -1.0);
    let mut index = 0;
    for point in &prompt.points {
        coordinates[[0, 0, index, 0]] = model_coordinate(point.x);
        coordinates[[0, 0, index, 1]] = model_coordinate(point.y);
        labels[[0, 0, index]] = if point.positive { 1.0 } else { 0.0 };
        index += 1;
    }
    if let Some(selection_box) = prompt.selection_box {
        for (x, y, label) in [
            (selection_box.left, selection_box.top, 2.0),
            (selection_box.right, selection_box.bottom, 3.0),
        ] {
            coordinates[[0, 0, index, 0]] = model_coordinate(x);
            coordinates[[0, 0, index, 1]] = model_coordinate(y);
            labels[[0, 0, index]] = label;
            index += 1;
        }
    }
    Ok((image, coordinates, labels))
}

pub(crate) fn validate_prompt(prompt: &SamPrompt) -> Result<()> {
    let entries = prompt.points.len() + usize::from(prompt.selection_box.is_some()) * 2;
    if entries == 0 || entries > MAX_PROMPTS {
        return Err(PhotoStyleError::Inference(format!(
            "Click selection needs 1..={MAX_PROMPTS} prompt entries, got {entries}"
        )));
    }
    for point in &prompt.points {
        validate_coordinate(point.x, "point x")?;
        validate_coordinate(point.y, "point y")?;
    }
    if let Some(selection_box) = prompt.selection_box {
        validate_coordinate(selection_box.left, "box left")?;
        validate_coordinate(selection_box.top, "box top")?;
        validate_coordinate(selection_box.right, "box right")?;
        validate_coordinate(selection_box.bottom, "box bottom")?;
        if selection_box.left >= selection_box.right || selection_box.top >= selection_box.bottom {
            return Err(PhotoStyleError::Inference(
                "Click selection box must have positive width and height".to_string(),
            ));
        }
    }
    if prompt.selection_box.is_none() && !prompt.points.iter().any(|point| point.positive) {
        return Err(PhotoStyleError::Inference(
            "Click selection needs a foreground point or a selection box".to_string(),
        ));
    }
    Ok(())
}

fn validate_coordinate(value: f32, name: &str) -> Result<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(PhotoStyleError::Inference(format!(
            "Click selection {name} must be finite and normalized, got {value}"
        )));
    }
    Ok(())
}

fn model_coordinate(value: f32) -> f32 {
    value * (INPUT_SIZE - 1) as f32
}

fn select_mask<'a>(
    mask_shape: &[i64],
    mask_logits: &'a [f32],
    iou_shape: &[i64],
    predicted_ious: &[f32],
) -> Result<(&'a [f32], f32)> {
    let expected_mask_shape = [
        1,
        1,
        CANDIDATES as i64,
        INPUT_SIZE as i64,
        INPUT_SIZE as i64,
    ];
    let expected_iou_shape = [1, 1, CANDIDATES as i64];
    if mask_shape != expected_mask_shape || iou_shape != expected_iou_shape {
        return Err(PhotoStyleError::Inference(format!(
            "unexpected EfficientSAM output shapes: masks={mask_shape:?}, iou={iou_shape:?}"
        )));
    }
    let candidate = predicted_ious
        .iter()
        .enumerate()
        .filter(|(_, value)| value.is_finite())
        .max_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(index, _)| index)
        .ok_or_else(|| {
            PhotoStyleError::Inference("EfficientSAM returned no finite predicted IoU".to_string())
        })?;
    let plane = INPUT_SIZE * INPUT_SIZE;
    let start = candidate * plane;
    Ok((
        &mask_logits[start..start + plane],
        predicted_ious[candidate],
    ))
}

fn decode_selected_logits(
    logits: &[f32],
    predicted_iou: f32,
    source_width: u32,
    source_height: u32,
) -> ClickSelectionMap {
    let weights = logits
        .par_iter()
        .map(|logit| sigmoid(*logit))
        .collect::<Vec<_>>();
    let (width, height) = aspect_true_dimensions(source_width, source_height, INPUT_SIZE);
    ClickSelectionMap {
        width,
        height,
        weights: resample_square(&weights, INPUT_SIZE, width as usize, height as usize),
        predicted_iou,
    }
}

fn sigmoid(value: f32) -> f32 {
    if value >= 0.0 {
        1.0 / (1.0 + (-value).exp())
    } else {
        let exp = value.exp();
        exp / (1.0 + exp)
    }
}

#[cfg(test)]
#[path = "efficient_sam_tests.rs"]
mod tests;
