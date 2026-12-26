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

//! The face index's recognizers, on 112x112 crops aligned to the ArcFace
//! template, RGB, at a fixed batch padded with blank crops. ArcFace R50
//! (WebFace600K) reads (x - 127.5) / 127.5; SFace reads 0-255, its graph
//! normalizing.

use crate::inference_session::finite_output;
use crate::runtime::{InferenceSession, load_session_with_preference};
use image::RgbImage;
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::Path;
use std::sync::Mutex;

use super::align::ALIGNED_SIDE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognizerKind {
    ArcFaceR50,
    SFace,
}

impl RecognizerKind {
    fn input(self, value: u8) -> f32 {
        match self {
            RecognizerKind::ArcFaceR50 => (f32::from(value) - 127.5) / 127.5,
            RecognizerKind::SFace => f32::from(value),
        }
    }
}

/// A face's vector, of unit length, and its length before the normalization:
/// the recognizer's own measure of the face's quality.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceVector {
    pub vector: Vec<f32>,
    pub norm: f32,
}

pub struct FaceRecognizer {
    kind: RecognizerKind,
    batch: usize,
    execution_provider: String,
    session: Mutex<InferenceSession>,
}

impl FaceRecognizer {
    /// A recognizer that runs `batch` crops a Run.
    pub fn load(model_path: &Path, kind: RecognizerKind, batch: usize) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Face recognizer model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "face_index_embed")?;
        Ok(Self {
            kind,
            batch: batch.max(1),
            execution_provider,
            session: Mutex::new(session),
        })
    }

    pub fn kind(&self) -> RecognizerKind {
        self.kind
    }

    pub fn batch(&self) -> usize {
        self.batch
    }

    pub fn execution_provider(&self) -> &str {
        &self.execution_provider
    }

    /// One vector per crop, in order, from whole batches.
    pub fn embed(&self, crops: &[RgbImage]) -> Result<Vec<FaceVector>> {
        let side = ALIGNED_SIDE as usize;
        if let Some(crop) = crops
            .iter()
            .find(|crop| crop.dimensions() != (ALIGNED_SIDE, ALIGNED_SIDE))
        {
            return Err(PhotoStyleError::Inference(format!(
                "face crops are {side}x{side}, got {:?}",
                crop.dimensions()
            )));
        }
        let mut session = self.session.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("face recognizer lock poisoned: {error}"))
        })?;
        let mut vectors = Vec::with_capacity(crops.len());
        for chunk in crops.chunks(self.batch) {
            let mut input =
                Array4::<f32>::from_elem((self.batch, 3, side, side), self.kind.input(0));
            for (slot, crop) in chunk.iter().enumerate() {
                for (x, y, pixel) in crop.enumerate_pixels() {
                    for channel in 0..3 {
                        input[[slot, channel, y as usize, x as usize]] =
                            self.kind.input(pixel.0[channel]);
                    }
                }
            }
            let values = session.run("Face recognition", |ort_session| {
                let tensor = TensorRef::from_array_view(&input)?;
                let outputs = ort_session.run(ort::inputs![tensor])?;
                let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
                Ok(finite_output(values)?.to_vec())
            })?;
            if values.is_empty() || !values.len().is_multiple_of(self.batch) {
                return Err(PhotoStyleError::Inference(format!(
                    "face recognizer returned {} values for a batch of {}",
                    values.len(),
                    self.batch
                )));
            }
            let dims = values.len() / self.batch;
            vectors.extend(values.chunks(dims).take(chunk.len()).map(unit));
        }
        Ok(vectors)
    }
}

fn unit(raw: &[f32]) -> FaceVector {
    let norm = raw.iter().map(|value| value * value).sum::<f32>().sqrt();
    let scale = 1.0 / norm.max(1e-9);
    FaceVector {
        vector: raw.iter().map(|value| value * scale).collect(),
        norm,
    }
}
