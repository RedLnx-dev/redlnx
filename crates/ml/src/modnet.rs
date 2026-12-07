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

//! MODNet photographic portrait matting (FP32) — selectable alternative to
//! RVM in the light matting tier. Portrait-trained: without people it can
//! invent a subject (measured 0.470 coverage on a still life), so RVM is the
//! tier's default and this model an explicit user choice.
//!
//! Model: `modnet-fp32.onnx`, exported from the official checkpoint
//! `modnet_photographic_portrait_matting.ckpt` of `ZHKKKe/MODNet` by
//! RedLnx's export script; upstream releases code and models
//! under Apache-2.0, attribution in the repo NOTICE. Weights are distributed
//! via `RedLnx-deps/redlnx-runtime-deps`, not this repository.
//!
//! I/O contract (set by the export): input `input` FP32 NCHW `[B,3,H,W]`
//! normalized to `[-1, 1]`, H and W multiples of 32; output `output` FP32
//! `[B,1,H,W]` alpha at the input resolution.
//!
//! Preprocessing ports the upstream reference inference: scale the short side
//! to 512, floor both sides to multiples of 32 (min 32) with the reference
//! `int()` truncation, bilinear, `(x/255 - 0.5) / 0.5` (not ImageNet
//! statistics). The alpha is returned at the inference resolution; consumers
//! resample (`ForegroundMap` docs).

use crate::birefnet::ForegroundMap;
use crate::runtime::{InferenceSession, load_session_with_cpu_threads, physical_cpu_threads};
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MODNET_REFERENCE_SHORT_SIDE: f64 = 512.0;

/// One MODNet ONNX session behind the crate's provider-preference chain.
/// Mirrors `MattingSegmenter`: `predict_alpha` is `&self` (session under a
/// `Mutex`), since the producer is a serialized job.
pub struct ModnetMattingSegmenter {
    model_path: PathBuf,
    session: Mutex<InferenceSession>,
}

impl ModnetMattingSegmenter {
    pub fn load(model_path: &Path) -> Result<Self> {
        Self::load_with_cpu_threads(model_path, physical_cpu_threads())
    }

    pub fn load_with_cpu_threads(model_path: &Path, cpu_intra_threads: usize) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "MODNet matting model not found: {}",
                model_path.display()
            )));
        }
        let (session, _) = load_session_with_cpu_threads::<InferenceSession>(
            model_path,
            "mask_matting_light",
            cpu_intra_threads,
        )?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            session: Mutex::new(session),
        })
    }

    pub fn load_probe(model_path: &Path, provider: &str, threads: usize) -> Result<Self> {
        Ok(Self {
            model_path: model_path.to_path_buf(),
            session: Mutex::new(crate::runtime::load_mask_probe_session(
                model_path,
                "mask_matting_light",
                provider,
                threads,
            )?),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// Publish a probed session selected for production to the provider
    /// registry; returns the consumer it was published under.
    pub fn publish_provider(&self) -> Option<&'static str> {
        self.session.lock().ok().map(|mut session| {
            session.publish_to_registry();
            session.consumer()
        })
    }

    /// The provider this session initialized on ("CUDA" / "CPU" / ...).
    /// Callers surface it: a CPU fallback is allowed, never silent.
    pub fn execution_provider(&self) -> String {
        self.session
            .lock()
            .map(|session| session.provider().to_string())
            .unwrap_or_else(|_| "unknown".to_string())
    }

    /// Alpha-matte one RGB8 image (row-major, `width*height*3` bytes).
    /// Returns the soft alpha at the model's inference resolution.
    pub fn predict_alpha(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(3));
        if width == 0 || height == 0 || expected != Some(rgb.len()) {
            return Err(PhotoStyleError::Inference(format!(
                "MODNet input buffer mismatch: {} bytes for {width}x{height}",
                rgb.len()
            )));
        }
        let (target_w, target_h) = modnet_inference_size(width, height);

        let image = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(width, height, rgb)
            .expect("length validated above");
        let resized = image::imageops::resize(
            &image,
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        );
        let mut tensor = Array4::<f32>::zeros((1, 3, target_h as usize, target_w as usize));
        for (x, y, pixel) in resized.enumerate_pixels() {
            for c in 0..3 {
                tensor[[0, c, y as usize, x as usize]] = (pixel[c] as f32 / 255.0 - 0.5) / 0.5;
            }
        }

        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("MODNet session lock poisoned: {e}"))
        })?;
        let expected_len = target_w as usize * target_h as usize;
        let (output_len, weights) = session.run("MODNet matting inference", |ort_session| {
            let input = TensorRef::from_array_view(&tensor)?;
            let outputs = ort_session.run(ort::inputs!["input" => input])?;
            let (_, values) = outputs["output"].try_extract_tensor::<f32>()?;
            Ok((
                values.len(),
                (values.len() == expected_len)
                    .then(|| values.iter().map(|value| value.clamp(0.0, 1.0)).collect()),
            ))
        })?;
        let weights = weights.ok_or_else(|| {
            PhotoStyleError::Inference(format!("MODNet output size {output_len} != {expected_len}"))
        })?;
        Ok(ForegroundMap {
            width: target_w,
            height: target_h,
            weights,
        })
    }
}

/// Reference geometry: short side to 512, floor multiples of 32 with the
/// reference `int()` truncation of the scaled edge (`max(32, int(w*scale) //
/// 32 * 32)`) — a different rounding shifts the alpha against the frame. f64
/// like the reference: at exact boundaries (short side scaling to 512.0) f32
/// can land one whole block lower.
fn modnet_inference_size(width: u32, height: u32) -> (u32, u32) {
    let scale = MODNET_REFERENCE_SHORT_SIDE / f64::from(width.min(height).max(1));
    let floored = |edge: u32| ((f64::from(edge) * scale) as u32 / 32 * 32).max(32);
    (floored(width), floored(height))
}
