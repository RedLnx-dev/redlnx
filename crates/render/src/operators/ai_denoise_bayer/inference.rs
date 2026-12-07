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

// SPDX-License-Identifier: AGPL-3.0-only
//
// ONNX execution for the fixed Bayer graph. It validates the graph contract
// before the first tensor, then delegates provider choice and CPU fallback to
// the same session policy used by the linear RawNIND engine.

use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use ort::value::{TensorElementType, TensorRef};
use redlnx_core::BayerModelSource;

use super::geometry::{
    CHANNELS, PLANE_TILE, SENSOR_TILE, Stitcher, pack_tile, tile_origins, validate_source,
};
use crate::nr_execution::NrExecutionPlan;
use crate::operators::ai_denoise_provider::{
    self, CapabilityShape, ProviderSessionCache, RunError,
};
use crate::pipeline::LinearImage;

pub const MODEL_SHA256: &str = "da27509dab6a2915da67e988acd86cf71f9d5bbc8d1aa0ed32933578a887b901";
pub const MODEL_BYTES: u64 = 31_056_425;
pub const CANCELLED: &str = "ai-denoise-bayer-cancelled";

pub struct InferenceResult {
    pub image: LinearImage,
    pub provider: String,
    pub reused_session: bool,
    pub tile_count: usize,
    pub pack_ms: f64,
    pub inference_ms: f64,
    pub stitch_ms: f64,
    pub load_ms: f64,
}

struct SessionOutput {
    image: LinearImage,
    tile_count: usize,
    pack_ms: f64,
    inference_ms: f64,
    stitch_ms: f64,
}

pub fn verified_model_sha256(model_path: &Path) -> Result<String, String> {
    let metadata = std::fs::metadata(model_path)
        .map_err(|error| format!("stat Bayer denoise model {}: {error}", model_path.display()))?;
    if metadata.len() != MODEL_BYTES {
        return Err(format!(
            "RawNIND Bayer model size mismatch: expected {MODEL_BYTES}, got {}",
            metadata.len()
        ));
    }
    let sha256 = redlnx_ml::runtime::file_sha256(model_path, None)
        .map_err(|error| format!("hash Bayer denoise model {}: {error}", model_path.display()))?;
    if sha256 != MODEL_SHA256 {
        return Err(format!(
            "RawNIND Bayer model SHA-256 mismatch: expected {MODEL_SHA256}, got {sha256}"
        ));
    }
    Ok(sha256)
}

pub fn run(
    source: &BayerModelSource,
    model_path: &Path,
    model_sha256: &str,
    plan: &NrExecutionPlan,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<InferenceResult, String> {
    validate_source(source)?;
    ai_denoise_provider::ensure_runtime_initialized(plan)?;
    let cache_base = format!(
        "{}\0{}\0bayer-fixed-{}x{}",
        model_path.display(),
        model_sha256,
        PLANE_TILE,
        PLANE_TILE
    );
    let mut cache = session_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let selected = ai_denoise_provider::run_with_policy(
        &mut cache,
        &cache_base,
        plan,
        model_path,
        model_sha256,
        "ai_denoise_bayer",
        CapabilityShape {
            height: PLANE_TILE,
            width: PLANE_TILE,
        },
        |session, timeout| infer_full_frame(session, source, timeout, should_abort),
    )?;
    let output = selected.output;
    Ok(InferenceResult {
        image: output.image,
        provider: selected.provider,
        reused_session: selected.reused,
        tile_count: output.tile_count,
        pack_ms: output.pack_ms,
        inference_ms: output.inference_ms,
        stitch_ms: output.stitch_ms,
        load_ms: selected.load_ms,
    })
}

fn session_cache() -> &'static Mutex<ProviderSessionCache> {
    static CACHE: OnceLock<Mutex<ProviderSessionCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ProviderSessionCache::default()))
}

fn validate_model_contract(session: &ort::session::Session) -> Result<(), RunError> {
    if session.inputs().len() != 1 || session.outputs().len() != 1 {
        return Err(RunError::Other(
            "Bayer model must declare exactly one input and one output".to_string(),
        ));
    }
    let input = &session.inputs()[0];
    let output = &session.outputs()[0];
    validate_contract_parts(
        input.dtype().tensor_type(),
        output.dtype().tensor_type(),
        input.dtype().tensor_shape().map(|shape| &**shape),
        output.dtype().tensor_shape().map(|shape| &**shape),
    )
}

fn validate_contract_parts(
    input_type: Option<TensorElementType>,
    output_type: Option<TensorElementType>,
    input_shape: Option<&[i64]>,
    output_shape: Option<&[i64]>,
) -> Result<(), RunError> {
    if input_type != Some(TensorElementType::Float32)
        || output_type != Some(TensorElementType::Float32)
    {
        return Err(RunError::Other(
            "Bayer model input/output dtype must be float32".to_string(),
        ));
    }
    let input_shape = input_shape
        .ok_or_else(|| RunError::Other("Bayer model input has no tensor shape".to_string()))?;
    let output_shape = output_shape
        .ok_or_else(|| RunError::Other("Bayer model output has no tensor shape".to_string()))?;
    if input_shape != [1, 4, 512, 512] || output_shape != [1, 3, 1024, 1024] {
        return Err(RunError::Other(format!(
            "Bayer model contract mismatch: input {input_shape:?}, output {output_shape:?}"
        )));
    }
    Ok(())
}

fn infer_full_frame(
    session: &mut ort::session::Session,
    source: &BayerModelSource,
    first_tile_timeout: Option<Duration>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<SessionOutput, RunError> {
    validate_model_contract(session)?;
    let origins = tile_origins(source).map_err(RunError::Other)?;
    let mut input = vec![0.0; CHANNELS * PLANE_TILE * PLANE_TILE];
    let mut stitcher = Stitcher::new(source);
    let mut pack_ms = 0.0;
    let mut inference_ms = 0.0;
    let mut stitch_ms = 0.0;
    for (index, origin) in origins.iter().copied().enumerate() {
        if should_abort() {
            return Err(RunError::Other(CANCELLED.to_string()));
        }
        let started = Instant::now();
        pack_tile(source, origin, &mut input).map_err(RunError::Other)?;
        if input.iter().any(|value| !value.is_finite()) {
            return Err(RunError::Other(
                "Bayer packed input contains non-finite values".to_string(),
            ));
        }
        pack_ms += elapsed_ms(started);

        if should_abort() {
            return Err(RunError::Other(CANCELLED.to_string()));
        }

        let started = Instant::now();
        let output = run_tile(
            session,
            &input,
            (index == 0).then_some(first_tile_timeout).flatten(),
        )?;
        inference_ms += elapsed_ms(started);

        if should_abort() {
            return Err(RunError::Other(CANCELLED.to_string()));
        }

        let started = Instant::now();
        stitcher
            .add_tile(origin, &output)
            .map_err(RunError::Other)?;
        stitch_ms += elapsed_ms(started);
    }
    if should_abort() {
        return Err(RunError::Other(CANCELLED.to_string()));
    }
    let started = Instant::now();
    let image = stitcher.finish().map_err(RunError::Other)?;
    stitch_ms += elapsed_ms(started);
    Ok(SessionOutput {
        image,
        tile_count: origins.len(),
        pack_ms,
        inference_ms,
        stitch_ms,
    })
}

fn run_tile(
    session: &mut ort::session::Session,
    input: &[f32],
    timeout: Option<Duration>,
) -> Result<Vec<f32>, RunError> {
    let expected = CHANNELS * PLANE_TILE * PLANE_TILE;
    if input.len() != expected {
        return Err(RunError::Other(format!(
            "Bayer input length {} does not match [1,4,512,512]",
            input.len()
        )));
    }
    if let Some(timeout) = timeout {
        return run_with_timeout(session, input, timeout);
    }
    let tensor = TensorRef::from_array_view(([1usize, 4, 512, 512], input))
        .map_err(|error| RunError::Other(format!("Bayer input tensor: {error}")))?;
    let outputs = session
        .run(ort::inputs![tensor])
        .map_err(|error| ai_denoise_provider::classify_run_error("Bayer inference", error))?;
    let (shape, values) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|error| RunError::Other(format!("Bayer output tensor: {error}")))?;
    let actual_shape = shape
        .iter()
        .map(|value| *value as usize)
        .collect::<Vec<_>>();
    if actual_shape != [1, 3, SENSOR_TILE, SENSOR_TILE] {
        return Err(RunError::Other(format!(
            "Bayer output shape is {actual_shape:?}, expected [1,3,1024,1024]"
        )));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(RunError::Other(
            "Bayer output contains non-finite values".to_string(),
        ));
    }
    Ok(values.to_vec())
}

fn run_with_timeout(
    session: &mut ort::session::Session,
    input: &[f32],
    timeout: Duration,
) -> Result<Vec<f32>, RunError> {
    use ort::session::RunOptions;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    let options = Arc::new(
        RunOptions::new()
            .map_err(|error| RunError::Other(format!("Bayer run options: {error}")))?,
    );
    let timed_out = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel();
    let watchdog_options = Arc::clone(&options);
    let watchdog_timed_out = Arc::clone(&timed_out);
    let watchdog = std::thread::spawn(move || {
        if matches!(
            done_rx.recv_timeout(timeout),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            watchdog_timed_out.store(true, Ordering::Release);
            let _ = watchdog_options.terminate();
        }
    });
    let tensor = TensorRef::from_array_view(([1usize, 4, 512, 512], input))
        .map_err(|error| RunError::Other(format!("Bayer input tensor: {error}")))?;
    let result = session.run_with_options(ort::inputs![tensor], &options);
    let _ = done_tx.send(());
    let _ = watchdog.join();
    if timed_out.load(Ordering::Acquire) {
        return Err(RunError::Provider(format!(
            "Bayer inference timed out after {}s during provider probe",
            timeout.as_secs()
        )));
    }
    let outputs = result
        .map_err(|error| ai_denoise_provider::classify_run_error("Bayer inference", error))?;
    let (shape, values) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|error| RunError::Other(format!("Bayer output tensor: {error}")))?;
    let actual_shape = shape
        .iter()
        .map(|value| *value as usize)
        .collect::<Vec<_>>();
    if actual_shape != [1, 3, SENSOR_TILE, SENSOR_TILE] {
        return Err(RunError::Other(format!(
            "Bayer output shape is {actual_shape:?}, expected [1,3,1024,1024]"
        )));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(RunError::Other(
            "Bayer output contains non-finite values".to_string(),
        ));
    }
    Ok(values.to_vec())
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1e3
}

#[cfg(test)]
#[path = "inference_tests.rs"]
mod tests;
