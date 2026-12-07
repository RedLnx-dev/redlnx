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

//! Intel `open-closed-eye-0001` eye-state classifier for culling: one 32x32
//! eye crop in, P(open) out. The graph starts at a convolution, so the
//! Model Optimizer normalization of the upstream manifest, `(x - 127) / 255`
//! on BGR, is applied here; raw 0-255 input overflows its softmax into NaN.
//!
//! Class order is `[closed, open]`. The model README says `[open, closed]`,
//! but Open Model Zoo's own consumer (`gaze_estimation_demo`,
//! `eye_state_estimator.cpp` at 2023.3.0) reads an eye as open when
//! `output[0] < output[1]`, and real crops agree: wide-open eyes score high
//! on index 1, lids and featureless patches on index 0.

use crate::cpu_session::load_cpu_session;
use crate::runtime::InferenceSession;
use image::RgbImage;
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::Path;
use std::sync::Mutex;

/// Side of the square eye crop the model reads.
pub const CULL_EYE_INPUT_SIZE: u32 = 32;
const INPUT_NAME: &str = "input.1";
const OUTPUT_NAME: &str = "19";

pub struct CullEyeStateModel {
    execution_provider: String,
    session: Mutex<InferenceSession>,
}

impl CullEyeStateModel {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "Cull eye-state model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) = load_cpu_session(model_path, "cull_eye_state")?;
        let graph = session.session()?;
        let input_ok = graph.inputs().first().is_some_and(|input| {
            let side = i64::from(CULL_EYE_INPUT_SIZE);
            input.name() == INPUT_NAME
                && input
                    .dtype()
                    .tensor_shape()
                    .is_some_and(|shape| shape.iter().copied().eq([1, 3, side, side]))
        });
        let output_ok = graph
            .outputs()
            .first()
            .is_some_and(|output| output.name() == OUTPUT_NAME);
        if !input_ok || !output_ok {
            return Err(PhotoStyleError::Inference(format!(
                "{} is not open-closed-eye-0001: expected input '{INPUT_NAME}' [1,3,32,32] and output '{OUTPUT_NAME}'",
                model_path.display()
            )));
        }
        Ok(Self {
            execution_provider,
            session: Mutex::new(session),
        })
    }

    pub fn execution_provider(&self) -> &str {
        &self.execution_provider
    }

    /// Probability that the eye in `crop` (RGB, 32x32) is open.
    pub fn open_probability(&self, crop: &RgbImage) -> Result<f32> {
        if crop.dimensions() != (CULL_EYE_INPUT_SIZE, CULL_EYE_INPUT_SIZE) {
            return Err(PhotoStyleError::Inference(format!(
                "eye crop must be {CULL_EYE_INPUT_SIZE}x{CULL_EYE_INPUT_SIZE}, got {:?}",
                crop.dimensions()
            )));
        }
        let side = CULL_EYE_INPUT_SIZE as usize;
        let mut input = Array4::<f32>::zeros((1, 3, side, side));
        for (x, y, pixel) in crop.enumerate_pixels() {
            let [r, g, b] = pixel.0;
            for (channel, value) in [b, g, r].into_iter().enumerate() {
                input[[0, channel, y as usize, x as usize]] = (f32::from(value) - 127.0) / 255.0;
            }
        }
        let mut session = self.session.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("Cull eye-state session lock poisoned: {error}"))
        })?;
        let values = session.run("Cull eye-state inference", |ort_session| {
            let tensor = TensorRef::from_array_view(&input)?;
            let outputs = ort_session.run(ort::inputs![INPUT_NAME => tensor])?;
            let (_, values) = outputs[OUTPUT_NAME].try_extract_tensor::<f32>()?;
            Ok(values.to_vec())
        })?;
        parse_open_probability(&values)
    }
}

/// The softmax `[closed, open]`: exactly two finite probabilities, or an error.
fn parse_open_probability(values: &[f32]) -> Result<f32> {
    match values {
        [closed, open] if open.is_finite() && closed.is_finite() => Ok(open.clamp(0.0, 1.0)),
        _ => Err(PhotoStyleError::Inference(format!(
            "eye-state output must be two finite probabilities, got {values:?}"
        ))),
    }
}

#[cfg(test)]
#[path = "cull_eye_state_tests.rs"]
mod tests;
