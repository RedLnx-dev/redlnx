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

//! 19-class face parsing for an explicitly installed ONNX model, on the GPU
//! provider chain like the other mask models.
//!
//! The parser consumes a detected face crop; it does not detect people or
//! project labels back onto the photograph. Triangle resize approximates the
//! upstream linear resize (99.65% label agreement on the qualified headshot).

use crate::cpu_session::load_cpu_session;
use crate::runtime::{InferenceSession, load_session_with_preference};
use image::RgbImage;
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{
    PhotoStyleError, Result,
    resource_budget::{Part, Permit, ram},
};
use std::path::Path;
use std::sync::Mutex;

pub const FACE_PARSER_SIZE: usize = 512;
pub const FACE_PARSER_CLASSES: usize = 19;
const PIXELS: usize = FACE_PARSER_SIZE * FACE_PARSER_SIZE;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
// The production CPU path reached 342,308 KiB process HWM on the qualified
// face crop. Round upward; larger explicit checkpoints scale by file size.
const MEASURED_CPU_PEAK_BYTES: u64 = 343 * 1024 * 1024;
const CONSUMER: &str = "mask_face_parts";

pub struct FaceClassMap {
    pub labels: Vec<u8>,
    /// Softmax probability of each winning label, in the same row-major order.
    pub confidence: Vec<f32>,
    pub class_counts: [usize; FACE_PARSER_CLASSES],
    pub logit_min: f32,
    pub logit_max: f32,
}

pub struct FaceParser {
    session: Mutex<InferenceSession>,
    forecast_bytes: u64,
}

impl FaceParser {
    /// Load on the session's provider chain, the whole graph on the GPU.
    pub fn load(model_path: &Path) -> Result<Self> {
        let forecast_bytes = load_forecast(model_path)?;
        let _admission = admit_memory(forecast_bytes, "load")?;
        let (session, _) = load_session_with_preference::<InferenceSession>(model_path, CONSUMER)?;
        Ok(Self {
            session: Mutex::new(session),
            forecast_bytes,
        })
    }

    /// Load only on CPU. Pass the caller's effective device choice; a GPU-pinned
    /// choice must never be silently ignored.
    pub fn load_cpu(model_path: &Path, requested_device: &str) -> Result<Self> {
        let requested = requested_device.trim().to_ascii_lowercase();
        if !matches!(requested.as_str(), "auto" | "cpu") {
            return Err(PhotoStyleError::Inference(format!(
                "face parsing is CPU-only; requested device {requested} is pinned"
            )));
        }
        let forecast_bytes = load_forecast(model_path)?;
        let _admission = admit_memory(forecast_bytes, "load")?;
        let (session, _) = load_cpu_session(model_path, CONSUMER)?;
        Ok(Self {
            session: Mutex::new(session),
            forecast_bytes,
        })
    }

    /// The provider of the live session, including after any session reload.
    pub fn provider(&self) -> String {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .provider()
            .to_string()
    }

    /// Return row-major labels for a 512x512 RGB face crop. Labels are only
    /// meaningful in crop coordinates until a caller reprojects them.
    pub fn parse(&self, rgb: &[u8], width: u32, height: u32) -> Result<FaceClassMap> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or_else(|| PhotoStyleError::Inference("face crop dimensions overflow".into()))?;
        if width == 0 || height == 0 || rgb.len() != expected {
            return Err(PhotoStyleError::Inference(format!(
                "face crop must contain {expected} RGB bytes for {width}x{height}; got {}",
                rgb.len()
            )));
        }
        let mut session = self.session.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("face parser session lock failed: {error}"))
        })?;
        let crop_bytes = u64::try_from(expected)
            .ok()
            .and_then(|bytes| bytes.checked_mul(2))
            .ok_or_else(|| PhotoStyleError::Inference("face crop memory size overflow".into()))?;
        let run_forecast = self.forecast_bytes.checked_add(crop_bytes).ok_or_else(|| {
            PhotoStyleError::Inference("face parser run forecast overflow".into())
        })?;
        let _admission = admit_memory(run_forecast, "run")?;
        let image = RgbImage::from_raw(width, height, rgb.to_vec())
            .ok_or_else(|| PhotoStyleError::Inference("invalid face crop RGB layout".into()))?;
        let resized = image::imageops::resize(
            &image,
            FACE_PARSER_SIZE as u32,
            FACE_PARSER_SIZE as u32,
            image::imageops::FilterType::Triangle,
        );
        let mut input = Array4::<f32>::zeros((1, 3, FACE_PARSER_SIZE, FACE_PARSER_SIZE));
        for (index, pixel) in resized.as_raw().as_chunks::<3>().0.iter().enumerate() {
            let y = index / FACE_PARSER_SIZE;
            let x = index % FACE_PARSER_SIZE;
            for channel in 0..3 {
                input[[0, channel, y, x]] =
                    (f32::from(pixel[channel]) / 255.0 - MEAN[channel]) / STD[channel];
            }
        }
        session.run("face parser inference", |ort_session| {
            let tensor = TensorRef::from_array_view(&input)?;
            // The two auxiliary training heads stay on the device.
            let selected = ort::session::RunOptions::new()?
                .with_outputs(ort::session::OutputSelector::no_default().with("output"));
            let outputs =
                ort_session.run_with_options(ort::inputs!["input" => tensor], &selected)?;
            let Some(output) = outputs.get("output") else {
                return Ok(Err(PhotoStyleError::Inference(
                    "face parser output tensor is missing".into(),
                )));
            };
            let (shape, logits) = output.try_extract_tensor::<f32>()?;
            let shape = shape.iter().copied().collect::<Vec<_>>();
            Ok(FaceClassMap::from_logits(&shape, logits))
        })?
    }
}

fn load_forecast(model_path: &Path) -> Result<u64> {
    let file_bytes = std::fs::metadata(model_path)
        .map_err(|error| {
            PhotoStyleError::NotFound(format!(
                "face parser model {}: {error}",
                model_path.display()
            ))
        })?
        .len();
    file_bytes
        .checked_mul(6)
        .filter(|_| file_bytes > 0)
        .ok_or_else(|| PhotoStyleError::Inference("invalid face parser model size".into()))
        .map(|bytes| bytes.max(MEASURED_CPU_PEAK_BYTES))
}

/// Wait for the forecast in the RAM ONNX part.
fn admit_memory(bytes: u64, operation: &str) -> Result<Permit> {
    ram(Part::Onnx)
        .acquire(bytes, || false)
        .ok_or_else(|| PhotoStyleError::Inference(format!("face parser {operation}: no memory")))
}

impl FaceClassMap {
    /// Validate and classify borrowed model output while ORT still owns it.
    pub fn from_logits(shape: &[i64], logits: &[f32]) -> Result<Self> {
        let expected_shape = [
            1,
            FACE_PARSER_CLASSES as i64,
            FACE_PARSER_SIZE as i64,
            FACE_PARSER_SIZE as i64,
        ];
        if shape != expected_shape.as_slice() || logits.len() != FACE_PARSER_CLASSES * PIXELS {
            return Err(PhotoStyleError::Inference(format!(
                "face parser output shape {shape:?} has {} values; expected 1x{FACE_PARSER_CLASSES}x{FACE_PARSER_SIZE}x{FACE_PARSER_SIZE}",
                logits.len()
            )));
        }
        if logits.iter().any(|value| !value.is_finite()) {
            return Err(PhotoStyleError::Inference(
                "face parser returned non-finite logits".into(),
            ));
        }
        let mut labels = vec![0_u8; PIXELS];
        let mut confidence = vec![0.0_f32; PIXELS];
        let mut class_counts = [0_usize; FACE_PARSER_CLASSES];
        for (pixel, (label, probability)) in labels.iter_mut().zip(&mut confidence).enumerate() {
            let mut best = logits[pixel];
            for class in 1..FACE_PARSER_CLASSES {
                let score = logits[class * PIXELS + pixel];
                if score > best {
                    best = score;
                    *label = class as u8;
                }
            }
            let sum_exp: f32 = (0..FACE_PARSER_CLASSES)
                .map(|class| (logits[class * PIXELS + pixel] - best).exp())
                .sum();
            *probability = 1.0 / sum_exp;
            class_counts[usize::from(*label)] += 1;
        }
        Ok(Self {
            labels,
            confidence,
            class_counts,
            logit_min: logits.iter().copied().fold(f32::INFINITY, f32::min),
            logit_max: logits.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        })
    }
}
