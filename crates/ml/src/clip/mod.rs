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

//! SigLIP visual and textual ONNX towers, emitting L2-normalized embeddings
//! for cosine retrieval. Text-only consumers load no visual session.
//! [`ClipVisual`] and [`ClipTextual`] also serve EmbeddingGemma 2 when the
//! model directory holds it (`gemma.rs`).
//!
//! Everything model-specific is read from the upstream repo files at load
//! time: `config.json` (embed_dim, context_length, image_size),
//! `visual/preprocess_cfg.json` (mean/std/size),
//! `textual/tokenizer.json` (mT5). Sessions load through the provider-aware
//! fallback chain (`load_session_with_preference`); a poisoned session is
//! rebuilt only on its original resolved provider.

mod gemma;
mod hub;
mod roaming;

pub use gemma::{GemmaPrecision, GemmaVariant};
pub use hub::{
    ALLOWED_DOWNLOAD_HOSTS, DEFAULT_CLIP_MODEL, DEFAULT_CLIP_REVISION, EMBEDDING_GEMMA_MODEL,
    SIGLIP2_TENSORRT_RTX_GRAPHS, clip_cache_dir, ensure_model_cached, ensure_model_cached_offline,
    ensure_text_model_cached, ensure_text_model_cached_offline, model_embed_dim, model_installed,
    search_model, text_model_present, validate_download_url,
};

/// A SigLIP tower's graph: TensorRT-RTX's fp16 one where its engine is
/// compiled, else the export.
fn tower_graph(model_dir: &Path, tower: &str) -> PathBuf {
    SIGLIP2_TENSORRT_RTX_GRAPHS
        .iter()
        .filter(|(name, ..)| *name == tower)
        .map(|(_, file, _)| model_dir.join(tower).join(file))
        .find(|graph| crate::tensorrt_rtx::serves(graph))
        .unwrap_or_else(|| model_dir.join(tower).join("model.onnx"))
}

/// EmbeddingGemma 2 output width (its Matryoshka head is not truncated).
const GEMMA_EMBED_DIM: usize = 768;

use crate::model_cache::{CachedModel, ModelLoadCache, ModelLoadStatus};
use crate::runtime::{InferenceSession, load_session_with_preference};
use image::DynamicImage;
use ndarray::{Array2, Array4};
use ort::value::TensorRef;
use redlnx_common::resource_budget::{Part, ram};
use redlnx_common::{PhotoStyleError, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokenizers::Tokenizer;

#[derive(Debug, Deserialize)]
struct ClipConfig {
    embed_dim: usize,
    vision_cfg: VisionConfig,
    text_cfg: TextConfig,
}

#[derive(Debug, Deserialize)]
struct VisionConfig {
    image_size: u32,
}

#[derive(Debug, Deserialize)]
struct TextConfig {
    context_length: usize,
}

#[derive(Debug, Deserialize)]
struct PreprocessConfig {
    mean: [f32; 3],
    std: [f32; 3],
}

pub struct ClipEngine {
    visual: Mutex<InferenceSession>,
    textual: SiglipTextual,
    visual_ep: String,
    visual_graph: PathBuf,
    mean: [f32; 3],
    std: [f32; 3],
    image_size: u32,
    embed_dim: usize,
}

/// Text tower for search queries and vocabulary prompts: SigLIP (same
/// tokenizer, provider policy, and normalization as [`ClipEngine::embed_text`])
/// or EmbeddingGemma 2, by the model directory it is loaded from.
pub struct ClipTextual {
    backend: TextBackend,
}

enum TextBackend {
    Siglip(SiglipTextual),
    Gemma(gemma::GemmaText),
}

struct SiglipTextual {
    session: Mutex<InferenceSession>,
    ep: String,
    graph: PathBuf,
    tokenizer: Tokenizer,
    context_length: usize,
    embed_dim: usize,
    pad_id: i64,
    text_ids_i32: bool,
}

/// Conservative cold text-session peak from the pinned ONNX file size. The
/// 3x factor covers the observed Linux Vulkan load and compilation high-water
/// mark, including temporary allocations; the budget tracks already-resident
/// models separately through its OS sample.
pub fn estimated_text_load_bytes(model_dir: &Path) -> Result<u64> {
    let path = if gemma::is_gemma_dir(model_dir) {
        gemma::text_model_path(model_dir, GemmaVariant::default().precision)
    } else {
        model_dir.join("textual").join("model.onnx")
    };
    let inspect = |path: &Path| {
        std::fs::metadata(path)
            .map(|meta| meta.len())
            .map_err(|error| {
                PhotoStyleError::Config(format!("inspect {}: {error}", path.display()))
            })
    };
    // An export with external weights keeps them beside the graph.
    let external = path.with_extension("onnx_data");
    let model_bytes = inspect(&path)?
        + if external.is_file() {
            inspect(&external)?
        } else {
            0
        };
    if model_bytes == 0 {
        return Err(PhotoStyleError::Config(format!(
            "CLIP text model is empty: {}",
            path.display()
        )));
    }
    Ok(model_bytes.saturating_mul(3))
}

impl ClipEngine {
    /// Load both towers from a cache directory produced by
    /// [`ensure_model_cached`]. The ORT environment must already be
    /// initialized (`initialize_onnxruntime`).
    pub fn load(model_dir: &Path) -> Result<Self> {
        let config: ClipConfig = read_json(&model_dir.join("config.json"))?;
        let preprocess: PreprocessConfig =
            read_json(&model_dir.join("visual").join("preprocess_cfg.json"))?;

        let visual_graph = tower_graph(model_dir, "visual");
        let (visual, visual_ep) =
            load_session_with_preference::<InferenceSession>(&visual_graph, "clip_visual")?;
        let textual = SiglipTextual::load_with_config(model_dir, &config)?;
        tracing::info!(
            visual_ep = %visual_ep,
            textual_ep = %textual.ep,
            "clip two-tower engine loaded"
        );

        Ok(Self {
            visual: Mutex::new(visual),
            textual,
            visual_ep,
            visual_graph,
            mean: preprocess.mean,
            std: preprocess.std,
            image_size: config.vision_cfg.image_size,
            embed_dim: config.embed_dim,
        })
    }

    /// The execution provider serving each tower ("CUDA", "CPU", …).
    /// The two towers resolve the fallback chain independently, so one arm can
    /// land on the CPU while the other does not.
    pub fn visual_ep(&self) -> String {
        crate::inference_session::pool_provider(std::iter::once(&self.visual))
    }

    pub fn textual_ep(&self) -> String {
        self.textual.ep()
    }

    pub fn embed_dim(&self) -> usize {
        self.embed_dim
    }

    /// Image → L2-normalized embedding. Preprocessing per upstream
    /// `preprocess_cfg.json`: squash-resize to `image_size`, RGB,
    /// `(x/255 - mean) / std`, NCHW.
    pub fn embed_image(&self, img: &DynamicImage) -> Result<Vec<f32>> {
        let size = self.image_size as usize;
        let mut tensor = Array4::<f32>::zeros((1, 3, size, size));
        write_preprocessed(&mut tensor, 0, img, self.image_size, self.mean, self.std);

        let mut session = lock_session(
            &self.visual,
            &self.visual_graph,
            "clip_visual",
            &self.visual_ep,
        )?;
        let (shape, raw) = session.run("clip_visual run", |ort_session| {
            let tensor_ref = TensorRef::from_array_view(&tensor)?;
            let outputs = ort_session.run(ort::inputs![tensor_ref])?;
            let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
            Ok((format!("{shape:?}"), values.to_vec()))
        })?;
        self.extract_embedding(raw, &shape, "clip_visual")
    }

    /// Text → L2-normalized embedding. open_clip-style canonicalization
    /// (`tokenizer_kwargs: clean=canonicalize`): strip ASCII punctuation,
    /// lowercase, collapse whitespace; then mT5 encode (appends `</s>`),
    /// truncate/pad to `context_length` with the `</s>` pad token.
    pub fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        self.textual.embed_text(text)
    }

    fn extract_embedding(&self, raw: Vec<f32>, shape: &str, label: &str) -> Result<Vec<f32>> {
        extract_embedding(raw, shape, label, self.embed_dim)
    }
}

impl ClipTextual {
    /// Load only the text tower from an installed model directory (SigLIP, or
    /// EmbeddingGemma 2 at its product precision). The ORT environment must
    /// already be initialized.
    pub fn load(model_dir: &Path) -> Result<Self> {
        if gemma::is_gemma_dir(model_dir) {
            return Self::load_gemma(model_dir, GemmaVariant::default().precision);
        }
        let config: ClipConfig = read_json(&model_dir.join("config.json"))?;
        SiglipTextual::load_with_config(model_dir, &config).map(|textual| Self {
            backend: TextBackend::Siglip(textual),
        })
    }

    /// Load the EmbeddingGemma 2 text model at `precision`.
    pub fn load_gemma(model_dir: &Path, precision: GemmaPrecision) -> Result<Self> {
        let forecast = estimated_text_load_bytes(model_dir)?;
        let _load_memory = ram(Part::Onnx).acquire(forecast, || false);
        let text = gemma::GemmaText::load(model_dir, precision, "gemma_text")?;
        tracing::info!(textual_ep = %text.ep(), precision = precision.label(), "gemma text tower loaded");
        Ok(Self {
            backend: TextBackend::Gemma(text),
        })
    }

    pub fn ep(&self) -> String {
        match &self.backend {
            TextBackend::Siglip(textual) => textual.ep(),
            TextBackend::Gemma(textual) => textual.ep(),
        }
    }

    pub fn embed_dim(&self) -> usize {
        match &self.backend {
            TextBackend::Siglip(textual) => textual.embed_dim,
            TextBackend::Gemma(_) => GEMMA_EMBED_DIM,
        }
    }

    /// Query or prompt text → L2-normalized embedding. Gemma prepends its
    /// retrieval prefix (`task: search result | query: `).
    pub fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        match &self.backend {
            TextBackend::Siglip(textual) => textual.embed_text(text),
            TextBackend::Gemma(textual) => textual.embed_query(text),
        }
    }
}

impl SiglipTextual {
    fn load_with_config(model_dir: &Path, config: &ClipConfig) -> Result<Self> {
        let forecast = estimated_text_load_bytes(model_dir)?;
        let _load_memory = ram(Part::Onnx).acquire(forecast, || false);
        let graph = tower_graph(model_dir, "textual");
        let (session, ep) =
            load_session_with_preference::<InferenceSession>(&graph, "clip_textual")?;
        // The immich export takes int32 token ids; read the dtype from the
        // model instead of assuming.
        let text_ids_i32 = session
            .session()?
            .inputs()
            .first()
            .and_then(|input| input.dtype().tensor_type())
            .map(|ty| ty == ort::value::TensorElementType::Int32)
            .unwrap_or(false);
        let tokenizer = Tokenizer::from_file(model_dir.join("textual").join("tokenizer.json"))
            .map_err(|e| PhotoStyleError::Config(format!("CLIP tokenizer load failed: {e}")))?;
        // The pad token is the export's `tokenizer_config.json` one (SigLIP
        // 2's Gemma tokenizer pads with `<pad>`); an mT5 export without that
        // file pads with "</s>" (mT5 reuses eos as pad), matching open_clip's
        // HFTokenizer padding.
        let pad_token = read_json::<serde_json::Value>(
            &model_dir.join("textual").join("tokenizer_config.json"),
        )
        .ok()
        .and_then(|config| {
            let token = &config["pad_token"];
            token
                .as_str()
                .or_else(|| token["content"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "</s>".to_string());
        let pad_id = tokenizer.token_to_id(&pad_token).ok_or_else(|| {
            PhotoStyleError::Config(format!("CLIP tokenizer lacks pad token {pad_token}"))
        })? as i64;
        tracing::info!(textual_ep = %ep, "clip text tower loaded");
        Ok(Self {
            session: Mutex::new(session),
            ep,
            graph,
            tokenizer,
            context_length: config.text_cfg.context_length,
            embed_dim: config.embed_dim,
            pad_id,
            text_ids_i32,
        })
    }

    fn ep(&self) -> String {
        crate::inference_session::pool_provider(std::iter::once(&self.session))
    }

    /// Text preprocessing and inference shared with the full two-tower engine.
    fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        let cleaned = canonicalize_text(text);
        let encoding = self
            .tokenizer
            .encode(cleaned, true)
            .map_err(|e| PhotoStyleError::Inference(format!("clip tokenize: {e}")))?;
        let mut ids: Vec<i64> = encoding.get_ids().iter().map(|&id| id as i64).collect();
        if ids.len() > self.context_length {
            ids.truncate(self.context_length);
            ids[self.context_length - 1] = self.pad_id;
        }
        ids.resize(self.context_length, self.pad_id);

        let mut session = lock_session(&self.session, &self.graph, "clip_textual", &self.ep)?;
        let outputs = if self.text_ids_i32 {
            let ids: Vec<i32> = ids.iter().map(|&id| id as i32).collect();
            let tensor = Array2::<i32>::from_shape_vec((1, self.context_length), ids)
                .map_err(|e| PhotoStyleError::Inference(format!("clip text tensor: {e}")))?;
            session.run("clip_textual run", |ort_session| {
                let tensor_ref = TensorRef::from_array_view(&tensor)?;
                let outputs = ort_session.run(ort::inputs![tensor_ref])?;
                let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
                Ok((format!("{shape:?}"), values.to_vec()))
            })?
        } else {
            let tensor = Array2::<i64>::from_shape_vec((1, self.context_length), ids)
                .map_err(|e| PhotoStyleError::Inference(format!("clip text tensor: {e}")))?;
            session.run("clip_textual run", |ort_session| {
                let tensor_ref = TensorRef::from_array_view(&tensor)?;
                let outputs = ort_session.run(ort::inputs![tensor_ref])?;
                let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
                Ok((format!("{shape:?}"), values.to_vec()))
            })?
        };
        extract_embedding(outputs.1, &outputs.0, "clip_textual", self.embed_dim)
    }
}

fn extract_embedding(
    raw: Vec<f32>,
    shape: &str,
    label: &str,
    embed_dim: usize,
) -> Result<Vec<f32>> {
    if raw.len() != embed_dim {
        return Err(PhotoStyleError::Inference(format!(
            "{label} produced {} values (shape {shape}), expected embed_dim {}",
            raw.len(),
            embed_dim
        )));
    }
    l2_normalize(raw, label)
}

/// Visual tower alone, on the provider fallback chain the scene models use.
/// Built for the ingest pass: no textual tower, no tokenizer, batch-aware.
/// EmbeddingGemma 2 also loads its text model, which its image embedding
/// needs.
pub struct ClipVisual {
    backend: VisualBackend,
}

enum VisualBackend {
    Siglip(Box<SiglipVisual>),
    Gemma(Box<gemma::GemmaVisual>),
}

static CLIP_VISUAL_CACHE: OnceLock<ModelLoadCache<ClipVisual>> = OnceLock::new();

impl ClipVisual {
    /// Load the visual tower from a cache directory produced by
    /// [`ensure_model_cached`], via the provider fallback chain. The ORT
    /// environment must already be initialized (`initialize_onnxruntime`).
    pub fn load_accelerated(model_dir: &Path) -> Result<Self> {
        if gemma::is_gemma_dir(model_dir) {
            return Self::load_gemma(model_dir, GemmaVariant::default());
        }
        SiglipVisual::load_accelerated(model_dir).map(|visual| Self {
            backend: VisualBackend::Siglip(Box::new(visual)),
        })
    }

    /// Load the EmbeddingGemma 2 image path (vision encoder and text model)
    /// at `variant`'s precision and image token budget.
    pub fn load_gemma(model_dir: &Path, variant: GemmaVariant) -> Result<Self> {
        gemma::GemmaVisual::load(model_dir, variant).map(|visual| Self {
            backend: VisualBackend::Gemma(Box::new(visual)),
        })
    }

    /// Cached load of the visual tower from the pinned model cache, for
    /// interactive one-image callers: the load takes seconds, a pass
    /// milliseconds.
    pub fn load_accelerated_cached() -> std::result::Result<CachedModel<Self>, String> {
        CLIP_VISUAL_CACHE
            .get_or_init(ModelLoadCache::new)
            .get_or_load(|| {
                Self::load_accelerated(&hub::clip_cache_dir(hub::DEFAULT_CLIP_MODEL))
                    .map_err(|error| error.to_string())
            })
    }

    /// Residency of the cached visual tower without loading it.
    pub fn cached_status() -> ModelLoadStatus {
        CLIP_VISUAL_CACHE
            .get()
            .map_or(ModelLoadStatus::NotStarted, ModelLoadCache::status)
    }

    /// The execution provider serving this tower ("CUDA", "CPU", …).
    pub fn ep(&self) -> String {
        match &self.backend {
            VisualBackend::Siglip(visual) => visual.ep(),
            VisualBackend::Gemma(visual) => visual.ep(),
        }
    }

    /// Whether the ingest may batch this tower — for SigLIP, whether the
    /// batch axis is dynamic, read from the ONNX input shape at load. Gemma
    /// takes one image at a time: its FP32 attention is unfused on CUDA, so
    /// every image in a batch adds a full patches² matrix per layer (batch 8
    /// at 280 tokens filled 12 GB on an RTX 4070, batch 1 peaks at 3.5 GB).
    pub fn dynamic_batch(&self) -> bool {
        match &self.backend {
            VisualBackend::Siglip(visual) => visual.dynamic_batch,
            VisualBackend::Gemma(_) => false,
        }
    }

    pub fn embed_dim(&self) -> usize {
        match &self.backend {
            VisualBackend::Siglip(visual) => visual.embed_dim,
            VisualBackend::Gemma(_) => GEMMA_EMBED_DIM,
        }
    }

    /// Long side worth decoding for this tower. A source close to the input
    /// size shifts the embedding: SigLIP 2 at 384 px fed a 518 px decode kept
    /// 5.7 of its 10 top results, a 1024 px decode 8.7 (measured on 4571
    /// photos); SigLIP at 256 px holds at 512, and Gemma's 280-token grid needs
    /// 960 px on a 3:2 frame. A larger source only adds resampling to the
    /// serial embed call.
    pub fn input_max_dim(&self) -> u32 {
        match &self.backend {
            VisualBackend::Siglip(visual) if visual.image_size <= 256 => 512,
            _ => 1024,
        }
    }

    /// Images → L2-normalized embeddings, same order.
    pub fn embed_images(&self, images: &[DynamicImage]) -> Result<Vec<Vec<f32>>> {
        if images.is_empty() {
            return Ok(Vec::new());
        }
        match &self.backend {
            VisualBackend::Siglip(visual) => visual.embed_images(images),
            VisualBackend::Gemma(visual) => visual.embed_images(images),
        }
    }
}

struct SiglipVisual {
    session: Mutex<InferenceSession>,
    ep: String,
    graph: PathBuf,
    mean: [f32; 3],
    std: [f32; 3],
    image_size: u32,
    embed_dim: usize,
    dynamic_batch: bool,
}

impl SiglipVisual {
    fn load_accelerated(model_dir: &Path) -> Result<Self> {
        let config: ClipConfig = read_json(&model_dir.join("config.json"))?;
        let preprocess: PreprocessConfig =
            read_json(&model_dir.join("visual").join("preprocess_cfg.json"))?;
        let graph = tower_graph(model_dir, "visual");
        let (session, ep) =
            load_session_with_preference::<InferenceSession>(&graph, "clip_visual_ingest")?;
        // Dynamic dims come back as -1.
        let dynamic_batch = session
            .session()?
            .inputs()
            .first()
            .and_then(|input| input.dtype().tensor_shape())
            .map(|shape| shape.first().is_some_and(|&dim| dim < 0))
            .unwrap_or(false);
        tracing::info!(
            ep = %ep,
            dynamic_batch,
            "clip visual tower loaded for ingest"
        );
        Ok(Self {
            session: Mutex::new(session),
            ep,
            graph,
            mean: preprocess.mean,
            std: preprocess.std,
            image_size: config.vision_cfg.image_size,
            embed_dim: config.embed_dim,
            dynamic_batch,
        })
    }

    fn ep(&self) -> String {
        self.session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .provider()
            .to_string()
    }

    /// Runs one batched inference when the batch axis is dynamic, otherwise
    /// a batch-1 loop.
    fn embed_images(&self, images: &[DynamicImage]) -> Result<Vec<Vec<f32>>> {
        if !self.dynamic_batch && images.len() > 1 {
            return images
                .iter()
                .map(|img| {
                    self.embed_images(std::slice::from_ref(img))
                        .map(|mut v| v.remove(0))
                })
                .collect();
        }

        let size = self.image_size as usize;
        let mut tensor = Array4::<f32>::zeros((images.len(), 3, size, size));
        for (index, img) in images.iter().enumerate() {
            write_preprocessed(
                &mut tensor,
                index,
                img,
                self.image_size,
                self.mean,
                self.std,
            );
        }

        let mut session = lock_session(&self.session, &self.graph, "clip_visual_ingest", &self.ep)?;
        let (shape, values) = session.run("clip_visual batch run", |ort_session| {
            let tensor_ref = TensorRef::from_array_view(&tensor)?;
            let outputs = ort_session.run(ort::inputs![tensor_ref])?;
            let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
            Ok((format!("{shape:?}"), values.to_vec()))
        })?;
        let expected = images.len() * self.embed_dim;
        if values.len() != expected {
            return Err(PhotoStyleError::Inference(format!(
                "clip_visual batch produced {} values (shape {shape}), expected {expected}",
                values.len()
            )));
        }
        values
            .chunks(self.embed_dim)
            .map(|row| l2_normalize(row.to_vec(), "clip_visual_ingest"))
            .collect()
    }
}

/// Shared preprocessing (both towers' visual input): squash-resize to
/// `image_size`, RGB, `(x/255 - mean) / std`, written into row `index` of an
/// NCHW batch tensor.
fn write_preprocessed(
    tensor: &mut Array4<f32>,
    index: usize,
    img: &DynamicImage,
    image_size: u32,
    mean: [f32; 3],
    std: [f32; 3],
) {
    let size = image_size as usize;
    let resized = img.resize_exact(
        image_size,
        image_size,
        image::imageops::FilterType::CatmullRom,
    );
    let rgb = resized.to_rgb8();
    for y in 0..size {
        for x in 0..size {
            let pixel = rgb.get_pixel(x as u32, y as u32);
            for c in 0..3 {
                tensor[[index, c, y, x]] = (pixel[c] as f32 / 255.0 - mean[c]) / std[c];
            }
        }
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| PhotoStyleError::Config(format!("read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| PhotoStyleError::Config(format!("parse {}: {e}", path.display())))
}

fn lock_session<'a>(
    session: &'a Mutex<InferenceSession>,
    model_path: &Path,
    label: &'static str,
    expected_ep: &str,
) -> Result<std::sync::MutexGuard<'a, InferenceSession>> {
    match session.lock() {
        Ok(guard) => Ok(guard),
        Err(poisoned) => {
            let mut guard = poisoned.into_inner();
            let (replacement, recovered_ep) =
                load_session_with_preference::<InferenceSession>(model_path, label)?;
            if recovered_ep != expected_ep {
                return Err(PhotoStyleError::Inference(format!(
                    "{label} session recovery changed execution provider from {expected_ep} to {recovered_ep}"
                )));
            }
            *guard = replacement;
            session.clear_poison();
            Ok(guard)
        }
    }
}

fn l2_normalize(mut values: Vec<f32>, label: &str) -> Result<Vec<f32>> {
    let norm = values.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(PhotoStyleError::Inference(format!(
            "{label} produced a degenerate embedding (norm {norm})"
        )));
    }
    for value in &mut values {
        *value /= norm;
    }
    Ok(values)
}

/// open_clip `canonicalize_text`: remove ASCII punctuation, lowercase,
/// collapse whitespace. Non-ASCII (accents, CJK) passes through untouched.
fn canonicalize_text(text: &str) -> String {
    let stripped: String = text.chars().filter(|c| !c.is_ascii_punctuation()).collect();
    stripped
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
