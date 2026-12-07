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

//! RobustVideoMatting (MobileNetV3, FP32) — default model of the light
//! matting tier: human alpha matting at a fraction of BiRefNet's cost, for
//! machines whose `mask_matting` graph resolves on CPU. Trained on people
//! only: animals and objects get an empty alpha, so the light tier keeps the
//! coarse subject pass beside it.
//!
//! Model: `rvm_mobilenetv3_fp32.onnx`, the unmodified official release asset
//! (`github.com/PeterL1n/RobustVideoMatting` v1.0.0). License: GPL-3.0,
//! compatible with RedLnx's AGPL-3.0; attribution in the repo NOTICE. Weights
//! are distributed via `RedLnx-deps/redlnx-runtime-deps`, not this repository.
//!
//! I/O contract (verified on the file): input `src` FP32 NCHW `[B,3,H,W]` in
//! `0..=1` with H and W multiples of 16, four recurrent states `r1i..r4i`,
//! and `downsample_ratio` `[1]`; output `pha` FP32 `[B,1,H,W]` at the input
//! resolution. The recurrent states are zeroed: the documented single-image
//! use of a video model.
//!
//! Preprocessing: floor the frame to multiples of 16, bilinear, `x/255` with
//! no ImageNet statistics, `downsample_ratio = 0.25`. The alpha is returned
//! at the inference resolution; consumers resample (`ForegroundMap` docs).

use crate::birefnet::ForegroundMap;
use crate::runtime::{InferenceSession, load_session_with_cpu_threads, physical_cpu_threads};
use ndarray::{Array1, Array4};
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const RVM_DOWNSAMPLE_RATIO: f32 = 0.25;

/// One RVM ONNX session behind the crate's provider-preference chain.
/// Mirrors `MattingSegmenter`: `predict_alpha` is `&self` (session under a
/// `Mutex`), since the producer is a serialized job.
pub struct RvmMattingSegmenter {
    model_path: PathBuf,
    session: Mutex<InferenceSession>,
}

impl RvmMattingSegmenter {
    pub fn load(model_path: &Path) -> Result<Self> {
        Self::load_with_cpu_threads(model_path, physical_cpu_threads())
    }

    pub fn load_with_cpu_threads(model_path: &Path, cpu_intra_threads: usize) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "RVM matting model not found: {}",
                model_path.display()
            )));
        }
        // ORT's WebGPU provider either fails RVM (2048x1360 frames: "Shape
        // mismatch attempting to re-use buffer") or returns a wrong alpha
        // without an error (1360x2048: coverage 0.016 where the CPU draws
        // 0.173), measured on a Radeon 780M through RADV; the CPU takes 0.23 s.
        let webgpu_first = crate::runtime::requested_device() == "auto"
            && crate::runtime::preferred_provider_hint() == "Vulkan";
        let session = if webgpu_first {
            InferenceSession::cpu(
                crate::runtime::load_cpu_session_pinned(model_path, "mask_matting_light", 1)?.0,
                model_path,
                "mask_matting_light",
            )
        } else {
            load_session_with_cpu_threads::<InferenceSession>(
                model_path,
                "mask_matting_light",
                cpu_intra_threads,
            )?
            .0
        };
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

    /// Drop the session at the end of each Run, and load it again for the
    /// next ([`InferenceSession::release_after_each_run`]).
    pub fn release_after_each_run(&self) {
        self.session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .release_after_each_run();
    }

    /// Alpha-matte one RGB8 image (row-major, `width*height*3` bytes).
    /// Returns the soft alpha at the model's inference resolution.
    pub fn predict_alpha(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(3));
        if width == 0 || height == 0 || expected != Some(rgb.len()) {
            return Err(PhotoStyleError::Inference(format!(
                "RVM input buffer mismatch: {} bytes for {width}x{height}",
                rgb.len()
            )));
        }
        let (target_w, target_h) = rvm_inference_size(width, height)?;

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
                tensor[[0, c, y as usize, x as usize]] = pixel[c] as f32 / 255.0;
            }
        }
        let recurrent_state = Array4::<f32>::zeros((1, 1, 1, 1));
        let downsample_ratio = Array1::<f32>::from(vec![RVM_DOWNSAMPLE_RATIO]);

        let mut session = self
            .session
            .lock()
            .map_err(|e| PhotoStyleError::Inference(format!("RVM session lock poisoned: {e}")))?;
        let expected_len = target_w as usize * target_h as usize;
        let (output_len, weights) = session.run("RVM matting inference", |ort_session| {
            let src = TensorRef::from_array_view(&tensor)?;
            let r1 = TensorRef::from_array_view(&recurrent_state)?;
            let r2 = TensorRef::from_array_view(&recurrent_state)?;
            let r3 = TensorRef::from_array_view(&recurrent_state)?;
            let r4 = TensorRef::from_array_view(&recurrent_state)?;
            let ratio = TensorRef::from_array_view(&downsample_ratio)?;
            let outputs = ort_session.run(ort::inputs![
                "src" => src,
                "r1i" => r1,
                "r2i" => r2,
                "r3i" => r3,
                "r4i" => r4,
                "downsample_ratio" => ratio,
            ])?;
            let (_, values) = outputs["pha"].try_extract_tensor::<f32>()?;
            Ok((
                values.len(),
                (values.len() == expected_len)
                    .then(|| values.iter().map(|value| value.clamp(0.0, 1.0)).collect()),
            ))
        })?;
        let weights = weights.ok_or_else(|| {
            PhotoStyleError::Inference(format!("RVM output size {output_len} != {expected_len}"))
        })?;
        Ok(ForegroundMap {
            width: target_w,
            height: target_h,
            weights,
        })
    }
}

/// Reference geometry: floor to multiples of 16 (`(w // 16) * 16`), no upper
/// cap. A frame under 16 px on either side has no valid inference size.
fn rvm_inference_size(width: u32, height: u32) -> Result<(u32, u32)> {
    let target_w = (width / 16) * 16;
    let target_h = (height / 16) * 16;
    if target_w == 0 || target_h == 0 {
        return Err(PhotoStyleError::Inference(format!(
            "RVM input {width}x{height} is smaller than one 16px block"
        )));
    }
    Ok((target_w, target_h))
}
