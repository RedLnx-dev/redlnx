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

//! TreeNet and Ansel operate before the shared RAW development pipeline.
//! Ansel's collateral stores its unmixed sensor plane, TreeNet's the model's
//! own camera RGB, each with its own identity.
use crate::denoise_plane::{self, DenoisePlaneCodec, PendingDenoiseCollateral};
use crate::nr_execution::NrProvider;
use crate::operators::ai_denoise_provider::{
    self as provider, CapabilityShape, ProviderSessionCache, RunError,
};
use crate::pipeline::{LinearImage, RenderContext};
use redlnx_common::AiDenoiseModel;
use redlnx_core::RawLinearFrame;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Sensor denoise inferences running now, in any thread: an export tells the
/// user while its photos pay for one.
static INFERENCES: Mutex<usize> = Mutex::new(0);
static INFERENCES_CHANGED: Condvar = Condvar::new();

/// One inference, counted until dropped.
struct Inference;

impl Inference {
    fn start() -> Self {
        *INFERENCES.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        INFERENCES_CHANGED.notify_all();
        Self
    }
}

impl Drop for Inference {
    fn drop(&mut self) {
        *INFERENCES.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        INFERENCES_CHANGED.notify_all();
    }
}

/// Whether a sensor denoise inference runs now.
pub fn inference_running() -> bool {
    *INFERENCES.lock().unwrap_or_else(|e| e.into_inner()) > 0
}

/// [`inference_running`] once it differs from `running`, or after `timeout`.
pub fn wait_inference_change(running: bool, timeout: std::time::Duration) -> bool {
    let count = INFERENCES.lock().unwrap_or_else(|e| e.into_inner());
    let (count, _) = INFERENCES_CHANGED
        .wait_timeout_while(count, timeout, |count| (*count > 0) == running)
        .unwrap_or_else(|e| e.into_inner());
    *count > 0
}

mod ansel;
#[cfg(feature = "gpu")]
mod gpu;
mod identity;
mod tree;

#[cfg(feature = "gpu")]
pub(crate) use gpu::{blend_rgb_resident, warm};

pub(super) enum Engine<'a> {
    Ort(&'a mut ort::session::Session),
    Ncnn(&'a mut crate::ncnn::Session),
}

pub(crate) fn active(ctx: &RenderContext, strength: f32) -> bool {
    strength > 0.0
        && matches!(
            ctx.nr_model,
            Some(AiDenoiseModel::TreeNet | AiDenoiseModel::Ansel)
        )
}

pub(crate) struct Prepared {
    /// The frame with the denoised samples; none when `rgb` stands in for it.
    pub frame: Option<RawLinearFrame>,
    pub pending: Option<Arc<PendingDenoiseCollateral>>,
    /// TreeNet's own RGB, when the caller blends it over its demosaic of the
    /// original frame instead of demosaicking a re-mosaicked one.
    pub rgb: Option<Arc<ModelRgb>>,
}

/// TreeNet's camera RGB on the frame's scale (frame-sized, f16 values, R < 0
/// where the model input does not reach), with what its blend over a demosaic
/// needs: the NR strength, each colour's sensor clip and the X-Trans gain fade
/// (`highlight` of `prepare`, 0 = none).
pub(crate) struct ModelRgb {
    /// The collateral key; the device copy is parked under it.
    key: String,
    /// The pixels as the collateral holds them. None only after an inference
    /// without a collateral store, whose pixels are `device`.
    host: Option<Arc<LinearImage>>,
    /// A fresh inference's device copy, `gpu.wgsl` `model_rgb`'s packing.
    #[cfg(feature = "gpu")]
    device: Option<wgpu::Buffer>,
    pub width: u32,
    pub height: u32,
    pub strength: f32,
    pub clips: [f32; 3],
    pub fade: f32,
}

impl ModelRgb {
    /// The pixels on the host; a device-only copy is read back.
    fn host_pixels(&self) -> Result<std::borrow::Cow<'_, [[f32; 3]]>, String> {
        if let Some(host) = &self.host {
            return Ok(std::borrow::Cow::Borrowed(&host.pixels));
        }
        #[cfg(feature = "gpu")]
        if let Some(device) = &self.device {
            let len = self.width as usize * self.height as usize;
            return gpu::download_rgb(device, len).map(std::borrow::Cow::Owned);
        }
        Err("TreeNet camera RGB is missing".into())
    }
}

/// TreeNet's camera RGB as an inference leaves it.
pub(super) enum ModelPixels {
    /// On the device that computed it, packed as `ModelRgb::device`.
    #[cfg(feature = "gpu")]
    Device(wgpu::Buffer),
    /// On the host, from the CPU stitch.
    Host(LinearImage),
}

thread_local! {
    static MODEL_RGB: std::cell::RefCell<Option<Arc<ModelRgb>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `render` with `rgb` offered to the demosaic it reaches on this thread;
/// whatever is left of the offer is withdrawn after it, also on a panic.
pub(crate) fn with_model_rgb<R>(rgb: Option<Arc<ModelRgb>>, render: impl FnOnce() -> R) -> R {
    struct Withdraw;
    impl Drop for Withdraw {
        fn drop(&mut self) {
            MODEL_RGB.with(|cell| cell.borrow_mut().take());
        }
    }
    MODEL_RGB.with(|cell| *cell.borrow_mut() = rgb);
    let _withdraw = Withdraw;
    render()
}

pub(crate) fn offered_model_rgb() -> Option<Arc<ModelRgb>> {
    MODEL_RGB.with(|cell| cell.borrow().clone())
}

pub(crate) fn take_model_rgb() -> Option<Arc<ModelRgb>> {
    MODEL_RGB.with(|cell| cell.borrow_mut().take())
}

/// The CPU arm of `gpu::blend_rgb_resident`, for a demosaic the export stage
/// did not run. A reduced demosaic gets the model RGB resized to it.
pub(crate) fn blend_model_rgb(image: &mut LinearImage, rgb: &ModelRgb) -> Result<(), String> {
    use rayon::prelude::*;
    let pixels = rgb.host_pixels()?;
    let model = if (image.width, image.height) == (rgb.width, rgb.height) {
        pixels
    } else {
        std::borrow::Cow::Owned(crate::pipeline::resize_pixels(
            &pixels,
            rgb.width as usize,
            rgb.height as usize,
            image.width as usize,
            image.height as usize,
        ))
    };
    image
        .pixels
        .par_iter_mut()
        .zip(model.par_iter())
        .for_each(|(value, denoised)| {
            if denoised[0] < 0.0 {
                return;
            }
            let mut w = (0..3)
                .map(|c| (rgb.clips[c] - value[c].max(denoised[c])) / (rgb.clips[c] * 0.05))
                .fold(f32::INFINITY, f32::min)
                .clamp(0.0, 1.0);
            if rgb.fade > 0.0 {
                let gained = value[0].max(value[1]).max(value[2]) * rgb.fade;
                w = w.min(((0.9 - gained) / 0.2).clamp(0.0, 1.0));
            }
            let w = w * w * (3.0 - 2.0 * w) * rgb.strength;
            for c in 0..3 {
                value[c] += w * (denoised[c] - value[c]);
            }
        });
    Ok(())
}

fn treenet_plain(bayer: bool) -> &'static str {
    if bayer {
        "treenet-bayer.onnx"
    } else {
        "treenet-xtrans.onnx"
    }
}

/// MIGraphX serves this sensor's plain TreeNet graph in this process. Its
/// verdict needs the plan's core loaded, as TensorRT-RTX's does.
fn migraphx_serves(
    ctx: &RenderContext,
    plan: &crate::nr_execution::NrExecutionPlan,
    directory: &Path,
    bayer: bool,
) -> bool {
    ctx.nr_model == Some(AiDenoiseModel::TreeNet)
        && plan.providers.contains(&NrProvider::MiGraphX)
        && crate::operators::ai_denoise_provider::ensure_runtime_initialized(plan).is_ok()
        && redlnx_ml::migraphx::serves(&directory.join(treenet_plain(bayer)))
}

/// The chain's graph, and the plain graph CoreML runs ahead of it when the
/// chain's is an FP32 lift.
fn model_path(ctx: &RenderContext, bayer: bool) -> Result<(PathBuf, Option<PathBuf>), String> {
    let plan = ctx
        .nr_plan
        .as_deref()
        .ok_or("AI denoise runtime is unavailable")?;
    let directory = plan
        .models
        .linear
        .as_deref()
        .or(plan.models.bayer.as_deref())
        .and_then(Path::parent)
        .ok_or("AI denoise models are unavailable")?;
    // WebGPU's FP16 TreeNet returns non-finite tiles, so it runs FP32 graphs;
    // a chain that only falls back to WebGPU keeps the FP16 Bayer graph its
    // first provider was validated on. CUDA graphs use ORT's
    // SkipLayerNormalization, absent from the DirectML/CoreML FP16 graphs.
    // MIGraphX joins once it compiled the plain graph at rest.
    let migraphx = migraphx_serves(ctx, plan, directory, bayer);
    let first = plan.providers.iter().find(|provider| {
        **provider != NrProvider::NcnnVulkan && (**provider != NrProvider::MiGraphX || migraphx)
    });
    let webgpu_first = first == Some(&NrProvider::WebGpu);
    let cuda_first = first == Some(&NrProvider::Cuda);
    // TensorRT-RTX runs the plain TreeNet graphs in CUDA's place once their
    // engine is compiled. Its key names the loaded core, so the plan's core is
    // committed first: the NR worker reaches its first photo before any Run.
    let tensorrt_rtx = |name: &str| {
        crate::operators::ai_denoise_provider::ensure_runtime_initialized(plan).is_ok()
            && redlnx_ml::tensorrt_rtx::serves(&directory.join(name))
    };
    let name = match ctx.nr_model {
        Some(AiDenoiseModel::TreeNet) if first == Some(&NrProvider::MiGraphX) => {
            treenet_plain(bayer)
        }
        Some(AiDenoiseModel::TreeNet) if bayer && webgpu_first => "treenet-bayer-fp32.onnx",
        // macOS: WebGPU behind CoreML takes the lift, as for X-Trans below.
        Some(AiDenoiseModel::TreeNet)
            if bayer
                && cfg!(target_os = "macos")
                && first == Some(&NrProvider::CoreMl)
                && plan.providers.contains(&NrProvider::WebGpu) =>
        {
            "treenet-bayer-fp32.onnx"
        }
        Some(AiDenoiseModel::TreeNet)
            if bayer && cuda_first && tensorrt_rtx("treenet-bayer.onnx") =>
        {
            "treenet-bayer.onnx"
        }
        Some(AiDenoiseModel::TreeNet) if bayer && cuda_first => "treenet-bayer-cuda.onnx",
        Some(AiDenoiseModel::TreeNet) if bayer => "treenet-bayer.onnx",
        Some(AiDenoiseModel::TreeNet) if plan.providers.contains(&NrProvider::WebGpu) => {
            "treenet-xtrans-fp32.onnx"
        }
        Some(AiDenoiseModel::TreeNet) if cuda_first && tensorrt_rtx("treenet-xtrans.onnx") => {
            "treenet-xtrans.onnx"
        }
        Some(AiDenoiseModel::TreeNet) if cuda_first => "treenet-xtrans-cuda.onnx",
        Some(AiDenoiseModel::TreeNet) => "treenet-xtrans.onnx",
        Some(AiDenoiseModel::Ansel) => "ansel-large-fp16.onnx",
        _ => return Err("unsupported sensor denoiser".into()),
    };
    // CoreML runs its own FP16 graph, the plain one with each LayerNorm as
    // arithmetic over channels, within the stored plane's own codec error of
    // the lift's output (measured on reference renders); WebGPU behind it
    // keeps the lift: its FP16 tiles come back non-finite, or finite and off.
    let coreml = (cfg!(target_os = "macos")
        && first == Some(&NrProvider::CoreMl)
        && name.ends_with("-fp32.onnx"))
    .then(|| {
        directory.join(if bayer {
            "treenet-bayer-coreml.onnx"
        } else {
            "treenet-xtrans-coreml.onnx"
        })
    });
    let path = directory.join(name);
    if (name.ends_with("-fp32.onnx") || name.ends_with("-cuda.onnx"))
        && !path.is_file()
        && let Some(found) = redlnx_ml::managed_runtime_search_dirs()
            .into_iter()
            .flat_map(|dir| [dir.join(name), dir.join("models").join(name)])
            .find(|candidate| candidate.is_file())
    {
        return Ok((found, coreml));
    }
    Ok((path, coreml))
}

/// None denotes cancellation or a cache miss in an interactive, reuse-only pass.
/// `rgb`: the caller blends the model's RGB over its own demosaic, so a run of
/// the model returns that instead of the re-mosaicked frame. `admit` runs
/// once the host-only lookup (identity, the stored plane's decode) is done,
/// before the first device stage: the caller's device admission starts there.
pub(crate) fn prepare(
    ctx: &RenderContext,
    frame: &RawLinearFrame,
    strength: f32,
    produce: bool,
    rgb: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
    admit: &mut dyn FnMut(),
) -> Result<Option<Prepared>, String> {
    if cancelled() {
        return Ok(None);
    }
    let cfa = frame.cfa().ok_or("AI denoise requires a mosaic RAW")?;
    let bayer = cfa.width == 2 && cfa.height == 2 && cfa.is_rgb();
    if !bayer && !(cfa.width == 6 && cfa.height == 6 && cfa.is_rgb()) {
        return Err("AI denoise supports RGB Bayer and X-Trans sensors".into());
    }
    let source = ctx
        .source_path
        .as_deref()
        .ok_or("AI denoise source path is missing")?;
    let (model, coreml) = model_path(ctx, bayer)?;
    let identity_started = std::time::Instant::now();
    let digest = identity::model_digest(ctx, &model, bayer)?;
    let original = frame.active_samples();
    let gain_started = std::time::Instant::now();
    let gain = if !bayer && ctx.nr_model == Some(AiDenoiseModel::TreeNet) {
        xtrans_input_gain(cfa, frame.width, &original)
    } else {
        XtransGain::NONE
    };
    let gain_us = gain_started.elapsed().as_micros();
    let key = identity::plane_key(ctx, frame, &original, source, &digest, bayer, gain)?;
    let identity_us = identity_started.elapsed().as_micros();
    let gain = gain.value;
    // The original sample times this is the gained model input; 0 keeps every sample.
    let highlight = match frame.sensor_levels() {
        Some((black, white)) if gain > 1.0 => (white - black[0]) / white * gain,
        _ => 0.0,
    };
    let is_tree = ctx.nr_model == Some(AiDenoiseModel::TreeNet);
    // TreeNet's camera RGB goes to lossless JPEG XL: half floats decode no
    // faster and take ten times the disk (24 MP: 77 MB vs 7.4).
    let codec = if is_tree {
        DenoisePlaneCodec::Jxl
    } else if bayer {
        DenoisePlaneCodec::SensorJxlBayer
    } else {
        DenoisePlaneCodec::SensorJxlXtrans
    };
    let store = ctx
        .denoise_plane
        .as_ref()
        .map(|s| s.clone().with_codec(codec));
    let mut plane = store.as_ref().and_then(|s| s.memory_get(&key, 0));
    if plane.is_none()
        && let Some(store) = &store
    {
        match denoise_plane::read_plane(store.path(), &key, None) {
            Ok(Some(image))
                if image.width as usize == frame.width && image.height as usize == frame.height =>
            {
                let image = Arc::new(image);
                store.memory_put_shared(key.clone(), 0, image.clone());
                plane = Some(image);
                store.report(denoise_plane::DenoisePlaneOutcome {
                    key: key.clone(),
                    width: frame.width as u32,
                    height: frame.height as u32,
                    bytes: std::fs::metadata(store.path()).map_or(0, |m| m.len()),
                    codec: denoise_plane::persisted_codec(store.path(), &key).unwrap_or(codec),
                    encode_micros: 0,
                    decode_micros: 0,
                    reused: true,
                });
            }
            Err(error) => tracing::warn!(%error, "sensor denoise collateral will be regenerated"),
            _ => {}
        }
    }
    let plane_reused = plane.is_some();
    if plane.is_some() || produce {
        admit();
    }
    let mut pending = None;
    #[cfg(feature = "gpu")]
    let mut device = None;
    let plane = match plane {
        Some(plane) => {
            if let Some(store) = &store
                && denoise_plane::persisted_codec(store.path(), &key) != Some(codec)
            {
                pending =
                    denoise_plane::pending_collateral(Some(store), key.clone(), plane.clone())
                        .map(Arc::new);
            }
            Some(plane)
        }
        None if !produce => return Ok(None),
        None => {
            let start = std::time::Instant::now();
            let size = if is_tree {
                256
            } else {
                ansel::tile_core(frame.width, frame.height) + 192
            };
            // Serialize preprocessing with inference: a batch must not accumulate
            // several full-resolution native decoder buffers while waiting for the GPU.
            let mut tree_prepared = None;
            let _inference = Inference::start();
            let graphs = (model.as_path(), coreml.as_deref());
            let output = run(ctx, graphs, &digest, size, bayer, cancelled, |session| {
                if cancelled() {
                    return Ok(None);
                }
                if is_tree {
                    if tree_prepared.is_none() {
                        tree_prepared = if bayer {
                            let dng = source
                                .extension()
                                .is_some_and(|extension| extension.eq_ignore_ascii_case("dng"));
                            tree::bayer_input(frame, dng, cancelled)?
                        } else {
                            tree::xtrans_input(frame, gain, cancelled)?
                        };
                    }
                    let Some(prepared) = tree_prepared.as_ref() else {
                        return Ok(None);
                    };
                    // The session's own graph: CoreML's can differ from `model`.
                    let fp32 = match session {
                        Engine::Ncnn(_) => true,
                        Engine::Ort(session) => session.inputs().first().is_some_and(|input| {
                            input.dtype().tensor_type()
                                == Some(ort::value::TensorElementType::Float32)
                        }),
                    };
                    let variant = match (bayer, fp32) {
                        (true, true) => tree::ModelVariant::BayerFp32,
                        (true, false) => tree::ModelVariant::BayerFp16,
                        (false, true) => tree::ModelVariant::XTransFp32,
                        (false, false) => tree::ModelVariant::XTransFp16,
                    };
                    let (_, white) = frame
                        .sensor_levels()
                        .ok_or("AI denoise requires the sensor black and white levels")?;
                    return Ok(tree::infer(
                        session,
                        prepared,
                        frame,
                        white,
                        ctx.iso.unwrap_or(100),
                        variant,
                        cancelled,
                    )?
                    .map(Output::Rgb));
                }
                let decoded = rawler::decode_file(source).map_err(|e| e.to_string())?;
                Ok(
                    ansel::infer(session, frame, &decoded, ctx.iso.unwrap_or(100), cancelled)?
                        .map(Output::Mosaic),
                )
            })?;
            let Some(output) = output else {
                return Ok(None);
            };
            redlnx_common::trace_event!(
                "sensor_denoise_completed",
                "model={} elapsed_ms={}",
                redlnx_common::trace::quoted(&(model.display()).to_string()),
                start.elapsed().as_millis()
            );
            let (width, height) = (frame.width as u32, frame.height as u32);
            let plane = match output {
                Output::Mosaic(samples) => {
                    if samples.len() != original.len() || samples.iter().any(|v| !v.is_finite()) {
                        return Err("AI denoise returned an invalid sensor plane".into());
                    }
                    Some(LinearImage {
                        width,
                        height,
                        pixels: samples.into_iter().map(|v| [v, 0.0, 0.0]).collect(),
                    })
                }
                Output::Rgb(ModelPixels::Host(image)) => Some(image),
                #[cfg(feature = "gpu")]
                Output::Rgb(ModelPixels::Device(buffer)) => {
                    gpu::park_rgb(&key, &buffer);
                    // The collateral and a re-mosaic read the pixels on the host;
                    // an export without a store blends the device copy alone.
                    let host = (store.is_some() || !rgb)
                        .then(|| gpu::download_rgb(&buffer, original.len()))
                        .transpose()?
                        .map(|pixels| LinearImage {
                            width,
                            height,
                            pixels,
                        });
                    device = Some(buffer);
                    host
                }
            }
            .map(Arc::new);
            if let Some(plane) = &plane {
                if let Some(store) = &store {
                    store.memory_put_shared(key.clone(), 0, plane.clone());
                }
                pending =
                    denoise_plane::pending_collateral(store.as_ref(), key.clone(), plane.clone())
                        .map(Arc::new);
            }
            plane
        }
    };
    if cancelled() {
        return Ok(None);
    }
    let strength = strength.clamp(0.0, 1.0);
    let blend_started = std::time::Instant::now();
    let (blended, blend_backend) = if is_tree {
        let clips = if bayer {
            crate::operators::highlights::sensor_clip_points(frame)
                .ok_or("missing sensor clip thresholds")?
        } else {
            [1.0; 3]
        };
        let model_rgb = Arc::new(ModelRgb {
            key,
            // A held device copy would outlive the frame in every preview base
            // that keeps this RGB; with host pixels the parked copy serves.
            #[cfg(feature = "gpu")]
            device: device.filter(|_| plane.is_none()),
            host: plane,
            width: frame.width as u32,
            height: frame.height as u32,
            strength,
            clips,
            fade: highlight,
        });
        if rgb {
            redlnx_common::trace_event!(
                "sensor_denoise_model_rgb",
                "plane_reused={} strength={} gain={} gain_us={} identity_us={}",
                plane_reused,
                strength,
                gain,
                gain_us,
                identity_us
            );
            return Ok(Some(Prepared {
                frame: None,
                pending,
                rgb: Some(model_rgb),
            }));
        }
        match remosaic(frame, &original, &model_rgb, cancelled)? {
            Some(blended) => blended,
            None => return Ok(None),
        }
    } else {
        let plane = plane.ok_or("AI denoise returned no sensor plane")?;
        match blend(&key, &original, &plane, strength, highlight, cancelled)? {
            Some(blended) => blended,
            None => return Ok(None),
        }
    };
    if cancelled() {
        return Ok(None);
    }
    let mut result = frame.clone();
    if !result.replace_active_samples(&blended) {
        return Err("AI denoise sensor dimensions changed".into());
    }
    redlnx_common::trace_event!(
        "sensor_denoise_plane_applied",
        "plane_reused={} strength={} gain={} gain_us={} identity_us={} blend_backend={} blend_us={}",
        plane_reused,
        strength,
        gain,
        gain_us,
        identity_us,
        blend_backend,
        blend_started.elapsed().as_micros()
    );
    Ok(Some(Prepared {
        frame: Some(result),
        pending,
        rgb: None,
    }))
}

/// The green median the X-Trans TreeNet input is raised to. The network takes
/// `(raw - black) / white` without exposure, and on a far-underexposed frame
/// leaves a red cast on saturated blue and its 6x6 lattice. Measured on a
/// far-underexposed frame (median 0.00078, k 11): beam R <= 3 on 99% of pixels
/// against 6%, lattice 1.65 -> 0.38 DN; picked by eye, then raised so a second
/// frame (median 0.00156, k 5.5) loses its woven background texture (k 16: 1.55 -> 1.08 DN).
/// Frames above the median keep k = 1.
const XTRANS_GAIN_TARGET: f32 = 0.025;
const XTRANS_GAIN_MAX: f32 = 16.0;
/// Samples at or above it count as clipped and stay out of the median.
const XTRANS_GAIN_CLIP: f32 = 0.99;
/// Every 4th row and column: a deterministic subsample of the green sites.
const XTRANS_GAIN_STRIDE: usize = 4;

/// A frame whose brightest unclipped sites stay under this holds a lit subject
/// of its own (the moon), not stage lights, whose halos reach the sensor clip.
/// Measured on a moon frame (gain 16 -> 4.4, its terminator no longer breaks)
/// and 70 concert frames: 62 keep their gain, the 8 capped lose no shadow
/// cleanup (worm metric no worse, lattice under 0.01 DN).
const XTRANS_GAIN_BRIGHT_LIMIT: f32 = 0.5;
/// The brightest sites the cap reads: the top 1e-5 of the subsample, about a
/// dozen sites on a 40 MP frame.
const XTRANS_GAIN_BRIGHT_RANK: f64 = 0.99999;
/// The gained input where the blend's highlight fade starts (`highlight_fade`).
const XTRANS_GAIN_FADE_START: f32 = 0.7;

/// The X-Trans input gain and whether bright unclipped content capped it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct XtransGain {
    pub value: f32,
    pub capped: bool,
}

impl XtransGain {
    const NONE: Self = Self {
        value: 1.0,
        capped: false,
    };
}

/// One gain for the whole frame: the median of its unclipped green sites to
/// `XTRANS_GAIN_TARGET`, between 1 and `XTRANS_GAIN_MAX`. On a frame whose
/// brightest unclipped sites stay under `XTRANS_GAIN_BRIGHT_LIMIT`, the gain
/// also keeps them under the highlight fade: a moon raised past the model's
/// clip would leave the model for the original at its limb.
fn xtrans_input_gain(cfa: &rawler::CFA, width: usize, original: &[f32]) -> XtransGain {
    use rayon::prelude::*;
    // Rows in parallel: it runs on every prepare, a reused plane included,
    // since the blend's highlight fade reads the gain.
    let mut greens: Vec<f32> = original
        .par_chunks_exact(width)
        .enumerate()
        .step_by(XTRANS_GAIN_STRIDE)
        .flat_map_iter(|(y, row)| {
            row.iter()
                .enumerate()
                .step_by(XTRANS_GAIN_STRIDE)
                .filter(move |&(x, &v)| v < XTRANS_GAIN_CLIP && cfa.color_at(y, x) == 1)
                .map(|(_, &v)| v)
        })
        .collect();
    if greens.is_empty() {
        return XtransGain::NONE;
    }
    let middle = greens.len() / 2;
    let (_, &mut median, _) = greens.select_nth_unstable_by(middle, f32::total_cmp);
    let gain = (XTRANS_GAIN_TARGET / median.max(f32::MIN_POSITIVE)).clamp(1.0, XTRANS_GAIN_MAX);
    let rank = ((greens.len() - 1) as f64 * XTRANS_GAIN_BRIGHT_RANK) as usize;
    let (_, &mut bright, _) = greens.select_nth_unstable_by(rank.max(middle), f32::total_cmp);
    let cap = XTRANS_GAIN_FADE_START / bright.max(f32::MIN_POSITIVE);
    if bright < XTRANS_GAIN_BRIGHT_LIMIT && cap < gain {
        XtransGain {
            value: cap,
            capped: true,
        }
    } else {
        XtransGain {
            value: gain,
            capped: false,
        }
    }
}

/// The highlight fade of a gained X-Trans input: full NR up to 0.7, none from 0.9.
fn highlight_fade(input: f32) -> f32 {
    let w = ((0.9 - input) / 0.2).clamp(0.0, 1.0);
    w * w * (3.0 - 2.0 * w)
}

fn blend_sample(original: f32, denoised: f32, strength: f32, highlight: f32) -> f32 {
    let strength = if highlight > 0.0 {
        strength * highlight_fade(original * highlight)
    } else {
        strength
    };
    if strength == 1.0 {
        denoised
    } else {
        original + strength * (denoised - original)
    }
}

/// A site's sample from TreeNet's camera RGB: its colour's channel, the
/// original kept within 5% of the sensor clip, mixed at `strength` with the
/// X-Trans gain fade.
fn remosaic_sample(original: f32, denoised: f32, clip: f32, strength: f32, fade: f32) -> f32 {
    let kept = tree::preserve_highlight_sample(original, denoised, 0.0, clip);
    blend_sample(original, kept, strength, fade)
}

/// What a sensor model returns: Ansel's sensor plane, TreeNet's camera RGB.
enum Output {
    Mosaic(Vec<f32>),
    Rgb(ModelPixels),
}

/// The original samples mixed with Ansel's sensor plane, and where it ran.
fn blend(
    key: &str,
    original: &[f32],
    plane: &LinearImage,
    strength: f32,
    highlight: f32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<(Vec<f32>, &'static str)>, String> {
    #[cfg(feature = "gpu")]
    let accelerated = match gpu::blend(key, original, plane, strength, highlight, cancelled) {
        Ok(blended) => Some(blended),
        Err(error) => {
            if cancelled() {
                return Ok(None);
            }
            if crate::nr_execution::sensor_stitch_audit_enabled() {
                return Err(error);
            }
            redlnx_common::trace_event!(
                "sensor_denoise_gpu_blend",
                "error={}",
                redlnx_common::trace::quoted(&error.to_string())
            );
            None
        }
    };
    #[cfg(not(feature = "gpu"))]
    let (accelerated, _): (Option<Vec<f32>>, _) = (None, key);
    let expected = || {
        original
            .iter()
            .zip(&plane.pixels)
            .map(|(&a, b)| blend_sample(a, b[0], strength, highlight))
    };
    #[cfg(feature = "render-audit")]
    if crate::nr_execution::sensor_stitch_audit_enabled()
        && let Some(actual) = &accelerated
    {
        crate::nr_execution::audit_sensor_samples(
            "blend",
            actual.iter().copied().zip(expected()),
            1e-6,
        )?;
    }
    Ok(Some(match accelerated {
        Some(blended) => (blended, "gpu"),
        None => (expected().collect(), "cpu"),
    }))
}

/// The frame's samples from TreeNet's camera RGB (`remosaic_sample`), for a
/// demosaic that has to read a mosaic, and where it ran.
fn remosaic(
    frame: &RawLinearFrame,
    original: &[f32],
    rgb: &ModelRgb,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<(Vec<f32>, &'static str)>, String> {
    use rayon::prelude::*;
    #[cfg(feature = "gpu")]
    let accelerated = match gpu::remosaic_rgb(frame, original, rgb, cancelled) {
        Ok(blended) => Some(blended),
        Err(error) => {
            if cancelled() {
                return Ok(None);
            }
            if crate::nr_execution::sensor_stitch_audit_enabled() {
                return Err(error);
            }
            redlnx_common::trace_event!(
                "sensor_denoise_gpu_failed",
                "error={}",
                redlnx_common::trace::quoted(&error.to_string())
            );
            None
        }
    };
    #[cfg(not(feature = "gpu"))]
    let accelerated: Option<Vec<f32>> = None;
    let cfa = frame.cfa().ok_or("missing CFA")?;
    let width = frame.width;
    let expected = |pixels: &[[f32; 3]]| -> Vec<f32> {
        original
            .par_iter()
            .zip(pixels.par_iter())
            .enumerate()
            .map(|(index, (&a, denoised))| {
                if denoised[0] < 0.0 {
                    return a;
                }
                let c = cfa.color_at(index / width, index % width);
                remosaic_sample(a, denoised[c], rgb.clips[c], rgb.strength, rgb.fade)
            })
            .collect()
    };
    #[cfg(feature = "render-audit")]
    if crate::nr_execution::sensor_stitch_audit_enabled()
        && let Some(actual) = &accelerated
    {
        crate::nr_execution::audit_sensor_samples(
            "remosaic",
            actual.iter().copied().zip(expected(&rgb.host_pixels()?)),
            1e-6,
        )?;
    }
    Ok(Some(match accelerated {
        Some(blended) => (blended, "gpu"),
        None => (expected(&rgb.host_pixels()?), "cpu"),
    }))
}

/// `graphs`: the chain's graph and the one CoreML runs ahead of it.
fn run<T: Send>(
    ctx: &RenderContext,
    graphs: (&Path, Option<&Path>),
    digest: &str,
    size: usize,
    bayer: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
    mut infer: impl FnMut(&mut Engine<'_>) -> Result<Option<T>, String> + Send,
) -> Result<Option<T>, String> {
    // A device lost midway: the sessions reopen on the new one and the
    // denoiser runs once more.
    redlnx_common::resource_budget::retry_after_device_loss(|| {
        run_once(ctx, graphs, digest, size, bayer, cancelled, &mut infer)
    })
}

fn run_once<T: Send>(
    ctx: &RenderContext,
    (path, coreml): (&Path, Option<&Path>),
    digest: &str,
    size: usize,
    bayer: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
    infer: &mut (impl FnMut(&mut Engine<'_>) -> Result<Option<T>, String> + Send),
) -> Result<Option<T>, String> {
    let plan = ctx.nr_plan.as_deref().ok_or("AI denoise plan missing")?;
    let mut failures = Vec::new();
    let mut ort_segment = Vec::new();
    for candidate in &plan.providers {
        if cancelled() {
            return Ok(None);
        }
        // A session would compile the graph for minutes: MIGraphX only runs
        // one it compiled at rest.
        if *candidate == NrProvider::MiGraphX && !redlnx_ml::migraphx::serves(path) {
            continue;
        }
        // CoreML runs its own graph in a segment of its own.
        let own_graph = coreml.filter(|_| *candidate == NrProvider::CoreMl);
        if *candidate != NrProvider::NcnnVulkan && own_graph.is_none() {
            ort_segment.push(*candidate);
            continue;
        }
        if !ort_segment.is_empty() {
            match run_ort_segment(plan, path, digest, size, &ort_segment, infer) {
                Ok(result) => {
                    trace_provider(plan, &result.provider, &failures, 0);
                    return Ok(result.output);
                }
                Err(error) => record_failure("onnx", error, &mut failures),
            }
            ort_segment.clear();
        }
        if let Some(graph) = own_graph {
            match run_ort_segment(plan, graph, digest, size, &[*candidate], infer) {
                Ok(result) => {
                    trace_provider(plan, &result.provider, &failures, 0);
                    return Ok(result.output);
                }
                Err(error) => record_failure("onnx", error, &mut failures),
            }
            continue;
        }
        let reservation_mib = if ctx.nr_model == Some(AiDenoiseModel::Ansel) {
            2500
        } else {
            1024
        };
        match run_ncnn(ctx, bayer, reservation_mib, cancelled, infer) {
            Ok(output) => {
                trace_provider(plan, candidate.wire_name(), &failures, reservation_mib);
                return Ok(output);
            }
            Err(error) => record_failure(candidate.wire_name(), error, &mut failures),
        }
    }
    if !ort_segment.is_empty() {
        match run_ort_segment(plan, path, digest, size, &ort_segment, infer) {
            Ok(result) => {
                trace_provider(plan, &result.provider, &failures, 0);
                return Ok(result.output);
            }
            Err(error) => record_failure("onnx", error, &mut failures),
        }
    }
    if cancelled() {
        return Ok(None);
    }
    Err(format!(
        "sensor denoise provider chain exhausted: {}",
        failures.join(" | ")
    ))
}

fn run_ncnn<T>(
    ctx: &RenderContext,
    bayer: bool,
    reservation_mib: u64,
    cancelled: &(dyn Fn() -> bool + Sync),
    infer: &mut impl FnMut(&mut Engine<'_>) -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    let setup = ctx
        .nr_plan
        .as_ref()
        .and_then(|plan| plan.ncnn.as_ref())
        .ok_or("ncnn plan missing")?;
    let stem = match (ctx.nr_model, bayer) {
        (Some(AiDenoiseModel::TreeNet), true) => "treenet-bayer",
        (Some(AiDenoiseModel::TreeNet), false) => "treenet-xtrans",
        (Some(AiDenoiseModel::Ansel), _) => "ansel",
        _ => return Err("unsupported ncnn sensor model".into()),
    };
    let param = setup.model_dir.join(format!("{stem}.param"));
    let bin = setup.model_dir.join(format!("{stem}.bin"));
    let reserve = || {
        redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Onnx)
            .acquire(reservation_mib << 20, cancelled)
    };
    if NCNN_HOLDS.load(Ordering::SeqCst) == 0 {
        let Some(_permit) = reserve() else {
            return Ok(None);
        };
        let mut session = crate::ncnn::Session::load(&param, &bin, setup.device, &setup.cache_dir)?;
        return infer(&mut Engine::Ncnn(&mut session));
    }
    let mut held = NCNN_HELD.lock().unwrap_or_else(|error| error.into_inner());
    if !held.as_ref().is_some_and(|held| {
        held.param == param
            && held.device == setup.device.index
            && held.epoch == redlnx_common::resource_budget::device_epoch()
    }) {
        // The other sensor's network leaves before this one reserves its share.
        drop(held.take());
        let Some(permit) = reserve() else {
            return Ok(None);
        };
        let session = crate::ncnn::Session::load(&param, &bin, setup.device, &setup.cache_dir)?;
        *held = Some(HeldNcnn {
            param,
            device: setup.device.index,
            epoch: redlnx_common::resource_budget::device_epoch(),
            session,
            _permit: permit,
        });
    }
    let held = held.as_mut().expect("held ncnn network");
    infer(&mut Engine::Ncnn(&mut held.session))
}

struct HeldNcnn {
    param: PathBuf,
    device: i32,
    /// The device epoch it was loaded under: a lost device's is loaded again.
    epoch: u64,
    session: crate::ncnn::Session,
    _permit: redlnx_common::resource_budget::Permit,
}

static NCNN_HOLDS: AtomicUsize = AtomicUsize::new(0);
static NCNN_HELD: Mutex<Option<HeldNcnn>> = Mutex::new(None);

/// Keeps the sensor denoiser's ncnn network, and its device reservation,
/// loaded from one photo to the next while held: a batch of photos loads it
/// once. The last hold to drop releases it.
pub struct NcnnBatchHold(());

impl NcnnBatchHold {
    pub fn take() -> Self {
        // A mask or another ORT run waiting for the ONNX part takes the idle
        // network's share back: the batch reloads it on its next photo instead
        // of every model waiting for the whole queue. A network inferring
        // holds the lock and stays.
        static RECLAIMER: std::sync::Once = std::sync::Once::new();
        RECLAIMER.call_once(|| {
            redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Onnx)
                .register_reclaimer(|_| {
                    if let Ok(mut held) = NCNN_HELD.try_lock() {
                        drop(held.take());
                    }
                });
        });
        NCNN_HOLDS.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for NcnnBatchHold {
    fn drop(&mut self) {
        if NCNN_HOLDS.fetch_sub(1, Ordering::SeqCst) == 1 {
            drop(
                NCNN_HELD
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .take(),
            );
        }
    }
}

fn run_ort_segment<T: Send>(
    plan: &crate::nr_execution::NrExecutionPlan,
    path: &Path,
    digest: &str,
    size: usize,
    segment: &[NrProvider],
    infer: &mut (impl FnMut(&mut Engine<'_>) -> Result<Option<T>, String> + Send),
) -> Result<provider::ProviderRun<Option<T>>, String> {
    // The sessions with the device epoch they were opened under: a lost
    // device's are opened again.
    static SESSION: std::sync::LazyLock<Mutex<(u64, ProviderSessionCache)>> =
        std::sync::LazyLock::new(|| Mutex::new((0, ProviderSessionCache::default())));
    provider::ensure_runtime_initialized(plan)?;
    let mut held = SESSION.lock().unwrap_or_else(|error| error.into_inner());
    let epoch = redlnx_common::resource_budget::device_epoch();
    if held.0 != epoch {
        *held = (epoch, ProviderSessionCache::default());
    }
    let cache = &mut held.1;
    let mut segment_plan = plan.clone();
    segment_plan.providers = segment.to_vec();
    provider::run_with_policy(
        cache,
        digest,
        &segment_plan,
        path,
        digest,
        "sensor-denoise",
        CapabilityShape {
            height: size,
            width: size,
        },
        |session, _| infer(&mut Engine::Ort(session)).map_err(RunError::Provider),
    )
}

fn record_failure(provider: &str, error: String, failures: &mut Vec<String>) {
    tracing::warn!(target: "redlnx_render::nr_ledger", provider, %error,
        "sensor denoise provider failed; trying next provider");
    failures.push(format!("{provider}: {error}"));
}

fn trace_provider(
    plan: &crate::nr_execution::NrExecutionPlan,
    provider: &str,
    failures: &[String],
    ncnn_device_reservation_mib: u64,
) {
    redlnx_common::trace_event!(
        "sensor_denoise_provider_committed",
        "provider={} ncnn_requested={} ncnn_matched={} ncnn_device_reservation_mib={} fallback={}",
        provider,
        plan.settings_priority.contains(&NrProvider::NcnnVulkan),
        plan.ncnn.is_some(),
        ncnn_device_reservation_mib,
        redlnx_common::trace::quoted(&(failures.join(" | ")).to_string())
    );
}

fn raw_white(decoded: &rawler::RawImage) -> f32 {
    let white = decoded.whitelevel.0[0];
    if decoded.clean_make == "Sony" {
        [4095, 16383, 65535]
            .into_iter()
            .find(|v| *v >= white)
            .unwrap_or(white) as f32
    } else {
        white as f32
    }
}
