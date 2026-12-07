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

//! BiRefNet-lite FP16 — foreground/background segmentation for the semantic
//! mask producers.
//!
//! Model: `birefnet_lite_fp16.onnx` — the onnx-community/BiRefNet_lite-ONNX
//! export of ZhengPeng7/BiRefNet_lite (MIT license, upstream and conversion),
//! converted to FP16 weights with `onnxconverter_common.float16`
//! (`keep_io_types=True`, so I/O stays FP32). Weights are distributed via the
//! `RedLnx-deps/redlnx-runtime-deps` release assets, not this repository.
//!
//! I/O contract (verified on the file): input `input_image` FP32 NCHW
//! `[1,3,1024,1024]`, ImageNet-normalized, grey-letterboxed; output
//! `output_image` FP32 `[1,1,1024,1024]`, sigmoid-like foreground membership.
//! Pre/postprocessing follow the reference script validated on 31 RAF, except
//! that the mask is returned at the letterboxed content
//! resolution (aspect-true, long side <= 1024), not resized to the source:
//! `masks_semantic` resamples to the render size, so a resize here would only
//! lose information.

use crate::runtime::{InferenceSession, load_session_with_cpu_threads, physical_cpu_threads};
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const INPUT_SIZE: usize = 1024;
pub(crate) const LETTERBOX_GREY: u8 = 128;
pub(crate) const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
pub(crate) const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Soft foreground membership in `0..=1`, row-major, at the letterboxed
/// content resolution (same aspect as the input image, long side <= 1024).
/// Resolution-independent by contract: consumers resample to their render
/// size (`masks_semantic::semantic_weight_map`).
pub struct ForegroundMap {
    pub width: u32,
    pub height: u32,
    pub weights: Vec<f32>,
}

impl ForegroundMap {
    /// Bilinear resample to `width x height` — the contract's "consumers
    /// resample" seam, needed whenever two maps of different inference
    /// geometry must compose on one grid.
    pub fn resampled(&self, width: u32, height: u32) -> ForegroundMap {
        if width == self.width && height == self.height {
            return ForegroundMap {
                width,
                height,
                weights: self.weights.clone(),
            };
        }
        ForegroundMap {
            width,
            height,
            weights: crate::raster_map::resample_bilinear(
                &self.weights,
                self.width.max(1) as usize,
                self.height.max(1) as usize,
                width.max(1) as usize,
                height.max(1) as usize,
            ),
        }
    }
}

/// One validated, normalized BiRefNet input shared by coarse + matting passes.
/// Both models have the same input contract, so preparing it twice only burns
/// CPU and allocates another 12 MiB tensor without changing the result.
pub struct PreparedBirefnetInput {
    pub(crate) tensor: Array4<f32>,
    pub(crate) content: ContentRect,
}

/// One BiRefNet-lite ONNX session behind the crate's provider-preference
/// chain. `predict` is `&self` (session under a `Mutex`) — the producer is a
/// serialized GPU job, so a pool is not needed here.
pub struct BirefnetSegmenter {
    model_path: PathBuf,
    input_size: usize,
    session: Mutex<InferenceSession>,
}

impl BirefnetSegmenter {
    pub fn load(model_path: &Path) -> Result<Self> {
        Self::load_with_cpu_threads(model_path, physical_cpu_threads())
    }

    pub fn load_with_cpu_threads(model_path: &Path, cpu_intra_threads: usize) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "BiRefNet model not found: {}",
                model_path.display()
            )));
        }
        let (session, _) = load_session_with_cpu_threads::<InferenceSession>(
            model_path,
            "mask_birefnet",
            cpu_intra_threads,
        )?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            input_size: graph_input_size(&session)?,
            session: Mutex::new(session),
        })
    }

    pub fn load_probe(model_path: &Path, provider: &str, threads: usize) -> Result<Self> {
        let session = crate::runtime::load_mask_probe_session(
            model_path,
            "mask_birefnet",
            provider,
            threads,
        )?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            input_size: graph_input_size(&session)?,
            session: Mutex::new(session),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// The square side its graph takes: 1024, or 512 for the dynamic export.
    pub fn input_size(&self) -> usize {
        self.input_size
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

    /// Drop now a session that goes after each Run and that no pass still
    /// holds; one in a Run is left to the end of its Run.
    pub fn release_idle_session(&self) {
        if let Ok(mut session) = self.session.try_lock() {
            session.release_unheld();
        }
    }

    /// Segment the foreground of one RGB8 image (row-major, `width*height*3`
    /// bytes). Returns the soft weight map at the letterboxed content
    /// resolution.
    pub fn predict_foreground(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        let prepared = prepare_birefnet_input_sized(rgb, width, height, self.input_size)?;
        self.predict_prepared(&prepared)
    }

    pub fn predict_prepared(&self, prepared: &PreparedBirefnetInput) -> Result<ForegroundMap> {
        let side = prepared.content.side;
        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("BiRefNet session lock poisoned: {e}"))
        })?;
        let (output_len, map) =
            session.run_releasing_gpu_arena("BiRefNet inference", |ort_session, run_options| {
                let tensor_ref = TensorRef::from_array_view(&prepared.tensor)?;
                let outputs =
                    ort_session.run_with_options(ort::inputs![tensor_ref], run_options)?;
                let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
                Ok((
                    values.len(),
                    (values.len() == side * side).then(|| unpad_output(values, prepared.content)),
                ))
            })?;
        map.ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "BiRefNet output size {output_len} != {}",
                side * side
            ))
        })
    }
}

/// Letterbox geometry: where the aspect-preserving resize of the source
/// landed inside the 1024x1024 canvas (reference: `mask_to_padded_coords`).
#[derive(Clone, Copy)]
pub(crate) struct ContentRect {
    side: usize,
    pad_x: usize,
    pad_y: usize,
    width: usize,
    height: usize,
}

pub fn prepare_birefnet_input(
    rgb: &[u8],
    width: u32,
    height: u32,
) -> Result<PreparedBirefnetInput> {
    prepare_birefnet_input_sized(rgb, width, height, INPUT_SIZE)
}

/// The square side the graph declares on its input (1024 for the published
/// graphs, 2048 for BiRefNet HR); `INPUT_SIZE` when it is dynamic. Read from
/// the session's metadata: a Run would pass the device admission for nothing.
fn graph_input_size(session: &InferenceSession) -> Result<usize> {
    Ok(session
        .session()?
        .inputs()
        .first()
        .and_then(|input| input.dtype().tensor_shape())
        .and_then(|shape| shape.last().copied())
        .filter(|side| *side > 0)
        .map_or(INPUT_SIZE, |side| side as usize))
}

pub fn prepare_birefnet_input_sized(
    rgb: &[u8],
    width: u32,
    height: u32,
    side: usize,
) -> Result<PreparedBirefnetInput> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3));
    if width == 0 || height == 0 || expected != Some(rgb.len()) {
        return Err(PhotoStyleError::Inference(format!(
            "BiRefNet input buffer mismatch: {} bytes for {width}x{height}",
            rgb.len()
        )));
    }
    let (tensor, content) = preprocess(rgb, width, height, side);
    Ok(PreparedBirefnetInput { tensor, content })
}

/// RGB8 -> FP32 NCHW `[1,3,1024,1024]`: aspect-preserving bilinear resize,
/// grey letterbox pad, `x/255`, ImageNet mean/std — the exact reference
/// preprocessing (`preprocess_birefnet`), including its `int()` truncation of
/// the resized edge lengths.
pub(crate) fn preprocess(
    rgb: &[u8],
    width: u32,
    height: u32,
    side: usize,
) -> (Array4<f32>, ContentRect) {
    let scale = side as f32 / width.max(height) as f32;
    let content_w = ((width as f32 * scale) as usize).clamp(1, side);
    let content_h = ((height as f32 * scale) as usize).clamp(1, side);
    let pad_x = (side - content_w) / 2;
    let pad_y = (side - content_h) / 2;

    let image = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(width, height, rgb)
        .expect("length validated by caller");
    let resized = image::imageops::resize(
        &image,
        content_w as u32,
        content_h as u32,
        image::imageops::FilterType::Triangle,
    );

    let mut tensor = Array4::<f32>::zeros((1, 3, side, side));
    for c in 0..3 {
        let pad = (LETTERBOX_GREY as f32 / 255.0 - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
        tensor.slice_mut(ndarray::s![0, c, .., ..]).fill(pad);
    }
    for (x, y, pixel) in resized.enumerate_pixels() {
        let (tx, ty) = (pad_x + x as usize, pad_y + y as usize);
        for c in 0..3 {
            tensor[[0, c, ty, tx]] = (pixel[c] as f32 / 255.0 - IMAGENET_MEAN[c]) / IMAGENET_STD[c];
        }
    }
    (
        tensor,
        ContentRect {
            side,
            pad_x,
            pad_y,
            width: content_w,
            height: content_h,
        },
    )
}

/// Crop the model's 1024x1024 output back to the letterboxed content region
/// and clamp to `0..=1` (FP16 arithmetic can drift slightly outside).
pub(crate) fn unpad_output(values: &[f32], content: ContentRect) -> ForegroundMap {
    unpad_output_with(values, content, |value| value)
}

pub(crate) fn unpad_output_with(
    values: &[f32],
    content: ContentRect,
    transform: impl Fn(f32) -> f32,
) -> ForegroundMap {
    let mut weights = Vec::with_capacity(content.width * content.height);
    for y in 0..content.height {
        let row = (content.pad_y + y) * content.side + content.pad_x;
        weights.extend(
            values[row..row + content.width]
                .iter()
                .map(|&value| transform(value).clamp(0.0, 1.0)),
        );
    }
    ForegroundMap {
        width: content.width as u32,
        height: content.height as u32,
        weights,
    }
}

#[cfg(test)]
#[path = "birefnet_tests.rs"]
mod tests;
