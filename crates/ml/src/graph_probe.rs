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

//! Whether an ONNX graph builds and runs on a given execution provider on this driver.
//!
//! A static op-set diff misses two failures only a real session finds: kernel type constraints
//! (the WebGPU EP has no 64-bit integer type, so a registered op still refuses an int64 tensor)
//! and device limits (a shader needing more storage buffers than the driver exposes).
//!
//! The consumer name matters: `session_build_policy` keys the whole-graph requirement and the
//! memory-pattern switch off it, so a name the policy does not know probes a laxer session than
//! the producer gets.
//!
//! Inputs are synthesised from the model's input metadata, so the probe needs no per-model
//! preprocessing and says only whether the graph runs, not whether its output is right.

use crate::runtime::{load_accelerated_session, load_cpu_session_pinned};
use ort::session::SessionInputValue;
use ort::value::{Tensor, TensorElementType};
use redlnx_common::{PhotoStyleError, Result};
use std::path::Path;
use std::time::Instant;

pub struct ProbeTensor {
    pub name: String,
    pub shape: Vec<i64>,
    pub min: f32,
    pub max: f32,
    pub mean: f32,
}

pub struct GraphProbe {
    pub provider: String,
    pub session_ms: u128,
    pub run_ms: u128,
    pub run2_ms: u128,
    pub run3_ms: u128,
    pub inputs: Vec<(String, Vec<i64>)>,
    pub outputs: Vec<ProbeTensor>,
}

/// A smooth ramp crossed with a wave, not a constant field: a flat input lets a
/// degenerate kernel look correct, and the wave keeps every run comparable.
fn seeded_values(len: usize, salt: usize) -> Vec<f32> {
    (0..len)
        .map(|index| {
            let wave = ((index * 7 + salt * 31) % 251) as f32 / 251.0;
            let ramp = index as f32 / len.max(1) as f32;
            wave * 0.75 + ramp * 0.25
        })
        .collect()
}

fn statistics(name: String, shape: Vec<i64>, values: &[f32]) -> ProbeTensor {
    let (min, max) = values
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), value| {
            (lo.min(*value), hi.max(*value))
        });
    let mean = if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f32>() / values.len() as f32
    };
    ProbeTensor {
        name,
        shape,
        min,
        max,
        mean,
    }
}

/// ORT names the nodes it hands to the CPU EP only at its verbose level, and that list is the
/// whole answer when a whole-graph session refuses to build. Opt-in: one verbose session build
/// over a 5k-node graph writes tens of thousands of lines through the tracing bridge.
pub fn raise_runtime_logging() -> Result<()> {
    crate::runtime::ort_environment()
        .map(|environment| environment.set_log_level(ort::logging::LogLevel::Verbose))
        .map_err(|error| {
            PhotoStyleError::Inference(format!("could not raise ORT log level: {error}"))
        })
}

/// `shapes` pins named inputs to the size the producer feeds them; any other dynamic axis
/// becomes 1, right for a batch, meaningless for a spatial size.
pub fn probe(
    model_path: &Path,
    provider: &str,
    consumer: &'static str,
    shapes: &[(String, Vec<i64>)],
) -> Result<GraphProbe> {
    if !model_path.exists() {
        return Err(PhotoStyleError::NotFound(format!(
            "probe model not found: {}",
            model_path.display()
        )));
    }
    let session_start = Instant::now();
    // The chain never offers "CPU" as an accelerated provider, but the probe
    // accepts it as the baseline for GPU timings.
    let mut session = if provider.eq_ignore_ascii_case("cpu") {
        load_cpu_session_pinned(model_path, consumer, 1)?.0
    } else {
        load_accelerated_session(model_path, consumer, provider)?
    };
    let session_ms = session_start.elapsed().as_millis();

    let mut declared = Vec::new();
    for input in session.inputs().iter() {
        let name = input.name().to_string();
        let element = input
            .dtype()
            .tensor_type()
            .ok_or_else(|| PhotoStyleError::Inference(format!("input '{name}' is not a tensor")))?;
        if element != TensorElementType::Float32 {
            return Err(PhotoStyleError::Inference(format!(
                "input '{name}' is {element:?}; the probe only synthesises f32 inputs"
            )));
        }
        if let Some((_, pinned)) = shapes.iter().find(|(pinned, _)| *pinned == name) {
            declared.push((name, pinned.clone()));
            continue;
        }
        // A dynamic axis reaches here as -1; the producers run these models
        // at one fixed size, so 1 stands in for the batch.
        let shape: Vec<i64> = input
            .dtype()
            .tensor_shape()
            .ok_or_else(|| PhotoStyleError::Inference(format!("input '{name}' has no shape")))?
            .iter()
            .map(|dimension| if *dimension > 0 { *dimension } else { 1 })
            .collect();
        declared.push((name, shape));
    }

    // Three passes over one session: on WebGPU the first run pays the WGSL
    // pipeline compilation for the whole graph; the later runs measure the
    // steady state.
    let mut run_times = [0u128; 3];
    let last_pass = run_times.len() - 1;
    let mut summaries = Vec::new();
    for (pass, slot) in run_times.iter_mut().enumerate() {
        let feeds = synthesised_feeds(&declared)?;
        let run_start = Instant::now();
        let outputs = session
            .run(feeds)
            .map_err(|error| PhotoStyleError::Inference(format!("inference failed: {error}")))?;
        *slot = run_start.elapsed().as_millis();
        if pass < last_pass {
            continue;
        }
        for (name, value) in outputs.iter() {
            let extracted = value
                .try_extract_tensor::<f32>()
                .map(|(shape, values)| (shape.to_vec(), values.to_vec()))
                .or_else(|_| {
                    value
                        .try_extract_tensor::<half::f16>()
                        .map(|(shape, values)| {
                            (shape.to_vec(), values.iter().map(|v| v.to_f32()).collect())
                        })
                });
            match extracted {
                Ok((shape, values)) => summaries.push(statistics(name.to_string(), shape, &values)),
                Err(error) => {
                    return Err(PhotoStyleError::Inference(format!(
                        "output '{name}' is neither f32 nor f16: {error}"
                    )));
                }
            }
        }
    }

    Ok(GraphProbe {
        provider: provider.to_string(),
        session_ms,
        run_ms: run_times[0],
        run2_ms: run_times[1],
        run3_ms: run_times[2],
        inputs: declared,
        outputs: summaries,
    })
}

fn synthesised_feeds(
    declared: &[(String, Vec<i64>)],
) -> Result<Vec<(String, SessionInputValue<'static>)>> {
    declared
        .iter()
        .enumerate()
        .map(|(index, (name, shape))| {
            let elements: usize = shape.iter().map(|dimension| *dimension as usize).product();
            let tensor = Tensor::from_array((shape.clone(), seeded_values(elements, index)))
                .map_err(|error| PhotoStyleError::Inference(format!("input '{name}': {error}")))?;
            Ok((name.clone(), SessionInputValue::from(tensor)))
        })
        .collect()
}
