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

//! ZIM (NAVER, "ZIM: Zero-Shot Image Matting for Anything", ICCV 2025), the
//! click-select model of the editorial mask stack: a SAM-style point/box
//! prompted model trained to return a fine matte instead of a coarse mask.
//!
//! Weights: `naver-iv/zim-anything-vitb` and `-vitl` (CC BY 4.0), the
//! published graphs with their relative-position Einsums rewritten as MatMuls
//! (ORT's CUDA Einsum is slow). ViT-B computes in fp16, ViT-L in fp32: plain
//! fp16 breaks ViT-L's last global attention, whose logits reach ~3 200
//! where fp16 steps by 2 (8.7% of the pixels change side; ViT-B fp16
//! 0.015%, ViT-L fp32 0.003%).
//! Both encoders hand the four planes over in fp16 and both decoders take
//! them so: ViT-B's planes are fp16 values already, ViT-L's round at 0.004%.
//! - encoder: `image` `[1,3,1024,1024]` f32 (longest side 1024, normalised on
//!   0..255, padded bottom-right) -> f16 `image_embeddings` `[1,256,64,64]`,
//!   `feat_D0` `[1,64,512,512]`, `feat_D1` `[1,128,256,256]`, `feat_D2`
//!   `[1,256,128,128]`;
//! - decoder: those, `point_coords` `[1,N,2]` (1024 space), `point_labels`
//!   `[1,N]` (1/0 points, 2/3 box corners, -1 padding), `attn_mask`
//!   `[1,64,64]` -> `masks` logits `[1,4,512,512]`, `iou_predictions` `[1,4]`.
//!
//! Pre/post-processing follow `zim_anything/predictor.py` and
//! `modeling/zim.py` upstream. The click runs on the whole base at 1024; where
//! the base is larger, 1024 tiles along the selection's edge run again with a
//! box prompt from the first pass, blended linearly and faded into it.

use crate::efficient_sam::{ClickSelectionMap, SamPrompt, validate_image, validate_prompt};
use crate::raster_map::resample_bilinear;
use crate::runtime::{InferenceSession, load_session_with_preference};
use half::f16;
use ndarray::{Array2, Array3, Array4};
use ort::value::TensorRef;
use rayon::prelude::*;
use redlnx_common::resource_budget::{Part, Permit, ram};
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const INPUT_SIZE: usize = 1024;
const MASK_SIZE: usize = 512;
const ATTENTION_SIZE: usize = 64;
const ENCODE_STRIDE: f32 = 16.0;
/// Sigma of the point prompt's attention Gaussian, in attention cells.
const ATTENTION_SIGMA: i32 = 21;
const PIXEL_MEAN: [f32; 3] = [123.675, 116.28, 103.53];
const PIXEL_STD: [f32; 3] = [58.395, 57.12, 57.375];
/// Overlap of the edge tiles, blended over a linear ramp.
const TILE_OVERLAP: usize = 128;

/// The encoder's four planes, in fp16 as both graphs exchange them.
struct Embedding {
    image_embeddings: Array4<f16>,
    feat_d0: Array4<f16>,
    feat_d1: Array4<f16>,
    feat_d2: Array4<f16>,
    /// Source pixels to 1024 input pixels.
    scale: f32,
    /// The resized content inside the padded input.
    input: (usize, usize),
}

impl Embedding {
    fn bytes(&self) -> u64 {
        [
            &self.image_embeddings,
            &self.feat_d0,
            &self.feat_d1,
            &self.feat_d2,
        ]
        .iter()
        .map(|plane| (plane.len() * std::mem::size_of::<f16>()) as u64)
        .sum()
    }
}

/// An edge tile's embedding (~60 MB), kept for further clicks on the same
/// base: a later click decodes it instead of encoding the tile again. Its
/// bytes are held in the masks RAM part; where the part is full the tile is
/// not kept and the next click encodes it again.
struct CachedTile {
    window: (usize, usize, usize, usize),
    embedding: Embedding,
    _permit: Permit,
}
/// Everything encoded of one base: the whole frame and the edge tiles.
struct Encoded {
    key: u64,
    whole: Embedding,
    tiles: Vec<CachedTile>,
}

/// A prompt in the encoded image's pixels.
struct Prompt {
    points: Vec<(f32, f32, bool)>,
    selection_box: Option<[f32; 4]>,
}

pub struct ZimSegmenter {
    encoder_path: PathBuf,
    /// Loaded for an encode and dropped after the whole base's: its device
    /// memory (2.6 GB through WebGPU on a Radeon 780M, shared with the host)
    /// stays out of the way of the render between photos; reloading it costs
    /// about 0.6 s against the 5.5 s encode. Hovers and clicks only decode.
    encoder: Mutex<Option<InferenceSession>>,
    /// The provider the encoder ran its last Run on, kept apart from it so a
    /// report neither waits for an encode nor finds the encoder dropped.
    encoder_provider: Mutex<String>,
    decoder: Mutex<InferenceSession>,
    /// The decoder's, apart from it for the same reason: a report that waits
    /// for a decode holds whatever its caller holds meanwhile.
    decoder_provider: Mutex<String>,
    /// The last base's embeddings, kept for further clicks on it.
    encoded: Mutex<Option<Encoded>>,
}

impl ZimSegmenter {
    pub fn load(encoder_path: &Path, decoder_path: &Path) -> Result<Self> {
        for path in [encoder_path, decoder_path] {
            if !path.exists() {
                return Err(PhotoStyleError::NotFound(format!(
                    "ZIM model not found: {}",
                    path.display()
                )));
            }
        }
        let (encoder, _) =
            load_session_with_preference::<InferenceSession>(encoder_path, "mask_zim_encoder")?;
        let (decoder, _) =
            load_session_with_preference::<InferenceSession>(decoder_path, "mask_zim_decoder")?;
        Ok(Self {
            encoder_path: encoder_path.to_path_buf(),
            encoder_provider: Mutex::new(encoder.provider().to_string()),
            encoder: Mutex::new(Some(encoder)),
            decoder_provider: Mutex::new(decoder.provider().to_string()),
            decoder: Mutex::new(decoder),
            encoded: Mutex::new(None),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.encoder_path
    }

    /// The encoder's provider; a decoder on the CPU is reported instead.
    pub fn execution_provider(&self) -> String {
        let decoder = self
            .decoder_provider
            .lock()
            .map_or_else(|_| "unknown".to_string(), |provider| provider.clone());
        if decoder == "CPU" {
            decoder
        } else {
            self.encoder_provider
                .lock()
                .map_or_else(|_| "unknown".to_string(), |provider| provider.clone())
        }
    }

    pub fn select(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
    ) -> Result<ClickSelectionMap> {
        let coarse = self.select_coarse(rgb, width, height, prompt)?;
        let (w, h) = (width as usize, height as usize);
        if w.max(h) <= INPUT_SIZE {
            return Ok(coarse);
        }
        let mut cached = self.encoded(rgb, width, height)?;
        let encoded = cached.as_mut().expect("encoded by Self::encoded");
        let weights = self.refine_edge(rgb, (w, h), coarse.weights, &mut encoded.tiles)?;
        Ok(ClickSelectionMap { weights, ..coarse })
    }

    /// The click on the whole base's embedding alone, at the base's size: what
    /// [`Self::select`] then refines on the edge tiles (a full encoder pass per
    /// tile, tens of seconds on an integrated GPU or a CPU).
    pub fn select_coarse(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
    ) -> Result<ClickSelectionMap> {
        validate_image(rgb, width, height)?;
        validate_prompt(prompt)?;
        let (w, h) = (width as usize, height as usize);
        let cached = self.encoded(rgb, width, height)?;
        let encoded = cached.as_ref().expect("encoded by Self::encoded");
        let (weights, predicted_iou) =
            self.decode(&encoded.whole, &source_prompt(prompt, (w, h)), (w, h))?;
        Ok(ClickSelectionMap {
            width,
            height,
            weights,
            predicted_iou,
        })
    }

    /// The click's first pass alone, at most `max_side` pixels on the long
    /// side: the decoder over the whole base's embedding (encoded once per
    /// base and kept for the click), no edge tiles. Cheap enough to follow the
    /// pointer, so a hover shows what a click would take.
    pub fn preview(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
        max_side: u32,
    ) -> Result<ClickSelectionMap> {
        validate_image(rgb, width, height)?;
        validate_prompt(prompt)?;
        let (w, h) = (width as usize, height as usize);
        let scale = (max_side as f32 / w.max(h) as f32).min(1.0);
        let size = (
            ((w as f32 * scale).round() as usize).max(1),
            ((h as f32 * scale).round() as usize).max(1),
        );
        let cached = self.encoded(rgb, width, height)?;
        let encoded = cached.as_ref().expect("encoded by Self::encoded");
        let (weights, predicted_iou) =
            self.decode(&encoded.whole, &source_prompt(prompt, (w, h)), size)?;
        Ok(ClickSelectionMap {
            width: size.0 as u32,
            height: size.1 as u32,
            weights,
            predicted_iou,
        })
    }

    /// The embeddings of this base, the whole frame encoded on first use.
    fn encoded(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<std::sync::MutexGuard<'_, Option<Encoded>>> {
        let (w, h) = (width as usize, height as usize);
        let mut cached = self.encoded.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("ZIM embedding lock poisoned: {error}"))
        })?;
        let key = crate::click_segmenter::image_key(rgb, width, height);
        if cached.as_ref().is_none_or(|cached| cached.key != key) {
            *cached = None;
            *cached = Some(Encoded {
                key,
                whole: self.encode(rgb, w, (0, 0, w, h))?,
                tiles: Vec::new(),
            });
            // The clicks and hovers on this base only decode: the encoder goes
            // as soon as its embedding exists and the next base loads it again
            // (0.5-0.7 s on TensorRT-RTX, RTX 4070). Resident, it held 2.6 GB
            // through WebGPU on a Radeon 780M, RAM no permit counts.
            if let Ok(mut encoder) = self.encoder.lock() {
                *encoder = None;
            }
        }
        Ok(cached)
    }

    /// The selection on 1024 tiles of the base where it crosses 0.5, each
    /// prompted with the box of its selected pixels; tiles blend over their
    /// overlap and fade into `coarse` at their outer edges. A tile encoded by
    /// an earlier click on this base is decoded from `tiles`.
    fn refine_edge(
        &self,
        rgb: &[u8],
        (w, h): (usize, usize),
        coarse: Vec<f32>,
        tiles: &mut Vec<CachedTile>,
    ) -> Result<Vec<f32>> {
        let starts = |n: usize| {
            let stride = INPUT_SIZE - TILE_OVERLAP;
            let last = n.saturating_sub(INPUT_SIZE);
            let mut starts: Vec<usize> = (0..n.saturating_sub(TILE_OVERLAP).max(1))
                .step_by(stride)
                .map(|start| start.min(last))
                .collect();
            starts.dedup();
            starts
        };
        let ramp = |i: usize, n: usize| {
            let edge = (i + 1).min(n - i) as f32;
            (edge / TILE_OVERLAP as f32).min(1.0)
        };
        let mut accumulated = vec![0.0_f32; w * h];
        let mut weight = vec![0.0_f32; w * h];
        for y0 in starts(h) {
            for x0 in starts(w) {
                let (tw, th) = (INPUT_SIZE.min(w - x0), INPUT_SIZE.min(h - y0));
                let (mut x_min, mut y_min, mut x_max, mut y_max) = (usize::MAX, usize::MAX, 0, 0);
                let mut outside = false;
                for y in y0..y0 + th {
                    for x in x0..x0 + tw {
                        if coarse[y * w + x] >= 0.5 {
                            x_min = x_min.min(x - x0);
                            x_max = x_max.max(x - x0);
                            y_min = y_min.min(y - y0);
                            y_max = y_max.max(y - y0);
                        } else {
                            outside = true;
                        }
                    }
                }
                if x_min == usize::MAX || !outside {
                    continue;
                }
                let window = (x0, y0, tw, th);
                let tile_prompt = Prompt {
                    points: Vec::new(),
                    selection_box: Some([x_min as f32, y_min as f32, x_max as f32, y_max as f32]),
                };
                let (alpha, _) = match tiles.iter().find(|tile| tile.window == window) {
                    Some(tile) => self.decode(&tile.embedding, &tile_prompt, (tw, th))?,
                    None => {
                        let embedding = self.encode(rgb, w, window)?;
                        let decoded = self.decode(&embedding, &tile_prompt, (tw, th))?;
                        if let Some(permit) = ram(Part::Masks).try_acquire(embedding.bytes()) {
                            tiles.push(CachedTile {
                                window,
                                embedding,
                                _permit: permit,
                            });
                        }
                        decoded
                    }
                };
                for y in 0..th {
                    for x in 0..tw {
                        let k = ramp(x, tw).min(ramp(y, th));
                        let n = (y0 + y) * w + x0 + x;
                        accumulated[n] += alpha[y * tw + x] * k;
                        weight[n] += k;
                    }
                }
            }
        }
        Ok(coarse
            .into_par_iter()
            .zip(accumulated.into_par_iter().zip(weight.into_par_iter()))
            .map(|(coarse, (sum, weight))| {
                if weight <= 0.0 {
                    return coarse;
                }
                coarse + weight.min(1.0) * (sum / weight - coarse)
            })
            .collect())
    }

    /// The window `(x0, y0, w, h)` of the RGB8 image `stride` pixels wide,
    /// longest side to 1024, normalised and padded, through the encoder.
    fn encode(
        &self,
        rgb: &[u8],
        stride: usize,
        (x0, y0, w, h): (usize, usize, usize, usize),
    ) -> Result<Embedding> {
        let window: Vec<u8> = (y0..y0 + h)
            .flat_map(|y| {
                rgb[(y * stride + x0) * 3..(y * stride + x0 + w) * 3]
                    .iter()
                    .copied()
            })
            .collect();
        let source =
            image::ImageBuffer::<image::Rgb<u8>, Vec<u8>>::from_raw(w as u32, h as u32, window)
                .expect("window length matches its size");
        let scale = INPUT_SIZE as f32 / w.max(h) as f32;
        let (iw, ih) = (
            ((w as f32 * scale).round() as usize).clamp(1, INPUT_SIZE),
            ((h as f32 * scale).round() as usize).clamp(1, INPUT_SIZE),
        );
        let resized = if (iw, ih) == (w, h) {
            source
        } else {
            image::imageops::resize(
                &source,
                iw as u32,
                ih as u32,
                image::imageops::FilterType::Triangle,
            )
        };
        let interleaved = resized.as_raw();
        let pixels = INPUT_SIZE * INPUT_SIZE;
        let mut planar = vec![0.0_f32; pixels * 3];
        planar
            .par_chunks_mut(pixels)
            .enumerate()
            .for_each(|(channel, plane)| {
                for y in 0..ih {
                    for x in 0..iw {
                        let value = f32::from(interleaved[(y * iw + x) * 3 + channel]);
                        plane[y * INPUT_SIZE + x] =
                            (value - PIXEL_MEAN[channel]) / PIXEL_STD[channel];
                    }
                }
            });
        let image = Array4::from_shape_vec((1, 3, INPUT_SIZE, INPUT_SIZE), planar)
            .expect("planar buffer matches its shape");
        let mut encoder = self.encoder.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("ZIM encoder lock poisoned: {error}"))
        })?;
        if encoder.is_none() {
            *encoder = Some(
                load_session_with_preference::<InferenceSession>(
                    &self.encoder_path,
                    "mask_zim_encoder",
                )?
                .0,
            );
        }
        let session = encoder.as_mut().expect("loaded above");
        let outputs = session.run_releasing_gpu_arena("ZIM encoder", |session, run_options| {
            let outputs = session.run_with_options(
                ort::inputs!["image" => TensorRef::from_array_view(&image)?],
                run_options,
            )?;
            let owned = |name: &str| -> ort::Result<(Vec<i64>, Vec<f16>)> {
                let (shape, values) = outputs[name].try_extract_tensor::<f16>()?;
                Ok((shape.to_vec(), values.to_vec()))
            };
            Ok([
                owned("image_embeddings")?,
                owned("feat_D0")?,
                owned("feat_D1")?,
                owned("feat_D2")?,
            ])
        });
        let provider = session.provider().to_string();
        // TensorRT-RTX runs this engine once per session. Its batch is
        // dynamic, so Myelin allocates at run time, from the second Run inside
        // a stream capture that refuses the per-Run allocator's cudaMalloc:
        // later Runs fail ("enqueue failed", cudaError 901), even on an idle
        // device (RTX 4070, plugin 0.5.0). A new session costs ~0.4 s and
        // gives the device back between photos.
        if provider == crate::tensorrt_rtx::LABEL {
            *encoder = None;
        }
        if let Ok(mut last) = self.encoder_provider.lock() {
            *last = provider;
        }
        let [image_embeddings, feat_d0, feat_d1, feat_d2] = outputs?;
        Ok(Embedding {
            image_embeddings: array4(image_embeddings)?,
            feat_d0: array4(feat_d0)?,
            feat_d1: array4(feat_d1)?,
            feat_d2: array4(feat_d2)?,
            scale,
            input: (iw, ih),
        })
    }

    /// The prompt's alpha at `size` (the encoded image's own size for a full
    /// pass): the best of four candidates by predicted IoU for points alone,
    /// the first with a box.
    fn decode(
        &self,
        embedding: &Embedding,
        prompt: &Prompt,
        size: (usize, usize),
    ) -> Result<(Vec<f32>, f32)> {
        let s = embedding.scale;
        let mut entries: Vec<(f32, f32, f32)> = prompt
            .points
            .iter()
            .map(|&(x, y, positive)| (x * s, y * s, if positive { 1.0 } else { 0.0 }))
            .collect();
        let mut attention = Array3::<f32>::zeros((1, ATTENTION_SIZE, ATTENTION_SIZE));
        for &(x, y, _) in &entries {
            add_point_attention(&mut attention, x, y);
        }
        match prompt.selection_box {
            Some([left, top, right, bottom]) => {
                let (left, top, right, bottom) = (left * s, top * s, right * s, bottom * s);
                entries.push((left, top, 2.0));
                entries.push((right, bottom, 3.0));
                let cell = |v: f32| (v / ENCODE_STRIDE) as usize;
                for y in cell(top)..(cell(bottom) + 1).min(ATTENTION_SIZE) {
                    for x in cell(left)..(cell(right) + 1).min(ATTENTION_SIZE) {
                        attention[[0, y, x]] = 1.0;
                    }
                }
            }
            None => entries.push((-0.5, -0.5, -1.0)),
        }
        let mut coords = Array3::<f32>::zeros((1, entries.len(), 2));
        let mut labels = Array2::<f32>::zeros((1, entries.len()));
        for (index, (x, y, label)) in entries.into_iter().enumerate() {
            coords[[0, index, 0]] = x;
            coords[[0, index, 1]] = y;
            labels[[0, index]] = label;
        }
        let first_only = prompt.selection_box.is_some();
        let mut decoder = self.decoder.lock().map_err(|error| {
            PhotoStyleError::Inference(format!("ZIM decoder lock poisoned: {error}"))
        })?;
        let (logits, predicted_iou) = decoder.run("ZIM decoder", |session| {
            let outputs = session.run(ort::inputs![
                "feat_D0" => TensorRef::from_array_view(&embedding.feat_d0)?,
                "feat_D1" => TensorRef::from_array_view(&embedding.feat_d1)?,
                "feat_D2" => TensorRef::from_array_view(&embedding.feat_d2)?,
                "image_embeddings" => TensorRef::from_array_view(&embedding.image_embeddings)?,
                "point_coords" => TensorRef::from_array_view(&coords)?,
                "point_labels" => TensorRef::from_array_view(&labels)?,
                "attn_mask" => TensorRef::from_array_view(&attention)?,
            ])?;
            let (shape, masks) = outputs["masks"].try_extract_tensor::<f32>()?;
            let (_, ious) = outputs["iou_predictions"].try_extract_tensor::<f32>()?;
            Ok(pick_mask(shape, masks, ious, first_only))
        })??;
        let provider = decoder.provider().to_string();
        drop(decoder);
        if let Ok(mut last) = self.decoder_provider.lock() {
            *last = provider;
        }
        // As `postprocess_masks`: the 512 logits up to the padded 1024 input,
        // its content cropped, then to the size asked for; the sigmoid last.
        let padded = resample_bilinear(&logits, MASK_SIZE, MASK_SIZE, INPUT_SIZE, INPUT_SIZE);
        let (iw, ih) = embedding.input;
        let content: Vec<f32> = (0..ih)
            .flat_map(|y| padded[y * INPUT_SIZE..y * INPUT_SIZE + iw].iter().copied())
            .collect();
        let (w, h) = size;
        let alpha = resample_bilinear(&content, iw, ih, w, h)
            .into_par_iter()
            .map(|logit| 1.0 / (1.0 + (-logit).exp()))
            .collect();
        Ok((alpha, predicted_iou))
    }
}

/// A normalised prompt in the pixels of a `w` x `h` image.
fn source_prompt(prompt: &SamPrompt, (w, h): (usize, usize)) -> Prompt {
    Prompt {
        points: prompt
            .points
            .iter()
            .map(|point| (point.x * w as f32, point.y * h as f32, point.positive))
            .collect(),
        selection_box: prompt.selection_box.map(|corners| {
            [
                corners.left * w as f32,
                corners.top * h as f32,
                corners.right * w as f32,
                corners.bottom * h as f32,
            ]
        }),
    }
}

/// The point prompt's soft attention: a Gaussian of `ATTENTION_SIGMA` cells
/// around the point's cell, kept as a maximum over points (`point_attn_mask`).
fn add_point_attention(attention: &mut Array3<f32>, x: f32, y: f32) {
    let (cx, cy) = ((x / ENCODE_STRIDE) as i32, (y / ENCODE_STRIDE) as i32);
    let size = ATTENTION_SIZE as i32;
    if cx < 0 || cy < 0 || cx >= size || cy >= size {
        return;
    }
    let sigma = ATTENTION_SIGMA;
    let centre = 3 * sigma + 1;
    let (ux, uy) = (cx - centre, cy - centre);
    for gy in 0..6 * sigma + 3 {
        for gx in 0..6 * sigma + 3 {
            let (ax, ay) = (ux + gx, uy + gy);
            if ax < 0 || ay < 0 || ax >= size || ay >= size {
                continue;
            }
            let d2 = ((gx - centre).pow(2) + (gy - centre).pow(2)) as f32;
            let g = (-d2 / (2.0 * (sigma * sigma) as f32)).exp();
            let cell = &mut attention[[0, ay as usize, ax as usize]];
            *cell = cell.max(g);
        }
    }
}

fn pick_mask(
    shape: &[i64],
    masks: &[f32],
    ious: &[f32],
    first_only: bool,
) -> Result<(Vec<f32>, f32)> {
    let plane = MASK_SIZE * MASK_SIZE;
    let candidates = shape.get(1).copied().unwrap_or(0) as usize;
    if shape.len() != 4
        || shape[2] as usize != MASK_SIZE
        || shape[3] as usize != MASK_SIZE
        || candidates == 0
        || masks.len() != candidates * plane
    {
        return Err(PhotoStyleError::Inference(format!(
            "unexpected ZIM mask shape {shape:?}"
        )));
    }
    let best = if first_only {
        0
    } else {
        ious.iter()
            .take(candidates)
            .enumerate()
            .filter(|(_, iou)| iou.is_finite())
            .max_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(index, _)| index)
            .ok_or_else(|| {
                PhotoStyleError::Inference("ZIM returned no finite predicted IoU".to_string())
            })?
    };
    Ok((
        masks[best * plane..(best + 1) * plane].to_vec(),
        ious.get(best).copied().unwrap_or(0.0),
    ))
}

fn array4((shape, values): (Vec<i64>, Vec<f16>)) -> Result<Array4<f16>> {
    let dims: Vec<usize> = shape.iter().map(|dim| *dim as usize).collect();
    if dims.len() != 4 {
        return Err(PhotoStyleError::Inference(format!(
            "unexpected ZIM encoder output shape {shape:?}"
        )));
    }
    Array4::from_shape_vec((dims[0], dims[1], dims[2], dims[3]), values)
        .map_err(|error| PhotoStyleError::Inference(format!("ZIM encoder output: {error}")))
}
