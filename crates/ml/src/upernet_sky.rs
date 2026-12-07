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

//! UperNet-ConvNeXt-Large sky segmentation — the Sky producer of the
//! semantic mask family.
//!
//! Model: `upernet_convnext_large_sky_768_fp16.onnx` — the HF transformers
//! port `openmmlab/upernet-convnext-large` (MIT license, ADE20K, sky = class
//! index 2) wrapped so the graph itself returns the softmax sky-probability
//! plane, then converted to FP16 weights with `onnxconverter_common.float16`
//! (`keep_io_types=True`, measured max prob drift 0.005 vs FP32). Weights
//! are distributed via the
//! `RedLnx-deps/redlnx-runtime-deps` release assets, not this repository.
//!
//! I/O contract (verified on the file): input `pixel_values` FP32 NCHW
//! `[1,3,768,768]`, ImageNet-normalized, grey-letterboxed top-left; output
//! `sky_prob` FP32 `[1,768,768]`, sky membership 0..=1 at input resolution.
//! `upernet_convnext_large_landscape_768_v2_fp16.onnx` (`models/upernet_landscape.py`)
//! is the same graph plus `regions` FP32 `[1,7,768,768]`: per landscape
//! region, the summed softmax of its ADE20K classes, in `LandscapeRegion::ALL`
//! order; its `sky_prob` is bit-identical.
//! Measured on 15 RAW (CUDA, RTX 4070): ~88 ms warm, 0.0-0.2% coverage on
//! no-sky scenes, ahead of DeepLabV3+ ADE20K on every failure case (sea
//! haze, dark beams, night sky, starfields).
//!
//! The mask is returned at the letterboxed content resolution (aspect-true,
//! long side <= 768), the BiRefNet producer contract: the raster-store
//! consumer (`masks_semantic`) resamples bilinearly to the render size.

use crate::runtime::{InferenceSession, load_session_with_preference};
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{LandscapeRegion, PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The published graphs' input side; a graph exported at another fixed
/// square side declares it in its input shape.
const INPUT_SIZE: usize = 768;
const LETTERBOX_GREY: u8 = 128;
const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Soft sky membership in `0..=1`, row-major, at the letterboxed content
/// resolution (same aspect as the input image, long side <= 768).
pub struct SkyMap {
    pub width: u32,
    pub height: u32,
    pub weights: Vec<f32>,
}

/// One UperNet sky ONNX session behind the crate's provider-preference
/// chain. `predict_sky` is `&self` (session under a `Mutex`) — the producer
/// is a serialized GPU job, so a pool is not needed here.
pub struct UpernetSkySegmenter {
    model_path: PathBuf,
    execution_provider: String,
    input_size: usize,
    session: Mutex<InferenceSession>,
}

impl UpernetSkySegmenter {
    pub fn load(model_path: &Path) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "UperNet sky model not found: {}",
                model_path.display()
            )));
        }
        let (session, execution_provider) =
            load_session_with_preference::<InferenceSession>(model_path, "mask_sky")?;
        Self::with_session(model_path, session, execution_provider)
    }

    /// The model on `provider` alone: "CPU" where this machine's GPU already
    /// failed it.
    pub fn load_pinned(model_path: &Path, provider: &str) -> Result<Self> {
        let mut session = crate::runtime::load_mask_probe_session(
            model_path,
            "mask_sky",
            provider,
            crate::runtime::physical_cpu_threads(),
        )?;
        session.publish_to_registry();
        Self::with_session(model_path, session, provider.to_string())
    }

    fn with_session(
        model_path: &Path,
        session: InferenceSession,
        execution_provider: String,
    ) -> Result<Self> {
        // From the metadata: a Run would pass the device admission for nothing.
        let input_size = session
            .session()?
            .inputs()
            .first()
            .and_then(|input| input.dtype().tensor_shape())
            .and_then(|shape| shape.last().copied())
            .filter(|side| *side > 0)
            .map_or(INPUT_SIZE, |side| side as usize);
        Ok(Self {
            model_path: model_path.to_path_buf(),
            execution_provider,
            input_size,
            session: Mutex::new(session),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// The provider this session initialized on ("CUDA" / "CPU" / ...).
    /// Callers surface it: a CPU fallback is allowed, never silent.
    pub fn execution_provider(&self) -> String {
        self.session
            .lock()
            .map(|session| session.provider().to_string())
            .unwrap_or_else(|_| self.execution_provider.clone())
    }

    /// Drop the session at the end of each Run, and load it again for the
    /// next ([`InferenceSession::release_after_each_run`]).
    pub fn release_after_each_run(&self) {
        self.session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .release_after_each_run();
    }

    /// Drop now a session that goes after each Run and that no pass still
    /// holds; one in a Run is left to the end of its Run.
    pub fn release_idle_session(&self) {
        if let Ok(mut session) = self.session.try_lock() {
            session.release_unheld();
        }
    }

    /// Segment the sky of one RGB8 image (row-major, `width*height*3`
    /// bytes). Returns the soft weight map at the letterboxed content
    /// resolution.
    pub fn predict_sky(&self, rgb: &[u8], width: u32, height: u32) -> Result<SkyMap> {
        self.predict_landscape(rgb, width, height)
            .map(|mut maps| maps.swap_remove(0).1)
    }

    /// The sky first, then the other landscape planes when the model carries
    /// the `regions` output (the sky-only model does not).
    pub fn predict_landscape(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<(LandscapeRegion, SkyMap)>> {
        if width == 0 || height == 0 || rgb.len() != (width as usize) * (height as usize) * 3 {
            return Err(PhotoStyleError::Inference(format!(
                "UperNet sky input buffer mismatch: {} bytes for {width}x{height}",
                rgb.len()
            )));
        }
        let size = self.input_size;
        let (tensor, content) = preprocess(rgb, width, height, size);
        let plane = size * size;

        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("UperNet sky session lock poisoned: {e}"))
        })?;
        let (output_len, maps) = session.run("UperNet sky inference", |ort_session| {
            let tensor_ref = TensorRef::from_array_view(&tensor)?;
            let outputs = ort_session.run(ort::inputs![tensor_ref])?;
            let (_, sky) = outputs[0].try_extract_tensor::<f32>()?;
            if sky.len() != plane {
                return Ok((sky.len(), None));
            }
            let mut maps = vec![(LandscapeRegion::Sky, unpad_output(sky, content, size))];
            if let Some(regions) = outputs.get("regions") {
                let (_, values) = regions.try_extract_tensor::<f32>()?;
                if values.len() != plane * LandscapeRegion::ALL.len() {
                    return Ok((values.len(), None));
                }
                // Plane 0 repeats the sky already read from `sky_prob`.
                for (index, region) in LandscapeRegion::ALL.into_iter().enumerate().skip(1) {
                    let values = &values[index * plane..(index + 1) * plane];
                    maps.push((region, unpad_output(values, content, size)));
                }
            }
            Ok((plane, Some(maps)))
        })?;
        maps.ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "UperNet output size {output_len} does not match its {size}x{size} planes"
            ))
        })
    }
}

/// Where the aspect-preserving resize of the source landed inside the
/// 768x768 canvas. The pad is bottom/right only (top-left anchor), the
/// geometry the model was validated with.
#[derive(Clone, Copy)]
struct ContentRect {
    width: usize,
    height: usize,
}

/// RGB8 -> FP32 NCHW `[1,3,768,768]`: aspect-preserving bilinear resize
/// anchored top-left, grey pad, `x/255`, ImageNet mean/std, including the
/// validated reference's `int()` truncation of the resized edges.
fn preprocess(rgb: &[u8], width: u32, height: u32, size: usize) -> (Array4<f32>, ContentRect) {
    let scale = size as f32 / width.max(height) as f32;
    let content_w = ((width as f32 * scale) as usize).clamp(1, size);
    let content_h = ((height as f32 * scale) as usize).clamp(1, size);

    let image = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(width, height, rgb)
        .expect("length validated by caller");
    let resized = image::imageops::resize(
        &image,
        content_w as u32,
        content_h as u32,
        image::imageops::FilterType::Triangle,
    );

    let mut tensor = Array4::<f32>::zeros((1, 3, size, size));
    for c in 0..3 {
        let pad = (LETTERBOX_GREY as f32 / 255.0 - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
        tensor.slice_mut(ndarray::s![0, c, .., ..]).fill(pad);
    }
    for (x, y, pixel) in resized.enumerate_pixels() {
        let (tx, ty) = (x as usize, y as usize);
        for c in 0..3 {
            tensor[[0, c, ty, tx]] = (pixel[c] as f32 / 255.0 - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
        }
    }
    (
        tensor,
        ContentRect {
            width: content_w,
            height: content_h,
        },
    )
}

/// Crop the model's 768x768 output back to the top-left content region and
/// clamp to `0..=1` (FP16 arithmetic can drift slightly outside).
fn unpad_output(values: &[f32], content: ContentRect, size: usize) -> SkyMap {
    let mut weights = Vec::with_capacity(content.width * content.height);
    for y in 0..content.height {
        let row = y * size;
        weights.extend(
            values[row..row + content.width]
                .iter()
                .map(|w| w.clamp(0.0, 1.0)),
        );
    }
    SkyMap {
        width: content.width as u32,
        height: content.height as u32,
        weights,
    }
}

#[cfg(test)]
#[path = "upernet_sky_tests.rs"]
mod tests;
