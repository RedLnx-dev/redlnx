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

//! ViTMatte-S — the Subject's edge refiner where the hair matting does not
//! fit: an image-matting model that turns a trimap's uncertain band into an
//! alpha, one 512 px tile at a time.
//!
//! Model: `vitmatte-small-512-fp32.onnx`, exported in-house from
//! `hustvl/vitmatte-small-composition-1k` (code MIT, weights Apache-2.0) at a
//! fixed 1x4x512x512 input, ONNX opset 17, the 24 relative-position Einsum of
//! its ViTDet backbone written as MatMul (the GPU providers run MatMul, not
//! this Einsum). Within 0.002 of the upstream graph on real tiles.
//!
//! I/O contract (set by the export): input `pixel_values` FP32 NCHW
//! `[1,4,512,512]`, RGB as `(x/255 - 0.5) / 0.5` then the trimap in `0..=1`
//! (0 background, 0.5 unknown, 1 foreground); output `alphas` FP32
//! `[1,1,512,512]`.

use crate::runtime::{InferenceSession, load_session_with_cpu_threads};
use ndarray::Array4;
use ort::value::TensorRef;
use redlnx_common::{PhotoStyleError, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The export's fixed tile side.
pub const VITMATTE_TILE: usize = 512;

pub struct VitMatteRefiner {
    model_path: PathBuf,
    session: Mutex<InferenceSession>,
}

impl VitMatteRefiner {
    /// On the session provider chain, or the CPU alone with `cpu_only`.
    pub fn load(model_path: &Path, cpu_intra_threads: usize, cpu_only: bool) -> Result<Self> {
        Self::load_as(model_path, "mask_edge_matte", cpu_intra_threads, cpu_only)
    }

    /// [`Self::load`] under the session `consumer` of another mask: ViTMatte-B
    /// on the sky's edge (`vitmatte-base-fp32.onnx`, free input size, the same
    /// I/O contract) runs as `mask_sky_edge`.
    pub fn load_as(
        model_path: &Path,
        consumer: &'static str,
        cpu_intra_threads: usize,
        cpu_only: bool,
    ) -> Result<Self> {
        if !model_path.exists() {
            return Err(PhotoStyleError::NotFound(format!(
                "ViTMatte model not found: {}",
                model_path.display()
            )));
        }
        let session = if cpu_only {
            InferenceSession::cpu(
                crate::runtime::load_cpu_session_pinned(model_path, consumer, 1)?.0,
                model_path,
                consumer,
            )
        } else {
            load_session_with_cpu_threads::<InferenceSession>(
                model_path,
                consumer,
                cpu_intra_threads,
            )?
            .0
        };
        Ok(Self {
            model_path: model_path.to_path_buf(),
            session: Mutex::new(session),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn execution_provider(&self) -> String {
        self.session
            .lock()
            .map(|session| session.provider().to_string())
            .unwrap_or_else(|_| "unknown".to_string())
    }

    /// The alpha of one tile: `rgb` RGB8 and `trimap` (0, 0.5, 1), both
    /// [`VITMATTE_TILE`] square and row-major.
    pub fn predict_tile(&self, rgb: &[u8], trimap: &[f32]) -> Result<Vec<f32>> {
        let pixels = VITMATTE_TILE * VITMATTE_TILE;
        if rgb.len() != pixels * 3 || trimap.len() != pixels {
            return Err(PhotoStyleError::Inference(format!(
                "ViTMatte tile mismatch: {} RGB bytes and {} trimap values for {VITMATTE_TILE} px",
                rgb.len(),
                trimap.len()
            )));
        }
        let mut input = Array4::<f32>::zeros((1, 4, VITMATTE_TILE, VITMATTE_TILE));
        {
            let planes = input.as_slice_mut().expect("standard layout");
            let (colour, trimap_plane) = planes.split_at_mut(pixels * 3);
            for (index, pixel) in rgb.as_chunks::<3>().0.iter().enumerate() {
                for channel in 0..3 {
                    colour[channel * pixels + index] = f32::from(pixel[channel]) / 127.5 - 1.0;
                }
            }
            trimap_plane.copy_from_slice(trimap);
        }
        let mut session = self.session.lock().map_err(|e| {
            PhotoStyleError::Inference(format!("ViTMatte session lock poisoned: {e}"))
        })?;
        let alpha = session.run("ViTMatte tile", |ort_session| {
            let outputs = ort_session.run(ort::inputs![
                "pixel_values" => TensorRef::from_array_view(&input)?,
            ])?;
            let (_, values) = outputs["alphas"].try_extract_tensor::<f32>()?;
            Ok(values
                .iter()
                .map(|value| value.clamp(0.0, 1.0))
                .collect::<Vec<_>>())
        })?;
        if alpha.len() != pixels {
            return Err(PhotoStyleError::Inference(format!(
                "ViTMatte output size {} != {pixels}",
                alpha.len()
            )));
        }
        Ok(alpha)
    }
}
