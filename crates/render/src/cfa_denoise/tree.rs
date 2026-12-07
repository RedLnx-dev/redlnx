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

use crate::operators::demosaic::DemosaicIntent;
use crate::pipeline::LinearImage;
use half::f16;
use ort::value::Tensor;
use rayon::prelude::*;
use redlnx_core::RawLinearFrame;
use std::time::{Duration, Instant};

const TILE: usize = 256;
const BATCH: usize = 8;

/// The model's planar RGB input over the active area from (`left`, `top`),
/// with the black and white levels that map its output back onto the frame.
pub(super) struct ModelInput {
    pub(super) pixels: Vec<f32>,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) white: f32,
    pub(super) black: [f32; 4],
    pub(super) inverse_transform: [f32; 9],
    /// The gain on the model input, divided back out of its output.
    pub(super) gain: f32,
}

#[derive(Clone, Copy)]
pub(super) enum ModelVariant {
    BayerFp16,
    BayerFp32,
    XTransFp16,
    XTransFp32,
}

pub(super) fn preserve_highlight_sample(
    original: f32,
    denoised: f32,
    model_peak: f32,
    sensor_clip: f32,
) -> f32 {
    // A clipped model input cannot recover the sensor value: keep it for
    // highlight recovery and fade the denoiser over the last 5% of either
    // domain, so the protected photosites get no hard boundary.
    let weight = ((1.0 - model_peak) / 0.05)
        .min((sensor_clip - original.max(denoised)) / (sensor_clip * 0.05))
        .clamp(0.0, 1.0);
    if weight <= 0.0 {
        original
    } else if weight >= 1.0 {
        denoised
    } else {
        let weight = weight * weight * (3.0 - 2.0 * weight);
        original + weight * (denoised - original)
    }
}

fn coords(d: usize, tile: usize) -> (Vec<usize>, Vec<(usize, usize)>) {
    let mut positions = vec![0];
    let mut overlaps = vec![];
    // Apple: tiles overlap by an eighth instead of a quarter, a quarter fewer
    // tiles; the output stays within the stored plane's own codec error of the
    // quarter overlap (measured on reference renders).
    let ramp = if cfg!(target_os = "macos") {
        tile / 8
    } else {
        tile / 4
    };
    let mut c = 1;
    let mut start = 0;
    while start + tile < d {
        start = (tile - ramp) * c;
        positions.push(if start + tile >= d { d - tile } else { start });
        let mut lin = ramp;
        let mut zero = 0;
        if start + tile >= d {
            let i = positions.len() - 1;
            zero = positions[i - 1] + tile - lin - positions[i];
            if c == 1 && tile > d / 2 && tile != d {
                lin += zero;
                zero = 0;
            }
        }
        if overlaps.is_empty() {
            overlaps.push((zero, lin));
        }
        overlaps.push((zero, lin));
        c += 1;
    }
    (positions, overlaps)
}
fn mask(
    i: usize,
    position: usize,
    count: usize,
    tile: usize,
    overlap: (usize, usize),
    quantized: bool,
) -> f32 {
    if count == 1 {
        return 1.;
    }
    let (zero, lin) = overlap;
    let ramp = |i: usize| {
        if i < zero {
            0.
        } else if i < zero + lin {
            let value = (i - zero) as f32 / (lin - 1) as f32;
            if quantized {
                f16::from_f32(value).to_f32()
            } else {
                value
            }
        } else {
            1.
        }
    };
    let left = if position > 0 { ramp(i) } else { 1. };
    let right = if position < count - 1 {
        ramp(tile - 1 - i)
    } else {
        1.
    };
    if quantized {
        f16::from_f32(left * right).to_f32()
    } else {
        left * right
    }
}

/// The element type of the model's input and output tensors.
pub(super) trait ModelSample:
    Copy + Default + Send + std::fmt::Debug + ort::value::PrimitiveTensorElementType + 'static
{
    fn as_f32(self) -> f32;
    fn from_f32(value: f32) -> Self;
    /// Fills `dst` with `src` rounded to this type.
    fn pack(dst: &mut [Self], src: &[f32]);
    #[cfg(feature = "gpu")]
    const PACKED_HALF: bool;
    #[cfg(feature = "gpu")]
    fn bytes(samples: &[Self]) -> &[u8];
}

impl ModelSample for f16 {
    #[cfg(feature = "gpu")]
    const PACKED_HALF: bool = true;
    #[cfg(feature = "gpu")]
    fn bytes(samples: &[Self]) -> &[u8] {
        use half::slice::HalfFloatSliceExt;
        bytemuck::cast_slice(samples.reinterpret_cast())
    }
    fn as_f32(self) -> f32 {
        self.to_f32()
    }
    fn from_f32(value: f32) -> Self {
        f16::from_f32(value)
    }
    fn pack(dst: &mut [Self], src: &[f32]) {
        use half::slice::HalfFloatSliceExt;
        dst.convert_from_f32_slice(src);
    }
}

impl ModelSample for f32 {
    #[cfg(feature = "gpu")]
    const PACKED_HALF: bool = false;
    #[cfg(feature = "gpu")]
    fn bytes(samples: &[Self]) -> &[u8] {
        bytemuck::cast_slice(samples)
    }
    fn as_f32(self) -> f32 {
        self
    }
    fn from_f32(value: f32) -> Self {
        value
    }
    fn pack(dst: &mut [Self], src: &[f32]) {
        dst.copy_from_slice(src);
    }
}

pub(super) struct StitchGrid<'a> {
    pub(super) width: usize,
    pub(super) plane: usize,
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) row_overlaps: &'a [(usize, usize)],
    pub(super) column_overlaps: &'a [(usize, usize)],
}

fn pack_batch<T: ModelSample>(
    pixels: &[f32],
    width: usize,
    plane: usize,
    group: &[(usize, usize, usize, usize)],
) -> Vec<T> {
    let tile_elements = 3 * TILE * TILE;
    let mut input = vec![T::default(); BATCH * tile_elements];
    for slot in 0..BATCH {
        let (_, y, _, x) = group[slot.min(group.len() - 1)];
        for channel in 0..3 {
            for dy in 0..TILE {
                let dst = slot * tile_elements + channel * TILE * TILE + dy * TILE;
                let src = channel * plane + (y + dy) * width + x;
                T::pack(&mut input[dst..dst + TILE], &pixels[src..src + TILE]);
            }
        }
    }
    input
}

fn stitch_batch<T: ModelSample>(
    result: &[T],
    group: &[(usize, usize, usize, usize)],
    grid: &StitchGrid<'_>,
    stitched: &mut [f32],
) {
    for (slot, &(yi, y, xi, x)) in group.iter().enumerate() {
        let row_weights: [f32; TILE] = std::array::from_fn(|dy| {
            mask(
                dy,
                yi,
                grid.rows,
                TILE,
                grid.row_overlaps.get(yi).copied().unwrap_or((0, 0)),
                true,
            )
        });
        let column_weights: [f32; TILE] = std::array::from_fn(|dx| {
            mask(
                dx,
                xi,
                grid.columns,
                TILE,
                grid.column_overlaps.get(xi).copied().unwrap_or((0, 0)),
                true,
            )
        });
        for dy in 0..TILE {
            let my = row_weights[dy];
            for dx in 0..TILE {
                let mx = column_weights[dx];
                let weight = f16::from_f32(my * mx).to_f32();
                for channel in 0..3 {
                    let index = channel * grid.plane + (y + dy) * grid.width + x + dx;
                    let value = result
                        [slot * 3 * TILE * TILE + channel * TILE * TILE + dy * TILE + dx]
                        .as_f32()
                        * weight;
                    stitched[index] =
                        f16::from_f32(stitched[index] + f16::from_f32(value).to_f32()).to_f32();
                }
            }
        }
    }
}

enum Stitcher {
    Cpu(Vec<f32>),
    #[cfg(feature = "gpu")]
    Gpu {
        device: super::gpu::Stitch,
        oracle: Option<Vec<f32>>,
        oracle_elapsed: Duration,
    },
}

impl Stitcher {
    fn push<T: ModelSample>(
        &mut self,
        result: &[T],
        group: &[(usize, usize, usize, usize)],
        grid: &StitchGrid<'_>,
        batch_index: usize,
    ) -> Result<(), InferenceError> {
        let expected = BATCH * 3 * TILE * TILE;
        if result.len() != expected {
            return Err(InferenceError::Model(format!(
                "TreeNet batch {batch_index} returned {} samples; expected {expected}",
                result.len()
            )));
        }
        if let Some(index) = result.iter().position(|value| !value.as_f32().is_finite()) {
            return Err(InferenceError::Model(format!(
                "TreeNet batch {batch_index} returned a non-finite sample at index {index}"
            )));
        }

        match self {
            Self::Cpu(stitched) => stitch_batch(result, group, grid, stitched),
            #[cfg(feature = "gpu")]
            Self::Gpu {
                device,
                oracle,
                oracle_elapsed,
            } => {
                device
                    .push(result, group, grid)
                    .map_err(InferenceError::Gpu)?;
                if let Some(oracle) = oracle {
                    let started = Instant::now();
                    stitch_batch(result, group, grid, oracle);
                    *oracle_elapsed += started.elapsed();
                }
            }
        }
        Ok(())
    }

    fn oracle_elapsed(&self) -> Duration {
        match self {
            Self::Cpu(_) => Duration::ZERO,
            #[cfg(feature = "gpu")]
            Self::Gpu { oracle_elapsed, .. } => *oracle_elapsed,
        }
    }

    fn backend(&self) -> &'static str {
        match self {
            Self::Cpu(_) => "cpu",
            #[cfg(feature = "gpu")]
            Self::Gpu { .. } => "gpu",
        }
    }
}

enum InferenceError {
    Model(String),
    #[cfg(feature = "gpu")]
    Gpu(String),
}

impl From<String> for InferenceError {
    fn from(error: String) -> Self {
        Self::Model(error)
    }
}

struct Tiles<'a> {
    pixels: &'a [f32],
    coordinates: &'a [(usize, usize, usize, usize)],
    grid: StitchGrid<'a>,
    condition: f32,
}

#[derive(Default)]
struct Timing {
    model: Duration,
    pack: Duration,
    stitch: Duration,
}

/// Returns false when cancelled.
fn run_ncnn(
    session: &mut crate::ncnn::Session,
    tiles: &Tiles<'_>,
    stitched: &mut Stitcher,
    cancelled: &(dyn Fn() -> bool + Sync),
    timing: &mut Timing,
) -> Result<bool, InferenceError> {
    let grid = &tiles.grid;
    for (index, group) in tiles.coordinates.chunks(BATCH).enumerate() {
        if cancelled() {
            return Ok(false);
        }
        let started = Instant::now();
        let mut input = pack_batch::<f32>(tiles.pixels, grid.width, grid.plane, group);
        timing.pack += started.elapsed();
        let mut result = Vec::with_capacity(BATCH * 3 * TILE * TILE);
        for tile in input.as_chunks_mut::<{ 3 * TILE * TILE }>().0 {
            if cancelled() {
                return Ok(false);
            }
            result.extend(session.infer(tile, 3, TILE, Some(tiles.condition), 3)?);
        }
        let stitch_started = Instant::now();
        timing.model += stitch_started.duration_since(started);
        if cancelled() {
            return Ok(false);
        }
        stitched.push(&result, group, grid, index)?;
        timing.stitch += stitch_started.elapsed();
    }
    Ok(true)
}

/// Runs the ORT batches on a worker thread, so the device starts batch N+1
/// while this thread stitches batch N and packs N+2. The stitcher stays here:
/// its GPU lease cannot leave the thread that took it. Returns false when
/// cancelled.
fn run_ort<T: ModelSample>(
    session: &mut ort::session::Session,
    tiles: &Tiles<'_>,
    stitched: &mut Stitcher,
    cancelled: &(dyn Fn() -> bool + Sync),
    timing: &mut Timing,
) -> Result<bool, InferenceError> {
    let condition = (session.inputs().len() > 1).then(|| T::from_f32(tiles.condition));
    let threads = redlnx_ml::current_cpu_thread_limit();
    std::thread::scope(|scope| {
        let (inputs, queued) = std::sync::mpsc::sync_channel::<Vec<T>>(1);
        let (results, finished) = std::sync::mpsc::sync_channel(1);
        // The same stack, numeric locale and CPU share as the inference thread
        // that calls this.
        let runner = std::thread::Builder::new()
            .name("sensor-denoise-batches".into())
            .stack_size(redlnx_ml::ONNX_INFERENCE_STACK_BYTES)
            .spawn_scoped(scope, move || {
                let run = || {
                    let mut elapsed = Duration::ZERO;
                    for input in queued {
                        let started = Instant::now();
                        let result = run_batch(session, input, condition);
                        elapsed += started.elapsed();
                        if results.send(result).is_err() {
                            break;
                        }
                    }
                    elapsed
                };
                redlnx_ml::with_onnx_numeric_locale(|| match threads {
                    Some(threads) => redlnx_ml::with_cpu_thread_limit(threads, run),
                    None => run(),
                })
            })
            .map_err(|error| InferenceError::Model(format!("spawn TreeNet batches: {error}")))?;
        // Dropping both channel ends here stops the runner after its current batch.
        let outcome = feed(inputs, finished, tiles, stitched, cancelled, timing);
        timing.model = runner
            .join()
            .map_err(|_| InferenceError::Model("TreeNet inference thread panicked".into()))?
            .map_err(|error| InferenceError::Model(format!("TreeNet numeric locale: {error}")))?;
        outcome
    })
}

fn feed<T: ModelSample>(
    inputs: std::sync::mpsc::SyncSender<Vec<T>>,
    finished: std::sync::mpsc::Receiver<Result<ort::value::DynValue, String>>,
    tiles: &Tiles<'_>,
    stitched: &mut Stitcher,
    cancelled: &(dyn Fn() -> bool + Sync),
    timing: &mut Timing,
) -> Result<bool, InferenceError> {
    let grid = &tiles.grid;
    let mut batches = tiles.coordinates.chunks(BATCH).enumerate();
    let mut queued = std::collections::VecDeque::with_capacity(2);
    loop {
        // One batch running and one waiting behind it.
        while queued.len() < 2
            && let Some((index, group)) = batches.next()
        {
            if cancelled() {
                return Ok(false);
            }
            let started = Instant::now();
            let input = pack_batch::<T>(tiles.pixels, grid.width, grid.plane, group);
            timing.pack += started.elapsed();
            if inputs.send(input).is_err() {
                break;
            }
            queued.push_back((index, group));
        }
        let Some((index, group)) = queued.pop_front() else {
            return Ok(true);
        };
        let output = finished
            .recv()
            .map_err(|_| InferenceError::Model("TreeNet inference thread stopped".into()))??;
        if cancelled() {
            return Ok(false);
        }
        let started = Instant::now();
        let (_, result) = output
            .try_extract_tensor::<T>()
            .map_err(|e| e.to_string())?;
        stitched.push(result, group, grid, index)?;
        timing.stitch += started.elapsed();
    }
}

/// The output value leaves the session's borrow, so the caller reads it while
/// the next batch runs.
fn run_batch<T: ModelSample>(
    session: &mut ort::session::Session,
    input: Vec<T>,
    condition: Option<T>,
) -> Result<ort::value::DynValue, String> {
    let tensor = Tensor::from_array(([BATCH, 3, TILE, TILE], input.into_boxed_slice()))
        .map_err(|e| e.to_string())?;
    let mut values = match condition {
        None => session.run(ort::inputs![tensor]),
        Some(condition) => {
            let cond = Tensor::from_array(([BATCH, 1], vec![condition; BATCH].into_boxed_slice()))
                .map_err(|e| e.to_string())?;
            session.run(ort::inputs![tensor, cond])
        }
    }
    .map_err(|e| e.to_string())?;
    let name = values
        .keys()
        .next()
        .ok_or("TreeNet returned no output")?
        .to_owned();
    values
        .remove(name.as_str())
        .ok_or_else(|| "TreeNet output disappeared".into())
}

struct Inference<'a> {
    prepared: &'a ModelInput,
    frame: &'a RawLinearFrame,
    white: f32,
    iso: u32,
    variant: ModelVariant,
}

/// The model's own camera RGB on the frame's scale, `white` being the frame's
/// sensor white level.
pub(super) fn infer(
    session: &mut super::Engine<'_>,
    prepared: &ModelInput,
    frame: &RawLinearFrame,
    white: f32,
    iso: u32,
    variant: ModelVariant,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<super::ModelPixels>, String> {
    let request = Inference {
        prepared,
        frame,
        white,
        iso,
        variant,
    };
    let result = infer_inner(session, &request, cancelled, true);
    #[cfg(feature = "gpu")]
    let result = match result {
        Err(InferenceError::Gpu(error))
            if !cancelled() && !crate::nr_execution::sensor_stitch_audit_enabled() =>
        {
            tracing::warn!(%error, "TreeNet GPU stitch failed; restarting with CPU stitch");
            infer_inner(session, &request, cancelled, false)
        }
        result => result,
    };
    result.map_err(|error| match error {
        InferenceError::Model(error) => error,
        #[cfg(feature = "gpu")]
        InferenceError::Gpu(error) => error,
    })
}

fn infer_inner(
    session: &mut super::Engine<'_>,
    request: &Inference<'_>,
    cancelled: &(dyn Fn() -> bool + Sync),
    use_gpu: bool,
) -> Result<Option<super::ModelPixels>, InferenceError> {
    let preparation_started = Instant::now();
    let Inference {
        prepared,
        frame,
        white,
        iso,
        variant,
    } = *request;
    let bayer = matches!(variant, ModelVariant::BayerFp16 | ModelVariant::BayerFp32);
    let fp32 = matches!(variant, ModelVariant::BayerFp32 | ModelVariant::XTransFp32);
    let (w, h) = (prepared.width, prepared.height);
    if w < TILE || h < TILE {
        return Err(InferenceError::Model(
            "TreeNet requires a sensor image of at least 256 pixels per side".into(),
        ));
    }
    let plane = w * h;
    let (ys, yo) = coords(h, TILE);
    let (xs, xo) = coords(w, TILE);
    let coordinates: Vec<_> = ys
        .iter()
        .enumerate()
        .flat_map(|(yi, &y)| xs.iter().enumerate().map(move |(xi, &x)| (yi, y, xi, x)))
        .collect();
    #[cfg(feature = "gpu")]
    let gpu = if use_gpu {
        match super::gpu::Stitch::new(w as u32, h as u32, cancelled) {
            Ok(stitch) => Some(stitch),
            Err(error) => {
                if crate::nr_execution::sensor_stitch_audit_enabled() {
                    return Err(InferenceError::Model(error));
                }
                redlnx_common::trace_event!(
                    "treenet_gpu_stitch_unavailable",
                    "error={}",
                    redlnx_common::trace::quoted(&error.to_string())
                );
                None
            }
        }
    } else {
        None
    };
    #[cfg(not(feature = "gpu"))]
    let _ = use_gpu;
    if cancelled() {
        return Ok(None);
    }
    #[cfg(feature = "gpu")]
    let mut stitched = gpu.map_or_else(
        || Stitcher::Cpu(vec![0f32; 3 * plane]),
        |device| Stitcher::Gpu {
            device,
            oracle: crate::nr_execution::sensor_stitch_audit_enabled()
                .then(|| vec![0f32; 3 * plane]),
            oracle_elapsed: Duration::ZERO,
        },
    );
    #[cfg(not(feature = "gpu"))]
    let mut stitched = Stitcher::Cpu(vec![0f32; 3 * plane]);
    let tiles = Tiles {
        pixels: &prepared.pixels,
        coordinates: &coordinates,
        grid: StitchGrid {
            width: w,
            plane,
            rows: ys.len(),
            columns: xs.len(),
            row_overlaps: &yo,
            column_overlaps: &xo,
        },
        condition: if bayer {
            iso.min(65535) as f32 / 6400.
        } else {
            0.
        },
    };
    let preparation_elapsed = preparation_started.elapsed();
    let loop_started = Instant::now();
    let mut timing = Timing::default();
    let completed = match session {
        super::Engine::Ncnn(session) => {
            run_ncnn(session, &tiles, &mut stitched, cancelled, &mut timing)?
        }
        super::Engine::Ort(session) if fp32 => {
            run_ort::<f32>(session, &tiles, &mut stitched, cancelled, &mut timing)?
        }
        super::Engine::Ort(session) => {
            run_ort::<f16>(session, &tiles, &mut stitched, cancelled, &mut timing)?
        }
    };
    if !completed {
        return Ok(None);
    }
    redlnx_common::trace_event!(
        "treenet_tile_stages_completed",
        "backend={} batches={} tensor_prepare_ms={} loop_ms={} model_ms={} pack_ms={} stitch_ms={} oracle_stitch_ms={}",
        stitched.backend(),
        coordinates.len().div_ceil(BATCH),
        preparation_elapsed.as_millis(),
        loop_started.elapsed().as_millis(),
        timing.model.as_millis(),
        timing.pack.as_millis(),
        timing
            .stitch
            .saturating_sub(stitched.oracle_elapsed())
            .as_millis(),
        stitched.oracle_elapsed().as_millis()
    );
    let rebuild_started = Instant::now();
    let mapping = camera_mapping(prepared, bayer, white);
    let stitched = match stitched {
        #[cfg(feature = "gpu")]
        Stitcher::Gpu { device, oracle, .. } => {
            if cancelled() {
                return Ok(None);
            }
            #[cfg(feature = "render-audit")]
            if let Some(oracle) = &oracle {
                device.audit(oracle)?;
            }
            let rgb = device
                .camera_rgb(frame, prepared, mapping.0, mapping.1)
                .map_err(InferenceError::Gpu)?;
            redlnx_common::trace_event!(
                "treenet_camera_rgb_completed",
                "backend={} rebuild_ms={}",
                "gpu",
                rebuild_started.elapsed().as_millis()
            );
            #[cfg(feature = "render-audit")]
            if let Some(oracle) = &oracle {
                let expected = camera_rgb(oracle, frame, prepared, mapping);
                let actual = super::gpu::download_rgb(&rgb, expected.pixels.len())
                    .map_err(InferenceError::Gpu)?;
                // f16 on both sides: one f16 step below 2 where the f32 sums
                // round across a half boundary; the device may flush subnormals.
                crate::nr_execution::audit_sensor_samples(
                    "camera-rgb",
                    actual
                        .iter()
                        .flatten()
                        .copied()
                        .zip(expected.pixels.iter().flatten().copied()),
                    1e-3,
                )?;
            }
            #[cfg(not(feature = "render-audit"))]
            let _ = oracle;
            if cancelled() {
                return Ok(None);
            }
            return Ok(Some(super::ModelPixels::Device(rgb)));
        }
        Stitcher::Cpu(stitched) => stitched,
    };
    let rgb = camera_rgb(&stitched, frame, prepared, mapping);
    redlnx_common::trace_event!(
        "treenet_camera_rgb_completed",
        "backend={} rebuild_ms={}",
        "cpu",
        rebuild_started.elapsed().as_millis()
    );
    Ok(Some(super::ModelPixels::Host(rgb)))
}

/// The model output to camera RGB on the frame's scale: the matrix back to
/// camera RGB, applied before a [0, 1] clamp, and each channel's scale after
/// it, `(raw - black) / white` to `(raw - black) / (white - black)` with the
/// model black equal to the frame black of that colour (X-Trans: also the
/// input gain divided out).
fn camera_mapping(prepared: &ModelInput, bayer: bool, white: f32) -> ([f32; 9], [f32; 3]) {
    if bayer {
        let scale = std::array::from_fn(|c| {
            (prepared.white - prepared.black[c]) / (white - prepared.black[c])
        });
        (prepared.inverse_transform, scale)
    } else {
        let scale = prepared.white / (prepared.gain * (prepared.white - prepared.black[0]));
        ([1., 0., 0., 0., 1., 0., 0., 0., 1.], [scale; 3])
    }
}

/// TreeNet's stride-2 checkerboard at (x, y) of the stitched planes, as
/// `model_rgb` in gpu.wgsl removes it.
fn checkerboard(stitched: &[f32], (w, h): (usize, usize), x: usize, y: usize) -> [f32; 3] {
    const K: [f32; 5] = [0.125, 0.25, 0.25, 0.25, 0.125];
    let sign = |v: isize| if v & 1 == 1 { -1.0 } else { 1.0 };
    let (mut rows, mut cols, mut diag) = ([0f32; 3], [0f32; 3], [0f32; 3]);
    for dy in -2..=2isize {
        let sy = y as isize + dy;
        let cy = sy.clamp(0, h as isize - 1) as usize;
        for dx in -2..=2isize {
            let sx = x as isize + dx;
            let cx = sx.clamp(0, w as isize - 1) as usize;
            let k = K[(dy + 2) as usize] * K[(dx + 2) as usize];
            for c in 0..3 {
                let v = k * stitched[c * w * h + cy * w + cx];
                rows[c] += sign(sy) * v;
                cols[c] += sign(sx) * v;
                diag[c] += sign(sy) * sign(sx) * v;
            }
        }
    }
    let (ry, rx) = (sign(y as isize), sign(x as isize));
    std::array::from_fn(|c| ry * rows[c] + rx * cols[c] + ry * rx * diag[c])
}

/// The CPU arm of `gpu::Stitch::camera_rgb`: frame-sized, each value rounded
/// to f16 as the device packs it, -1 where the model input does not reach.
fn camera_rgb(
    stitched: &[f32],
    frame: &RawLinearFrame,
    prepared: &ModelInput,
    (matrix, scale): ([f32; 9], [f32; 3]),
) -> LinearImage {
    let (w, h) = (prepared.width, prepared.height);
    let plane = w * h;
    let (ox, oy) = frame.crop_offset();
    let mut pixels = vec![[-1f32, 0., 0.]; frame.width * frame.height];
    pixels
        .par_chunks_mut(frame.width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, pixel) in row.iter_mut().enumerate() {
                let (ax, ay) = (x + ox, y + oy);
                if ax < prepared.left
                    || ay < prepared.top
                    || ax >= prepared.left + w
                    || ay >= prepared.top + h
                {
                    continue;
                }
                let (mx, my) = (ax - prepared.left, ay - prepared.top);
                let index = my * w + mx;
                let grid = checkerboard(stitched, (w, h), mx, my);
                let s = [0, 1, 2].map(|k| stitched[k * plane + index] - grid[k]);
                *pixel = std::array::from_fn(|c| {
                    let v =
                        matrix[c * 3] * s[0] + matrix[c * 3 + 1] * s[1] + matrix[c * 3 + 2] * s[2];
                    f16::from_f32(v.clamp(0., 1.) * scale[c]).to_f32()
                });
            }
        });
    LinearImage {
        width: frame.width as u32,
        height: frame.height as u32,
        pixels,
    }
}

fn invert3(m: &[f64; 9]) -> Option<[f64; 9]> {
    let d = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6]);
    if !d.is_finite() || d.abs() < 1e-15 {
        return None;
    }
    Some([
        (m[4] * m[8] - m[5] * m[7]) / d,
        (m[2] * m[7] - m[1] * m[8]) / d,
        (m[1] * m[5] - m[2] * m[4]) / d,
        (m[5] * m[6] - m[3] * m[8]) / d,
        (m[0] * m[8] - m[2] * m[6]) / d,
        (m[2] * m[3] - m[0] * m[5]) / d,
        (m[3] * m[7] - m[4] * m[6]) / d,
        (m[1] * m[6] - m[0] * m[7]) / d,
        (m[0] * m[4] - m[1] * m[3]) / d,
    ])
}

/// RawForge's Bayer colour mosaic and Malvar-He-Cutler demosaic (kernels from
/// colour-demosaicing, BSD-3-Clause) over the active CFA plane `samples`:
/// `(width, height)` from the red site at `(dx, dy)`, each quad site (R, G1,
/// G2, B) multiplied by its scale, planar RGB in [0, 1].
fn bayer_planes(
    samples: &[f32],
    stride: usize,
    (dx, dy): (usize, usize),
    (width, height): (usize, usize),
    t: &[f64; 9],
    scales: &[f32; 4],
) -> Vec<f32> {
    let mut quads = vec![0f64; width * height];
    quads
        .par_chunks_mut(2 * width)
        .enumerate()
        .for_each(|(row, out)| {
            let y = 2 * row + dy;
            for x in (0..width).step_by(2) {
                let at = y * stride + x + dx;
                let site = |offset: usize, index: usize| (samples[offset] * scales[index]) as f64;
                let (r, g1) = (site(at, 0), site(at + 1, 1));
                let (g2, b) = (site(at + stride, 2), site(at + stride + 1, 3));
                let g = (g1 + g2) / 2.0;
                out[x] = t[0] * r + t[1] * g + t[2] * b;
                out[x + 1] = t[3] * r + t[4] * g1 + t[5] * b;
                out[width + x] = t[3] * r + t[4] * g2 + t[5] * b;
                out[width + x + 1] = t[6] * r + t[7] * g + t[8] * b;
            }
        });
    const KG: [f64; 25] = [
        0., 0., -1., 0., 0., 0., 0., 2., 0., 0., -1., 2., 4., 2., -1., 0., 0., 2., 0., 0., 0., 0.,
        -1., 0., 0.,
    ];
    const KR: [f64; 25] = [
        0., 0., 0.5, 0., 0., 0., -1., 0., -1., 0., -1., 4., 5., 4., -1., 0., -1., 0., -1., 0., 0.,
        0., 0.5, 0., 0.,
    ];
    const KB: [f64; 25] = [
        0., 0., -1.5, 0., 0., 0., 2., 0., 2., 0., -1.5, 0., 6., 0., -1.5, 0., 2., 0., 2., 0., 0.,
        0., -1.5, 0., 0.,
    ];
    let mirror = |v: isize, n: usize| -> usize {
        let n = n as isize;
        (if v < 0 {
            -v - 1
        } else if v >= n {
            2 * n - 1 - v
        } else {
            v
        }) as usize
    };
    let convolve = |x: usize, y: usize, kernel: &[f64; 25], transpose: bool| {
        let mut sum = 0.0;
        for j in 0..5 {
            let row = mirror(y as isize + j as isize - 2, height) * width;
            for i in 0..5 {
                let k = kernel[if transpose { i * 5 + j } else { j * 5 + i }];
                if k != 0.0 {
                    sum += quads[row + mirror(x as isize + i as isize - 2, width)] * k;
                }
            }
        }
        sum / 8.0
    };
    let plane = width * height;
    let mut rgb = vec![0f32; 3 * plane];
    let (red_plane, rest) = rgb.split_at_mut(plane);
    let (green_plane, blue_plane) = rest.split_at_mut(plane);
    red_plane
        .par_chunks_mut(width)
        .zip(green_plane.par_chunks_mut(width))
        .zip(blue_plane.par_chunks_mut(width))
        .enumerate()
        .for_each(|(y, ((r, g), b))| {
            for x in 0..width {
                let q = quads[y * width + x];
                let red = y % 2 == 0 && x % 2 == 0;
                let blue = y % 2 == 1 && x % 2 == 1;
                let (rv, gv, bv) = if red {
                    (q, convolve(x, y, &KG, false), convolve(x, y, &KB, false))
                } else if blue {
                    (convolve(x, y, &KB, false), convolve(x, y, &KG, false), q)
                } else {
                    (
                        convolve(x, y, &KR, y % 2 == 1),
                        q,
                        convolve(x, y, &KR, y % 2 == 0),
                    )
                };
                r[x] = rv.clamp(0., 1.) as f32;
                g[x] = gv.clamp(0., 1.) as f32;
                b[x] = bv.clamp(0., 1.) as f32;
            }
        });
    rgb
}

/// TreeNet Bayer input from the decoded frame, RawForge's contract without a
/// second read of the RAW: each site already holds `(raw - black) / (white -
/// black)` with its own black, so the model levels below map the output back
/// onto the frame's scale unchanged. Rec.2020 from XYZ times the camera's
/// daylight camera-from-XYZ inverse gives the colour mosaic.
pub(super) fn bayer_input(
    frame: &RawLinearFrame,
    dng: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<ModelInput>, String> {
    let started = Instant::now();
    let (black, white) = frame
        .sensor_levels()
        .ok_or("AI denoise requires the sensor black and white levels")?;
    let cfa = frame.cfa().ok_or("missing CFA")?;
    let (dx, dy) = [(0, 0), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .find(|&(x, y)| cfa.color_at(y, x) == 0)
        .ok_or("Bayer CFA without a red site")?;
    let width = frame.width.saturating_sub(2 * dx) & !1;
    let height = frame.height.saturating_sub(2 * dy) & !1;
    if width < TILE || height < TILE {
        return Err("TreeNet requires a sensor image of at least 256 pixels per side".into());
    }
    let camera = frame
        .xyz_to_cam_daylight()
        .ok_or("RAW has no usable camera colour matrix for model preprocessing")?;
    let camera: [f64; 9] = std::array::from_fn(|i| camera[i / 3][i % 3] as f64);
    let inverse =
        invert3(&camera).ok_or("RAW has no usable camera colour matrix for model preprocessing")?;
    const REC2020_FROM_XYZ: [f64; 9] = [
        1.71666343,
        -0.35567332,
        -0.25336809,
        -0.66667384,
        1.61645574,
        0.0157683,
        0.01764248,
        -0.04277698,
        0.94224328,
    ];
    let transform: [f64; 9] = std::array::from_fn(|i| {
        (0..3)
            .map(|k| REC2020_FROM_XYZ[i / 3 * 3 + k] * inverse[k * 3 + i % 3])
            .sum()
    });
    let inverse_transform = invert3(&transform).ok_or("singular TreeNet colour transform")?;
    let (crop_x, crop_y) = frame.crop_offset();
    let (left, top) = (crop_x + dx, crop_y + dy);
    // The model was trained on LibRaw's scale: a DNG's own WhiteLevel, which
    // is also the frame's, else the converter's full scale above the
    // saturation white rawler knows for the camera.
    let full_scale = if dng {
        white
    } else {
        [4095.0, 16383.0, 65535.0]
            .into_iter()
            .find(|&level| level >= white)
            .unwrap_or(white)
    };
    // Per quad site (R, G1, G2, B): its frame black, which is the model black
    // of its RawForge channel (R, G1, B, G2), and the rescale to full scale.
    let mut model_black = [0f32; 4];
    let mut scales = [0f32; 4];
    for (site, channel) in [0, 1, 3, 2].into_iter().enumerate() {
        let site_black = black[((top + site / 2) % 2) * 2 + (left + site % 2) % 2];
        model_black[channel] = site_black;
        scales[site] = (white - site_black) / (full_scale - site_black);
    }
    if cancelled() {
        return Ok(None);
    }
    #[cfg(feature = "gpu")]
    let accelerated = {
        let mut constants = [0f32; 13];
        constants[..9].copy_from_slice(&transform.map(|v| v as f32));
        constants[9..].copy_from_slice(&scales);
        match super::gpu::bayer_input(frame, &constants, (dx, dy), (width, height), cancelled) {
            Ok(pixels) => Some(pixels),
            Err(error) => {
                if cancelled() {
                    return Ok(None);
                }
                if crate::nr_execution::sensor_stitch_audit_enabled() {
                    return Err(error);
                }
                redlnx_common::trace_event!(
                    "treenet_bayer_gpu_preparation",
                    "error={}",
                    redlnx_common::trace::quoted(&error.to_string())
                );
                None
            }
        }
    };
    #[cfg(not(feature = "gpu"))]
    let accelerated: Option<Vec<f32>> = None;
    let backend = if accelerated.is_some() { "gpu" } else { "cpu" };
    let pixels = match accelerated {
        Some(pixels) => pixels,
        None => {
            let samples = crate::operators::demosaic::input::active_cfa(frame);
            bayer_planes(
                &samples,
                frame.width,
                (dx, dy),
                (width, height),
                &transform,
                &scales,
            )
        }
    };
    if cancelled() {
        return Ok(None);
    }
    if !pixels.iter().all(|value| value.is_finite()) {
        return Err("non-finite model input".into());
    }
    redlnx_common::trace_event!(
        "treenet_bayer_input_prepared",
        "backend={} prepare_ms={}",
        backend,
        started.elapsed().as_millis()
    );
    Ok(Some(ModelInput {
        pixels,
        width,
        height,
        left,
        top,
        white: full_scale,
        black: model_black,
        inverse_transform: inverse_transform.map(|v| v as f32),
        gain: 1.0,
    }))
}

/// The as-shot multipliers relative to green; none when the RAW has no usable ones.
pub(super) fn white_balance(frame: &RawLinearFrame) -> [f32; 3] {
    let c = frame.wb_coeffs();
    let balance = [c[0] / c[1], 1.0, c[2] / c[1]];
    if balance.iter().all(|m| m.is_finite() && *m > 0.0) {
        balance
    } else {
        [1.0; 3]
    }
}

/// TreeNet X-Trans input: camera RGB without white balance, from RedLnx's
/// Markesteijn (`XtransDt1`) run on the white-balanced CFA, planar,
/// `(raw - black) / white` (RawForge/LibRaw convention). Demosaicking the
/// balanced CFA leaves far less false colour, which the model would keep as
/// signal; the balance is divided back out. `gain` scales the input
/// (`super::xtrans_input_gain`); the output divides it out.
pub(super) fn xtrans_input(
    frame: &RawLinearFrame,
    gain: f32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<ModelInput>, String> {
    let (black, white) = frame
        .sensor_levels()
        .ok_or("AI denoise requires the sensor black and white levels")?;
    if white <= black[0] {
        return Err("AI denoise sensor white level is not above black".into());
    }
    let scale = (white - black[0]) / white * gain;
    #[cfg(feature = "gpu")]
    let accelerated = match super::gpu::xtrans_input(frame, scale, cancelled) {
        Ok(result) => Some(result),
        Err(error) => {
            if cancelled() {
                return Ok(None);
            }
            if crate::nr_execution::sensor_stitch_audit_enabled() {
                return Err(error);
            }
            redlnx_common::trace_event!(
                "treenet_gpu_preparation_unavailable",
                "error={}",
                redlnx_common::trace::quoted(&error.to_string())
            );
            None
        }
    };
    #[cfg(not(feature = "gpu"))]
    let accelerated: Option<(Vec<f32>, u128, u128)> = None;
    let (pixels, backend, demosaic_us, convert_us) = match accelerated {
        Some((pixels, demosaic_us, convert_us)) => (pixels, "gpu", demosaic_us, convert_us),
        None => {
            let started = Instant::now();
            // The device arm's Markesteijn on the white-balanced CFA. The CPU
            // demosaic clips its input at 1, where the device does not: that
            // only reaches highlights the blend takes from the demosaic.
            let balance = white_balance(frame);
            let cfa = frame.cfa().ok_or("missing CFA")?;
            let samples: Vec<f32> = frame
                .active_samples()
                .into_par_iter()
                .enumerate()
                .map(|(i, v)| {
                    v.clamp(0., 1.) * balance[cfa.color_at(i / frame.width, i % frame.width)]
                })
                .collect();
            let mut balanced = frame.clone();
            if !balanced.replace_active_samples(&samples) {
                return Err("X-Trans balanced input has the wrong extent".into());
            }
            let Some(image) = crate::operators::demosaic::demosaic_to_camera_linear_cancellable(
                &balanced,
                DemosaicIntent::Reference,
                None,
                cancelled,
            )
            .map_err(|error| error.to_string())?
            else {
                return Ok(None);
            };
            let demosaic_us = started.elapsed().as_micros();
            if cancelled() {
                return Ok(None);
            }
            let started = Instant::now();
            let plane = frame.width * frame.height;
            if image.pixels.len() != plane {
                return Err("X-Trans demosaic returned an unexpected extent".into());
            }
            let mut pixels = vec![0f32; 3 * plane];
            pixels
                .par_chunks_mut(plane)
                .enumerate()
                .for_each(|(channel, out)| {
                    for (value, rgb) in out.iter_mut().zip(&image.pixels) {
                        *value = (rgb[channel] * scale / balance[channel]).clamp(0., 1.);
                    }
                });
            (pixels, "cpu", demosaic_us, started.elapsed().as_micros())
        }
    };
    if cancelled() {
        return Ok(None);
    }
    if !pixels.iter().all(|value| value.is_finite()) {
        return Err("non-finite model input".into());
    }
    let (left, top) = frame.crop_offset();
    redlnx_common::trace_event!(
        "treenet_xtrans_input",
        "backend={} purpose={} demosaic_ms={} convert_ms={} prepare_ms={}",
        backend,
        "model-input-original-cfa",
        demosaic_us / 1000,
        convert_us / 1000,
        (demosaic_us + convert_us) / 1000
    );
    Ok(Some(ModelInput {
        pixels,
        width: frame.width,
        height: frame.height,
        left,
        top,
        white,
        black,
        inverse_transform: [0.; 9],
        gain,
    }))
}

#[cfg(test)]
mod tests {
    use super::preserve_highlight_sample;

    #[test]
    fn model_clipping_preserves_original_highlights_at_every_amount() {
        for original in [0.75_f32, 0.976_372, 1.0, 1.125] {
            let output = preserve_highlight_sample(original, 0.392, 1.0, 0.987);
            assert_eq!(output.to_bits(), original.to_bits());
            for amount in [0.01, 0.5, 1.0] {
                assert_eq!(
                    (original + amount * (output - original)).to_bits(),
                    original.to_bits()
                );
            }
        }
        // A sensor plateau can sit below the nominal white level even when
        // the model's colour transform does not itself reach the RGB ceiling.
        assert_eq!(
            preserve_highlight_sample(0.976_372, 0.7, 0.8, 0.97),
            0.976_372
        );
        // A new model-generated peak must not replace a lower sensor plateau
        // and move the downstream saturation detector back to the nominal rail.
        assert_eq!(preserve_highlight_sample(0.95, 1.0, 0.8, 0.97), 0.95);
    }

    #[test]
    fn highlight_protection_keeps_valid_denoise_and_a_continuous_transition() {
        let denoised = 0.123_456_7_f32;
        assert_eq!(
            preserve_highlight_sample(0.2, denoised, 0.4, 0.987).to_bits(),
            denoised.to_bits()
        );
        let mut previous = denoised;
        for step in 0..=1000 {
            let peak = 0.94 + step as f32 * 0.000_07;
            let value = preserve_highlight_sample(0.7, denoised, peak, 0.987);
            assert!(value.is_finite() && value >= previous && value <= 0.7);
            assert!((value - previous).abs() < 0.002);
            previous = value;
        }
        assert_eq!(previous, 0.7);
    }
}
