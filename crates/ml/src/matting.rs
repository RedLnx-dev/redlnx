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

//! BiRefNet matting-refinement models — Portrait FP16 and Fine-matting FP32,
//! the second selectable model in the subject/matting family. Shares the
//! exact preprocessing/geometry contract with `birefnet.rs`
//! (`crate::birefnet::preprocess` / `unpad_output`): input `input_image` FP32
//! NCHW `[1,3,1024,1024]`, ImageNet-normalized, grey-letterboxed; output
//! `output_image` FP32 `[1,1,1024,1024]`.
//!
//! Activation differs per model (measured on the graphs):
//! - Portrait FP16: sigmoid-like output, same clamp-only postprocess as
//!   general/lite BiRefNet;
//! - Fine matting FP32: raw logits, so a sigmoid runs before the shared clamp
//!   in `unpad_output`.

use crate::birefnet::{
    ForegroundMap, INPUT_SIZE, PreparedBirefnetInput, prepare_birefnet_input, unpad_output_with,
};
use crate::runtime::{InferenceSession, load_session_with_cpu_threads, physical_cpu_threads};
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One matting-model ONNX session behind the crate's provider-preference
/// chain. Mirrors `BirefnetSegmenter`: `predict_foreground` is `&self` (the
/// session sits under a `Mutex`), since the producer is a serialized GPU job.
pub struct MattingSegmenter {
    model_path: PathBuf,
    apply_sigmoid: bool,
    session: Mutex<InferenceSession>,
}

impl MattingSegmenter {
    /// `apply_sigmoid` selects the post-process: `false` for Portrait
    /// (already sigmoid-like, same clamp-only path as BiRefNet), `true` for
    /// Fine matting (raw logits).
    pub fn load(model_path: &Path, apply_sigmoid: bool) -> Result<Self> {
        Self::load_with_cpu_threads(model_path, apply_sigmoid, physical_cpu_threads())
    }

    pub fn load_with_cpu_threads(
        model_path: &Path,
        apply_sigmoid: bool,
        cpu_intra_threads: usize,
    ) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "BiRefNet matting model not found: {}",
                model_path.display()
            )));
        }
        let (session, _) = load_session_with_cpu_threads::<InferenceSession>(
            model_path,
            "mask_matting",
            cpu_intra_threads,
        )?;
        Ok(Self {
            model_path: model_path.to_path_buf(),
            apply_sigmoid,
            session: Mutex::new(session),
        })
    }

    pub fn load_probe(
        model_path: &Path,
        apply_sigmoid: bool,
        provider: &str,
        threads: usize,
    ) -> Result<Self> {
        Ok(Self {
            model_path: model_path.to_path_buf(),
            apply_sigmoid,
            session: Mutex::new(crate::runtime::load_mask_probe_session(
                model_path,
                "mask_matting",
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

    /// Drop now a session that goes after each Run and that no pass still
    /// holds; one in a Run is left to the end of its Run.
    pub fn release_idle_session(&self) {
        if let Ok(mut session) = self.session.try_lock() {
            session.release_unheld();
        }
    }

    /// Segment the foreground of one RGB8 image (row-major, `width*height*3`
    /// bytes). Returns the soft weight map at the letterboxed content
    /// resolution, same contract as `BirefnetSegmenter::predict_foreground`.
    pub fn predict_foreground(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        let prepared = prepare_birefnet_input(rgb, width, height)?;
        self.predict_prepared(&prepared)
    }

    pub fn predict_prepared(&self, prepared: &PreparedBirefnetInput) -> Result<ForegroundMap> {
        let apply_sigmoid = self.apply_sigmoid;
        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("BiRefNet matting session lock poisoned: {e}"))
        })?;
        let (output_len, map) = session.run_releasing_gpu_arena(
            "BiRefNet matting inference",
            |ort_session, run_options| {
                let tensor_ref = TensorRef::from_array_view(&prepared.tensor)?;
                let outputs =
                    ort_session.run_with_options(ort::inputs![tensor_ref], run_options)?;
                let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
                Ok((
                    values.len(),
                    (values.len() == INPUT_SIZE * INPUT_SIZE).then(|| {
                        unpad_output_with(values, prepared.content, |value| {
                            if apply_sigmoid { sigmoid(value) } else { value }
                        })
                    }),
                ))
            },
        )?;
        map.ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "BiRefNet matting output size {output_len} != {}",
                INPUT_SIZE * INPUT_SIZE
            ))
        })
    }
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}
