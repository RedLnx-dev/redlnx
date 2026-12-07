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

//! EmbeddingGemma 2, text and image towers (the audio encoder is never
//! loaded). Unlike SigLIP the image tower is not standalone: the vision
//! encoder turns an image into soft tokens and the text model places them at
//! their placeholders, then returns the mean-pooled, L2-normalized embedding.
//!
//! Preprocessing and prompt layout follow Transformers.js 4.3.1
//! (`Gemma4ImageProcessor`, `EmbeddingGemma2Processor`), the reference
//! implementation of the onnx-community export these graphs come from.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use image::DynamicImage;
use ndarray::{Array2, Array3, ArrayView2};
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use tokenizers::Tokenizer;

use crate::runtime::{InferenceSession, load_session_with_preference};

/// Retrieval prefix the model was trained with for queries; images take none.
pub const QUERY_PREFIX: &str = "task: search result | query: ";

const PATCH_SIZE: u32 = 16;
const POOLING_KERNEL: u32 = 3;
const SOFT_TOKEN_DIM: usize = 512;
/// Queries are short; the model accepts 8192 tokens, the bound keeps a pasted
/// paragraph from allocating a long sequence.
const MAX_QUERY_TOKENS: usize = 512;

/// Weight precision of the ONNX export. FP16 is excluded on purpose: Google
/// documents NaN or silently degraded embeddings in half precision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GemmaPrecision {
    Fp32,
    /// `*_quantized`: 8-bit `MatMulNBits` weights, FP32 activations.
    Int8,
    /// `*_q4`: 4-bit `MatMulNBits` weights, FP32 activations.
    Int4,
}

impl GemmaPrecision {
    fn suffix(self) -> &'static str {
        match self {
            Self::Fp32 => "",
            Self::Int8 => "_quantized",
            Self::Int4 => "_q4",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fp32 => "fp32",
            Self::Int8 => "int8",
            Self::Int4 => "int4",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "fp32" => Some(Self::Fp32),
            "int8" => Some(Self::Int8),
            "int4" => Some(Self::Int4),
            _ => None,
        }
    }
}

/// Which graphs to load and the image token budget (70 to 1120; the model
/// default is 280).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GemmaVariant {
    pub precision: GemmaPrecision,
    pub image_tokens: u32,
}

impl Default for GemmaVariant {
    fn default() -> Self {
        Self {
            precision: GemmaPrecision::Fp32,
            image_tokens: 280,
        }
    }
}

pub(super) fn text_model_path(model_dir: &Path, precision: GemmaPrecision) -> PathBuf {
    model_dir
        .join("onnx")
        .join(format!("model{}.onnx", precision.suffix()))
}

fn vision_model_path(model_dir: &Path, precision: GemmaPrecision) -> PathBuf {
    model_dir
        .join("onnx")
        .join(format!("vision_encoder{}.onnx", precision.suffix()))
}

/// Whether `model_dir` holds an EmbeddingGemma 2 export (its `config.json`
/// names the architecture; the SigLIP config has no `model_type`).
pub(super) fn is_gemma_dir(model_dir: &Path) -> bool {
    std::fs::read_to_string(model_dir.join("config.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|config| config["model_type"] == "embedding_gemma2")
}

struct SpecialIds {
    bos: i64,
    eos: i64,
    pad: i64,
    image_begin: i64,
    image: i64,
    image_end: i64,
}

impl SpecialIds {
    fn read(tokenizer: &Tokenizer) -> Result<Self> {
        let id = |token: &str| {
            tokenizer
                .token_to_id(token)
                .map(i64::from)
                .ok_or_else(|| PhotoStyleError::Config(format!("Gemma tokenizer lacks {token}")))
        };
        Ok(Self {
            bos: id("<bos>")?,
            eos: id("<eos>")?,
            pad: id("<pad>")?,
            image_begin: id("<|image>")?,
            image: id("<|image|>")?,
            image_end: id("<image|>")?,
        })
    }
}

/// The text model: queries, and the second half of every image embedding.
pub(super) struct GemmaText {
    session: Mutex<InferenceSession>,
    ep: String,
    model_path: PathBuf,
    tokenizer: Tokenizer,
    ids: SpecialIds,
}

impl GemmaText {
    pub(super) fn load(
        model_dir: &Path,
        precision: GemmaPrecision,
        label: &'static str,
    ) -> Result<Self> {
        let model_path = text_model_path(model_dir, precision);
        let (session, ep) = load_session_with_preference::<InferenceSession>(&model_path, label)?;
        let mut tokenizer = Tokenizer::from_file(model_dir.join("tokenizer.json"))
            .map_err(|e| PhotoStyleError::Config(format!("Gemma tokenizer load failed: {e}")))?;
        tokenizer
            .with_padding(None)
            .with_truncation(None)
            .map_err(|e| {
                PhotoStyleError::Config(format!("Gemma tokenizer configuration failed: {e}"))
            })?;
        let ids = SpecialIds::read(&tokenizer)?;
        Ok(Self {
            session: Mutex::new(session),
            ep,
            model_path,
            tokenizer,
            ids,
        })
    }

    pub(super) fn session(&self) -> &Mutex<InferenceSession> {
        &self.session
    }

    /// Query text → embedding, with the retrieval prefix.
    pub(super) fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        let encoding = self
            .tokenizer
            .encode(format!("{QUERY_PREFIX}{}", text.trim()), true)
            .map_err(|e| PhotoStyleError::Inference(format!("gemma tokenize: {e}")))?;
        let mut ids: Vec<i64> = encoding.get_ids().iter().map(|&id| i64::from(id)).collect();
        if ids.len() > MAX_QUERY_TOKENS {
            ids.truncate(MAX_QUERY_TOKENS);
            ids[MAX_QUERY_TOKENS - 1] = self.ids.eos;
        }
        let mut rows = self.run(&[ids], &[], 0)?;
        Ok(rows.remove(0))
    }

    /// One row per image: `<bos><|image>` + its soft-token placeholders +
    /// `<image|><eos>`, the tokenization of the processor's `<|image|>` text.
    fn embed_images(&self, soft_tokens: &[usize], features: &[f32]) -> Result<Vec<Vec<f32>>> {
        let rows: Vec<Vec<i64>> = soft_tokens
            .iter()
            .map(|&count| {
                let mut row = Vec::with_capacity(count + 4);
                row.extend([self.ids.bos, self.ids.image_begin]);
                row.extend(std::iter::repeat_n(self.ids.image, count));
                row.extend([self.ids.image_end, self.ids.eos]);
                row
            })
            .collect();
        self.run(&rows, features, soft_tokens.iter().sum())
    }

    fn run(
        &self,
        rows: &[Vec<i64>],
        features: &[f32],
        image_tokens: usize,
    ) -> Result<Vec<Vec<f32>>> {
        let seq = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut input_ids = Array2::<i64>::from_elem((rows.len(), seq), self.ids.pad);
        let mut attention_mask = Array2::<i64>::zeros((rows.len(), seq));
        for (index, row) in rows.iter().enumerate() {
            for (position, &id) in row.iter().enumerate() {
                input_ids[[index, position]] = id;
                attention_mask[[index, position]] = 1;
            }
        }
        let image = ArrayView2::from_shape((image_tokens, SOFT_TOKEN_DIM), features)
            .map_err(|e| PhotoStyleError::Inference(format!("gemma image features: {e}")))?;
        let none = Array2::<f32>::zeros((0, SOFT_TOKEN_DIM));

        let mut session =
            super::lock_session(&self.session, &self.model_path, "gemma_text", &self.ep)?;
        let (shape, values) = session.run("gemma text run", |ort_session| {
            let outputs = ort_session.run(ort::inputs![
                "input_ids" => TensorRef::from_array_view(&input_ids)?,
                "attention_mask" => TensorRef::from_array_view(&attention_mask)?,
                "image_features" => TensorRef::from_array_view(image)?,
                "video_features" => TensorRef::from_array_view(&none)?,
                "audio_features" => TensorRef::from_array_view(&none)?,
            ])?;
            let (shape, values) = outputs["sentence_embedding"].try_extract_tensor::<f32>()?;
            Ok((format!("{shape:?}"), values.to_vec()))
        })?;
        if values.len() != rows.len() * super::GEMMA_EMBED_DIM {
            return Err(PhotoStyleError::Inference(format!(
                "gemma text produced {} values (shape {shape}) for {} rows",
                values.len(),
                rows.len()
            )));
        }
        values
            .chunks(super::GEMMA_EMBED_DIM)
            .map(|row| super::l2_normalize(row.to_vec(), "gemma_text"))
            .collect()
    }

    pub(super) fn ep(&self) -> String {
        crate::inference_session::pool_provider(std::iter::once(&self.session))
    }
}

/// Vision encoder plus the text model it feeds.
pub(super) struct GemmaVisual {
    vision: Mutex<InferenceSession>,
    vision_ep: String,
    vision_path: PathBuf,
    text: GemmaText,
    image_tokens: u32,
}

impl GemmaVisual {
    pub(super) fn load(model_dir: &Path, variant: GemmaVariant) -> Result<Self> {
        let vision_path = vision_model_path(model_dir, variant.precision);
        let (vision, vision_ep) =
            load_session_with_preference::<InferenceSession>(&vision_path, "gemma_vision")?;
        let text = GemmaText::load(model_dir, variant.precision, "gemma_image_text")?;
        tracing::info!(
            vision_ep = %vision_ep,
            text_ep = %text.ep,
            precision = variant.precision.label(),
            image_tokens = variant.image_tokens,
            "gemma image towers loaded"
        );
        Ok(Self {
            vision: Mutex::new(vision),
            vision_ep,
            vision_path,
            text,
            image_tokens: variant.image_tokens,
        })
    }

    pub(super) fn ep(&self) -> String {
        crate::inference_session::pool_provider([&self.vision, self.text.session()].into_iter())
    }

    pub(super) fn embed_images(&self, images: &[DynamicImage]) -> Result<Vec<Vec<f32>>> {
        let max_patches = (self.image_tokens * POOLING_KERNEL * POOLING_KERNEL) as usize;
        let patch_dim = (PATCH_SIZE * PATCH_SIZE * 3) as usize;
        let mut pixel_values = Array3::<f32>::zeros((images.len(), max_patches, patch_dim));
        let mut positions = Array3::<i64>::from_elem((images.len(), max_patches, 2), -1);
        let mut soft_tokens = Vec::with_capacity(images.len());
        for (index, image) in images.iter().enumerate() {
            soft_tokens.push(write_patches(
                image,
                max_patches as u32,
                &mut pixel_values,
                &mut positions,
                index,
            )?);
        }

        let mut session = super::lock_session(
            &self.vision,
            &self.vision_path,
            "gemma_vision",
            &self.vision_ep,
        )?;
        let (shape, features) = session.run("gemma vision run", |ort_session| {
            let outputs = ort_session.run(ort::inputs![
                "pixel_values" => TensorRef::from_array_view(&pixel_values)?,
                "pixel_position_ids" => TensorRef::from_array_view(&positions)?,
            ])?;
            let (shape, values) = outputs["image_features"].try_extract_tensor::<f32>()?;
            Ok((format!("{shape:?}"), values.to_vec()))
        })?;
        drop(session);
        let expected: usize = soft_tokens.iter().sum();
        if features.len() != expected * SOFT_TOKEN_DIM {
            return Err(PhotoStyleError::Inference(format!(
                "gemma vision produced {} values (shape {shape}), expected {expected} soft tokens",
                features.len()
            )));
        }
        self.text.embed_images(&soft_tokens, &features)
    }
}

/// Resize so the patch grid fits `max_patches` with sides in multiples of the
/// pooled patch, keeping the aspect ratio (`get_aspect_ratio_preserving_size`).
fn target_size(height: u32, width: u32, max_patches: u32) -> Result<(u32, u32)> {
    let target_px = f64::from(max_patches * PATCH_SIZE * PATCH_SIZE);
    let factor = (target_px / (f64::from(height) * f64::from(width))).sqrt();
    let side = f64::from(POOLING_KERNEL * PATCH_SIZE);
    let mut target_height = ((factor * f64::from(height)) / side).floor() as u32 * side as u32;
    let mut target_width = ((factor * f64::from(width)) / side).floor() as u32 * side as u32;
    if target_height == 0 && target_width == 0 {
        return Err(PhotoStyleError::Inference(format!(
            "gemma cannot resize a {width}x{height} image to an empty patch grid"
        )));
    }
    let max_side = max_patches / (POOLING_KERNEL * POOLING_KERNEL) * side as u32;
    if target_height == 0 {
        target_height = side as u32;
        target_width = ((width / height) * side as u32).min(max_side);
    } else if target_width == 0 {
        target_width = side as u32;
        target_height = ((height / width) * side as u32).min(max_side);
    }
    Ok((target_height, target_width))
}

/// Bicubic resize, rescale to [0, 1], then patches in (row, col, dy, dx, c)
/// order with their `[col, row]` positions; padding keeps zero pixels and
/// position -1. Returns the image's soft-token count.
fn write_patches(
    image: &DynamicImage,
    max_patches: u32,
    pixel_values: &mut Array3<f32>,
    positions: &mut Array3<i64>,
    index: usize,
) -> Result<usize> {
    let (height, width) = target_size(image.height(), image.width(), max_patches)?;
    let rgb = if (height, width) == (image.height(), image.width()) {
        image.to_rgb8()
    } else {
        image
            .resize_exact(width, height, image::imageops::FilterType::CatmullRom)
            .to_rgb8()
    };
    let patches_h = height / PATCH_SIZE;
    let patches_w = width / PATCH_SIZE;
    let mut patch = 0usize;
    for row in 0..patches_h {
        for col in 0..patches_w {
            let mut offset = 0usize;
            for dy in 0..PATCH_SIZE {
                for dx in 0..PATCH_SIZE {
                    let pixel = rgb.get_pixel(col * PATCH_SIZE + dx, row * PATCH_SIZE + dy);
                    for channel in 0..3 {
                        pixel_values[[index, patch, offset]] = f32::from(pixel[channel]) / 255.0;
                        offset += 1;
                    }
                }
            }
            positions[[index, patch, 0]] = i64::from(col);
            positions[[index, patch, 1]] = i64::from(row);
            patch += 1;
        }
    }
    Ok(patch / (POOLING_KERNEL * POOLING_KERNEL) as usize)
}
