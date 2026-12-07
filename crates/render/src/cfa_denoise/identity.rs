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

use crate::pipeline::RenderContext;
use redlnx_common::AiDenoiseModel;
use redlnx_core::RawLinearFrame;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(PartialEq, Eq)]
struct ModelFile {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}

/// Identity of what the denoiser computes, not of the engine: the network's
/// weights as its plain graph carries them. Every engine graph (CUDA contrib
/// ops, WebGPU FP32 lift, ncnn conversion, TensorRT-RTX engine) is derived from
/// it without retraining (`models/nr-provenance.json`), so a change of engine
/// keeps collaterals reachable. `model` stands in when the plain graph is not
/// installed.
pub(super) fn model_digest(
    ctx: &RenderContext,
    model: &Path,
    bayer: bool,
) -> Result<String, String> {
    // Keep only the active model's small identity, never its bytes or weights.
    static DIGEST: Mutex<Option<(Vec<ModelFile>, String)>> = Mutex::new(None);
    let plain = match (ctx.nr_model, bayer) {
        (Some(AiDenoiseModel::TreeNet), true) => "treenet-bayer.onnx",
        (Some(AiDenoiseModel::TreeNet), false) => "treenet-xtrans.onnx",
        (Some(AiDenoiseModel::Ansel), _) => "ansel-large-fp16.onnx",
        _ => return Err("unsupported sensor denoiser".into()),
    };
    let paths = [ctx
        .nr_plan
        .as_deref()
        .and_then(|plan| {
            plan.models
                .linear
                .as_deref()
                .or(plan.models.bayer.as_deref())
        })
        .and_then(Path::parent)
        .map(|directory| directory.join(plain))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| model.to_path_buf())];
    let files = paths
        .into_iter()
        .map(|path| {
            let metadata =
                std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            let modified = metadata.modified().map_err(|error| error.to_string())?;
            Ok(ModelFile {
                path,
                bytes: metadata.len(),
                modified,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut cache = DIGEST.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((cached, digest)) = cache.as_ref()
        && *cached == files
    {
        return Ok(digest.clone());
    }
    let mut hasher = blake3::Hasher::new();
    for file in &files {
        let bytes = std::fs::read(&file.path)
            .map_err(|error| format!("{}: {error}", file.path.display()))?;
        hasher.update(&bytes);
    }
    let digest = hasher.finalize().to_hex().to_string();
    *cache = Some((files, digest.clone()));
    Ok(digest)
}

pub(super) fn plane_key(
    ctx: &RenderContext,
    frame: &RawLinearFrame,
    original: &[f32],
    source: &Path,
    digest: &str,
    bayer: bool,
    gain: super::XtransGain,
) -> Result<String, String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-sensor-denoise-v2\0");
    // TreeNet's collateral is the model's camera RGB, not a re-mosaicked plane:
    // a plane persisted before has another key and is recomputed.
    if ctx.nr_model == Some(AiDenoiseModel::TreeNet) {
        hasher.update(b"treenet-camera-rgb-v1\0");
        if !bayer {
            hasher.update(b"xtrans-input-gain-balanced-v3\0");
        }
        // A plane made before the bright cap holds the median's gain, which
        // the samples below key: a capped frame keys its own gain apart.
        if gain.capped {
            hasher.update(b"xtrans-input-gain-bright-cap\0");
            hasher.update(&gain.value.to_le_bytes());
        }
    }
    hasher.update(digest.as_bytes());
    hasher.update(source.as_os_str().as_encoded_bytes());
    let metadata = std::fs::metadata(source).map_err(|error| error.to_string())?;
    hasher.update(&metadata.len().to_le_bytes());
    if let Ok(modified) = metadata.modified().and_then(|time| {
        time.duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)
    }) {
        hasher.update(&modified.as_nanos().to_le_bytes());
    }
    hasher.update(&ctx.iso.unwrap_or(100).to_le_bytes());
    hasher.update(bytemuck::cast_slice(original));
    hasher.update(
        format!(
            "{}:{}:{:?}:{:?}:{:?}:{:?}",
            frame.width,
            frame.height,
            frame.crop_offset(),
            frame.cfa_pattern,
            frame.sensor_levels(),
            ctx.nr_model,
        )
        .as_bytes(),
    );
    Ok(hasher.finalize().to_hex().to_string())
}
