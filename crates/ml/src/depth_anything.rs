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

//! Depth-Anything-V2-Small relative-depth inference.
//!
//! Only the Apache-2.0 Small checkpoint is supported. The pinned FP16-weight
//! ONNX asset stays in `redlnx-runtime-deps`; its FP32 I/O contract is
//! `pixel_values [1,3,H,W] -> predicted_depth [1,H,W]`, with patch-aligned axes.

use crate::raster_map::{aspect_true_dimensions, resample_bilinear};
use crate::runtime::{InferenceSession, load_session_with_preference};
use ndarray::Array4;
use ort::value::TensorRef;
use rayon::prelude::*;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, atomic::AtomicU64};

pub const DEFAULT_MAX_DIMENSION: usize = 1036;
const PATCH_SIZE: usize = 14;
const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

pub struct RelativeDepthMap {
    pub width: u32,
    pub height: u32,
    pub weights: Vec<f32>,
}

pub struct DepthAnythingEstimator {
    model_path: PathBuf,
    execution_provider: String,
    session: Mutex<InferenceSession>,
    inference_count: AtomicU64,
    max_dimension: usize,
}

impl DepthAnythingEstimator {
    pub fn load(model_path: &Path) -> Result<Self> {
        let max_dimension = DEFAULT_MAX_DIMENSION;
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Depth-Anything model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "mask_depth_anything")?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            execution_provider,
            session: Mutex::new(session),
            inference_count: AtomicU64::new(0),
            max_dimension,
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn max_dimension(&self) -> usize {
        self.max_dimension
    }

    pub fn execution_provider(&self) -> String {
        self.session
            .lock()
            .map(|session| session.provider().to_string())
            .unwrap_or_else(|_| self.execution_provider.clone())
    }

    pub fn inference_count(&self) -> u64 {
        self.inference_count
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn predict_relative_depth(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<RelativeDepthMap> {
        validate_image(rgb, width, height)?;
        let (input_width, input_height) = input_dimensions(width, height, self.max_dimension);
        let input = preprocess(rgb, width, height, input_width, input_height)?;
        self.inference_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut session = self.session.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("Depth-Anything session lock poisoned: {error}"))
        })?;
        let (shape, values) = session.run("Depth-Anything inference", |ort_session| {
            let input = TensorRef::from_array_view(&input)?;
            let outputs = ort_session.run(ort::inputs!["pixel_values" => input])?;
            let (shape, values) = outputs["predicted_depth"].try_extract_tensor::<f32>()?;
            Ok((shape.iter().copied().collect::<Vec<_>>(), values.to_vec()))
        })?;
        if shape != [1, input_height as i64, input_width as i64]
            || values.len() != input_width * input_height
        {
            return Err(PhotoStyleError::Inference(format!(
                "unexpected Depth-Anything output: shape={shape:?}, values={}",
                values.len()
            )));
        }
        let normalized = normalize_near_to_far(&values)?;
        let (map_width, map_height) = aspect_true_dimensions(width, height, self.max_dimension);
        Ok(RelativeDepthMap {
            width: map_width,
            height: map_height,
            weights: resample_bilinear(
                &normalized,
                input_width,
                input_height,
                map_width as usize,
                map_height as usize,
            ),
        })
    }
}

fn validate_image(rgb: &[u8], width: u32, height: u32) -> Result<()> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .unwrap_or(0);
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err(PhotoStyleError::Inference(format!(
            "Depth-Anything input buffer mismatch: {} bytes for {width}x{height}",
            rgb.len()
        )));
    }
    Ok(())
}

fn input_dimensions(width: u32, height: u32, cap: usize) -> (usize, usize) {
    let edge = (cap / PATCH_SIZE).max(1) * PATCH_SIZE;
    let scale = edge as f64 / width.max(height).max(1) as f64;
    let align = |value: u32| {
        ((value as f64 * scale / PATCH_SIZE as f64).round() as usize).max(1) * PATCH_SIZE
    };
    (align(width).min(edge), align(height).min(edge))
}

fn preprocess(
    rgb: &[u8],
    width: u32,
    height: u32,
    input_width: usize,
    input_height: usize,
) -> Result<Array4<f32>> {
    let source = image::RgbImage::from_raw(width, height, rgb.to_vec())
        .expect("image length validated before Depth-Anything preprocessing");
    let resized = image::imageops::resize(
        &source,
        input_width as u32,
        input_height as u32,
        image::imageops::FilterType::CatmullRom,
    );
    let pixels = input_width * input_height;
    let interleaved = resized.as_raw();
    let mut planar = vec![0.0_f32; pixels * 3];
    planar
        .par_chunks_mut(pixels)
        .enumerate()
        .for_each(|(channel, plane)| {
            for (index, value) in plane.iter_mut().enumerate() {
                let scaled = interleaved[index * 3 + channel] as f32 / 255.0;
                *value = (scaled - IMAGENET_MEAN[channel]) / IMAGENET_STD[channel];
            }
        });
    Array4::from_shape_vec((1, 3, input_height, input_width), planar)
        .map_err(|error| PhotoStyleError::Inference(format!("Depth-Anything input shape: {error}")))
}

fn normalize_near_to_far(values: &[f32]) -> Result<Vec<f32>> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(PhotoStyleError::Inference(
            "Depth-Anything returned non-finite depth values".to_string(),
        ));
    }
    let minimum = values.iter().copied().fold(f32::INFINITY, f32::min);
    let maximum = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let span = maximum - minimum;
    if !span.is_finite() || span <= f32::EPSILON {
        return Err(PhotoStyleError::Inference(format!(
            "Depth-Anything returned a degenerate depth span: {minimum}..{maximum}"
        )));
    }
    Ok(values
        .par_iter()
        .map(|value| ((maximum - *value) / span).clamp(0.0, 1.0))
        .collect())
}

#[cfg(test)]
#[path = "depth_anything_tests.rs"]
mod tests;
