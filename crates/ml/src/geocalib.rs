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

//! GeoCalib perspective fields (cvg/GeoCalib, Apache-2.0; weights CC-BY-4.0).
//! The ONNX contains the network forward only; the upstream LM loop is deliberately excluded.

pub mod lm;

use crate::runtime::{InferenceSession, load_session_with_preference};
use ndarray::Array4;
use ort::value::TensorRef;
use rayon::prelude::*;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SHORT_EDGE: usize = 320;
const EDGE_MULTIPLE: usize = 32;

#[derive(Debug, Clone)]
pub struct PerspectiveFields {
    pub width: usize,
    pub height: usize,
    pub up: Vec<[f32; 2]>,
    pub up_confidence: Vec<f32>,
    pub latitude: Vec<f32>,
    pub latitude_confidence: Vec<f32>,
}

/// A calibration in the camera frame of the `width`×`height` input image:
/// unit up vector (x right, y down, z forward), focal in pixels per half
/// long edge, and the mean confidence of the up field.
pub fn image_gravity(
    calibration: &lm::Calibration,
    fields: &PerspectiveFields,
    width: u32,
    height: u32,
) -> ([f32; 3], f32, f32) {
    // Input pixels per field pixel: the short-edge resize before the centre crop.
    let scale = f64::from(width.min(height)) / SHORT_EDGE as f64;
    let half = (f64::from(width.max(height)) - 1.0).max(1.0) * 0.5;
    let confidence =
        fields.up_confidence.iter().sum::<f32>() / fields.up_confidence.len().max(1) as f32;
    (
        calibration.up().map(|v| v as f32),
        (calibration.focal_pixels * scale / half) as f32,
        confidence,
    )
}

pub struct GeoCalibEstimator {
    model_path: PathBuf,
    execution_provider: String,
    /// One session per input orientation, landscape first. A CUDA session
    /// that alternates between the two field shapes pays ~3 s per switch
    /// (measured on every switch of 60 photos); a session per shape does not.
    /// The portrait one loads with the first portrait photo.
    sessions: [Mutex<Option<InferenceSession>>; 2],
}

impl GeoCalibEstimator {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "GeoCalib model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "geocalib")?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            execution_provider,
            sessions: [Mutex::new(Some(session)), Mutex::new(None)],
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn execution_provider(&self) -> String {
        self.sessions[0]
            .lock()
            .ok()
            .and_then(|session| {
                session
                    .as_ref()
                    .map(|session| session.provider().to_string())
            })
            .unwrap_or_else(|| self.execution_provider.clone())
    }

    pub fn predict_fields(&self, rgb: &[u8], width: u32, height: u32) -> Result<PerspectiveFields> {
        let tensor = preprocess(rgb, width, height)?;
        let (_, _, output_height, output_width) = tensor.dim();
        let mut slot = self.sessions[usize::from(output_height > output_width)]
            .lock()
            .map_err(|error| {
                PhotoStyleError::Inference(format!("GeoCalib session lock poisoned: {error}"))
            })?;
        if slot.is_none() {
            *slot = Some(
                load_session_with_preference::<InferenceSession>(&self.model_path, "geocalib")?.0,
            );
        }
        let session = slot.as_mut().expect("session loaded above");
        let outputs = session.run("GeoCalib inference", |ort_session| {
            let tensor_ref = TensorRef::from_array_view(&tensor)?;
            let values = ort_session.run(ort::inputs![tensor_ref])?;
            let mut extracted = Vec::with_capacity(4);
            for index in 0..4 {
                let (shape, data) = values[index].try_extract_tensor::<f32>()?;
                extracted.push((shape.iter().copied().collect::<Vec<_>>(), data.to_vec()));
            }
            Ok(extracted)
        })?;
        decode_outputs(outputs, output_width, output_height)
    }
}

fn decode_outputs(
    outputs: Vec<(Vec<i64>, Vec<f32>)>,
    width: usize,
    height: usize,
) -> Result<PerspectiveFields> {
    let pixels = width * height;
    let expected_shapes = [
        vec![1, 2, height as i64, width as i64],
        vec![1, height as i64, width as i64],
        vec![1, 1, height as i64, width as i64],
        vec![1, height as i64, width as i64],
    ];
    if outputs.len() != expected_shapes.len()
        || outputs
            .iter()
            .zip(&expected_shapes)
            .any(|((shape, _), expected)| shape != expected)
    {
        let shapes = outputs
            .iter()
            .map(|(shape, _)| shape.clone())
            .collect::<Vec<_>>();
        return Err(PhotoStyleError::Inference(format!(
            "unexpected GeoCalib output shapes: {shapes:?}"
        )));
    }
    let mut iter = outputs.into_iter();
    let (_, up_values) = iter.next().expect("four outputs validated");
    let (_, up_confidence) = iter.next().expect("four outputs validated");
    let (_, latitude) = iter.next().expect("four outputs validated");
    let (_, latitude_confidence) = iter.next().expect("four outputs validated");
    let up = (0..pixels)
        .map(|index| [up_values[index], up_values[pixels + index]])
        .collect();
    Ok(PerspectiveFields {
        width,
        height,
        up,
        up_confidence,
        latitude,
        latitude_confidence,
    })
}

fn preprocess(rgb: &[u8], width: u32, height: u32) -> Result<Array4<f32>> {
    if width == 0 || height == 0 || rgb.len() != width as usize * height as usize * 3 {
        return Err(PhotoStyleError::Inference(format!(
            "GeoCalib input buffer mismatch: {} bytes for {width}x{height}",
            rgb.len()
        )));
    }
    let (source_width, source_height) = (width as usize, height as usize);
    let aspect = source_width as f32 / source_height as f32;
    let (resized_width, resized_height) = if source_width >= source_height {
        ((SHORT_EDGE as f32 * aspect) as usize, SHORT_EDGE)
    } else {
        (SHORT_EDGE, (SHORT_EDGE as f32 / aspect) as usize)
    };
    let output_width = resized_width / EDGE_MULTIPLE * EDGE_MULTIPLE;
    let output_height = resized_height / EDGE_MULTIPLE * EDGE_MULTIPLE;
    let crop_left = (resized_width - output_width).div_ceil(2);
    let crop_top = (resized_height - output_height).div_ceil(2);
    let source = rgb
        .par_chunks_exact(3)
        .map(|pixel| {
            [
                pixel[0] as f32 / 255.0,
                pixel[1] as f32 / 255.0,
                pixel[2] as f32 / 255.0,
            ]
        })
        .collect::<Vec<_>>();
    let filtered = antialias(
        source,
        source_width,
        source_height,
        resized_width,
        resized_height,
    );
    let mut resized = vec![[0.0_f32; 3]; output_width * output_height];
    resized
        .par_chunks_mut(output_width)
        .enumerate()
        .for_each(|(output_y, row)| {
            let resized_y = output_y + crop_top;
            let source_y =
                ((resized_y as f32 + 0.5) * source_height as f32 / resized_height as f32 - 0.5)
                    .clamp(0.0, source_height.saturating_sub(1) as f32);
            let y0 = source_y.floor() as usize;
            let y1 = (y0 + 1).min(source_height - 1);
            let fy = source_y - y0 as f32;
            for (output_x, pixel) in row.iter_mut().enumerate() {
                let resized_x = output_x + crop_left;
                let source_x =
                    ((resized_x as f32 + 0.5) * source_width as f32 / resized_width as f32 - 0.5)
                        .clamp(0.0, source_width.saturating_sub(1) as f32);
                let x0 = source_x.floor() as usize;
                let x1 = (x0 + 1).min(source_width - 1);
                let fx = source_x - x0 as f32;
                for channel in 0..3 {
                    let top = filtered[y0 * source_width + x0][channel] * (1.0 - fx)
                        + filtered[y0 * source_width + x1][channel] * fx;
                    let bottom = filtered[y1 * source_width + x0][channel] * (1.0 - fx)
                        + filtered[y1 * source_width + x1][channel] * fx;
                    pixel[channel] = top * (1.0 - fy) + bottom * fy;
                }
            }
        });
    let pixels = output_width * output_height;
    let mut planar = vec![0.0_f32; pixels * 3];
    for (index, pixel) in resized.into_iter().enumerate() {
        for channel in 0..3 {
            planar[channel * pixels + index] = pixel[channel];
        }
    }
    Array4::from_shape_vec((1, 3, output_height, output_width), planar)
        .map_err(|error| PhotoStyleError::Inference(format!("GeoCalib input shape: {error}")))
}

fn antialias(
    source: Vec<[f32; 3]>,
    width: usize,
    height: usize,
    resized_width: usize,
    resized_height: usize,
) -> Vec<[f32; 3]> {
    let factors = [
        height as f32 / resized_height as f32,
        width as f32 / resized_width as f32,
    ];
    if factors[0].max(factors[1]) <= 1.0 {
        return source;
    }
    let sigmas = [
        ((factors[0] - 1.0) * 0.5).max(0.001),
        ((factors[1] - 1.0) * 0.5).max(0.001),
    ];
    let kernels = sigmas.map(gaussian_kernel);
    let horizontal = convolve_horizontal(&source, width, height, &kernels[1]);
    convolve_vertical(&horizontal, width, height, &kernels[0])
}

fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let mut size = (4.0 * sigma).max(3.0) as usize;
    if size.is_multiple_of(2) {
        size += 1;
    }
    let radius = (size / 2) as isize;
    let mut kernel = (-radius..=radius)
        .map(|offset| (-(offset as f32).powi(2) / (2.0 * sigma * sigma)).exp())
        .collect::<Vec<_>>();
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|value| *value /= sum);
    kernel
}

fn reflect_index(mut index: isize, length: usize) -> usize {
    if length <= 1 {
        return 0;
    }
    let end = length as isize - 1;
    while index < 0 || index > end {
        index = if index < 0 { -index } else { 2 * end - index };
    }
    index as usize
}

fn convolve_horizontal(
    source: &[[f32; 3]],
    width: usize,
    _height: usize,
    kernel: &[f32],
) -> Vec<[f32; 3]> {
    let radius = (kernel.len() / 2) as isize;
    let mut output = vec![[0.0; 3]; source.len()];
    output
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, pixel) in row.iter_mut().enumerate() {
                for (kernel_index, weight) in kernel.iter().enumerate() {
                    let source_x =
                        reflect_index(x as isize + kernel_index as isize - radius, width);
                    for channel in 0..3 {
                        pixel[channel] += source[y * width + source_x][channel] * weight;
                    }
                }
            }
        });
    output
}

fn convolve_vertical(
    source: &[[f32; 3]],
    width: usize,
    height: usize,
    kernel: &[f32],
) -> Vec<[f32; 3]> {
    let radius = (kernel.len() / 2) as isize;
    let mut output = vec![[0.0; 3]; source.len()];
    output
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, pixel) in row.iter_mut().enumerate() {
                for (kernel_index, weight) in kernel.iter().enumerate() {
                    let source_y =
                        reflect_index(y as isize + kernel_index as isize - radius, height);
                    for channel in 0..3 {
                        pixel[channel] += source[source_y * width + x][channel] * weight;
                    }
                }
            }
        });
    output
}
