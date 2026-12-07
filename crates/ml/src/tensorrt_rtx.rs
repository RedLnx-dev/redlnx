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

//! NVIDIA TensorRT for RTX: a plugin execution provider registered into the
//! CUDA core, which runs the graphs of [`ROUTED_GRAPHS`] in place of CUDA on
//! RTX 30 and later. Its engines are compiled ahead of time ([`compile`]), at
//! rest or, for a mask's graphs, before the mask's first use loads them: a
//! session loads an engine that is on disk or CUDA serves.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use redlnx_common::{PhotoStyleError, Result};

use crate::optimized_graph_cache;

pub const LABEL: &str = "TensorRT-RTX";
/// The plugin's directory under the managed runtime root.
pub const PLUGIN_DIR: &str = "tensorrt-rtx";
pub const PLUGIN_FILE: &str = "onnxruntime_providers_nv_tensorrt_rtx.dll";
const EP_NAME: &str = "NvTensorRTRTXExecutionProvider";
/// The EP context model in a compiled engine's directory; the engine binary
/// sits beside it.
const CONTEXT_MODEL: &str = "model_ctx.onnx";
const RUNTIME_CACHE: &str = "runtime-cache";

/// The graphs TensorRT-RTX runs in place of CUDA, with the consumer whose
/// session policy compiles them. Each was measured in the app against the
/// CUDA graph it replaces: faster per Run, its output matching that graph or
/// the fp32 export. ZIM's decoder runs no faster, but its session holds far
/// less memory between hovers and its first Run is much shorter.
///
/// Graph variants the routing depends on:
/// - the TreeNets run a plain fp16 graph, without ORT's contrib operators;
/// - the hair matting runs fp16 with every LayerNorm in fp32: with them in fp16
///   the variance overflows in the Swin backbone;
/// - Depth Anything runs its contrib attention written as standard ONNX; its
///   session costs more to open than CUDA's, so the app keeps it
///   (`depth_map.rs`);
/// - GeoCalib runs fp16: built for a range of frame shapes, TensorRT-RTX
///   computes the fp32 graph's strip depthwise convolutions (1xk) wrong.
///
/// RVM stays on CUDA: TensorRT-RTX parses none of it (its first Resize scales
/// by the `downsample_ratio` input); with the ratio folded, a ranged engine
/// crashes on a 3:2 frame and a single-shape engine is slower than CUDA.
///
/// On AMD, MIGraphX takes the graphs it is measured faster on, its own table
/// ([`crate::migraphx`]).
pub const ROUTED_GRAPHS: [(&str, &str); 16] = [
    ("treenet-bayer.onnx", "sensor-denoise"),
    ("treenet-xtrans.onnx", "sensor-denoise"),
    ("birefnet-general-fp16.onnx", "mask_birefnet"),
    ("birefnet-matting-fp16-ln32.onnx", "mask_matting"),
    ("birefnet-hr-matting-1024-fp16.onnx", "mask_birefnet"),
    (
        "upernet_convnext_large_landscape_768_v2_fp16.onnx",
        "mask_sky",
    ),
    ("zim-vitb-encoder-fp16-f16out.onnx", "mask_zim_encoder"),
    ("zim-vitb-decoder-f16in.onnx", "mask_zim_decoder"),
    ("ansel-large-fp16.onnx", "sensor-denoise"),
    ("scene_classifier.onnx", "scene_classifier"),
    ("face_detection_yunet_n_2024.onnx", "mask_face_detect"),
    ("parsing_resnet18_gpu-fp16.onnx", "mask_face_parts"),
    ("siglip2-visual-fp16.onnx", "clip_visual"),
    ("siglip2-textual-fp16.onnx", "clip_textual"),
    (
        "depth-anything-v2-small-fp16-plain.onnx",
        "mask_depth_anything",
    ),
    ("geocalib-perspective-field-pinhole-fp16.onnx", "geocalib"),
];

/// The input shapes a dynamic graph's engine is built for, `name:NxCxHxW` at
/// its smallest, usual and largest (comma-separated where several inputs
/// vary), and every shape it is run at once when compiled. ZIM's decoder
/// takes its prompt as points: those clicked and a padding entry, or those
/// and a box's two corners (`zim.rs`). The click, the hover and the edge
/// tiles' box are two; six entries at most (`efficient_sam.rs`) make seven,
/// whose first Run took 0.9 s until the runtime cache held its kernels.
/// TensorRT-RTX builds no engine for Ansel with its tile unbounded;
/// its tiles are a core of 832-1856 plus a 192 margin, one size a photo
/// (`cfa_denoise/ansel.rs`). The first Run at a size TensorRT-RTX has not
/// seen specialises its kernels, 0.8-2.5 s against 108-191 ms once the
/// runtime cache holds them: each tile size is run at rest. Depth Anything
/// takes a frame's long edge at 1036 and its short edge to the nearest
/// multiple of 14 (`depth_anything.rs`), GeoCalib its short edge at 320 and
/// its long edge cropped to a multiple of 32 (`geocalib.rs`): the common
/// frames are run at rest. Off CUDA the deep pass classifies one photo at a
/// time (`deep_exec.rs`).
const PROFILES: [(&str, [&str; 3], &[&str]); 5] = [
    (
        "zim-vitb-decoder-f16in.onnx",
        [
            "point_coords:1x2x2,point_labels:1x2,attn_mask:1x64x64",
            "point_coords:1x2x2,point_labels:1x2,attn_mask:1x64x64",
            "point_coords:1x7x2,point_labels:1x7,attn_mask:1x64x64",
        ],
        &["point_coords:1x2x2,point_labels:1x2,attn_mask:1x64x64"],
    ),
    (
        "geocalib-perspective-field-pinhole-fp16.onnx",
        [
            "image:1x3x320x320",
            "image:1x3x320x480",
            "image:1x3x1024x1024",
        ],
        // 3:2, 4:3, 16:9 and 5:4 either way, and square.
        &[
            "image:1x3x320x480",
            "image:1x3x480x320",
            "image:1x3x320x416",
            "image:1x3x416x320",
            "image:1x3x320x544",
            "image:1x3x544x320",
            "image:1x3x320x384",
            "image:1x3x384x320",
            "image:1x3x320x320",
        ],
    ),
    (
        "depth-anything-v2-small-fp16-plain.onnx",
        [
            "pixel_values:1x3x140x140",
            "pixel_values:1x3x686x1036",
            "pixel_values:1x3x1036x1036",
        ],
        // 3:2, 4:3, 16:9 and 5:4 either way, and square.
        &[
            "pixel_values:1x3x686x1036",
            "pixel_values:1x3x1036x686",
            "pixel_values:1x3x784x1036",
            "pixel_values:1x3x1036x784",
            "pixel_values:1x3x588x1036",
            "pixel_values:1x3x1036x588",
            "pixel_values:1x3x826x1036",
            "pixel_values:1x3x1036x826",
            "pixel_values:1x3x1036x1036",
        ],
    ),
    (
        "ansel-large-fp16.onnx",
        [
            "input:1x5x1024x1024",
            "input:1x5x1280x1280",
            "input:1x5x2048x2048",
        ],
        &[
            "input:1x5x1024x1024",
            "input:1x5x1280x1280",
            "input:1x5x1536x1536",
            "input:1x5x1792x1792",
            "input:1x5x2048x2048",
        ],
    ),
    (
        "scene_classifier.onnx",
        ["image:1x3x384x384"; 3],
        &["image:1x3x384x384"],
    ),
];

fn profile(
    model: &Path,
) -> Option<&'static (&'static str, [&'static str; 3], &'static [&'static str])> {
    let name = model.file_name()?.to_str()?;
    PROFILES.iter().find(|(file, ..)| *file == name)
}

/// The installed plugin. Windows only: that is the package RedLnx ships.
pub fn plugin_path() -> Option<PathBuf> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    let path = crate::managed_runtime::default_runtime_assets_dir()
        .join(PLUGIN_DIR)
        .join(PLUGIN_FILE);
    path.is_file().then_some(path)
}

/// The consumer whose session runs `model` on TensorRT-RTX, when it is routed
/// here.
pub fn routed_consumer(model: &Path) -> Option<&'static str> {
    let name = model.file_name()?.to_str()?;
    ROUTED_GRAPHS
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, consumer)| *consumer)
}

/// The engine slot of `model`: keyed like the optimized graphs, plus the
/// plugin's own bytes, so a new plugin compiles anew.
fn slot(model: &Path) -> Option<optimized_graph_cache::OptimizedGraph> {
    routed_consumer(model)?;
    optimized_graph_cache::lookup_tensorrt_rtx(
        model,
        &key_label()?,
        &crate::runtime::tensorrt_rtx_level_label(),
    )
}

/// The provider part of an engine's key: the label and the plugin's content,
/// which a reinstall of the same package leaves as it was.
pub(crate) fn key_label() -> Option<String> {
    let content = optimized_graph_cache::content_identity(&plugin_path()?).ok()?;
    Some(format!("{LABEL}/{content}"))
}

/// The directory of `model`'s compiled engine, when one is on disk.
pub(crate) fn compiled_dir(model: &Path) -> Option<PathBuf> {
    slot(model)?.hit().map(Path::to_path_buf)
}

/// Whether an engine for `model` is compiled: the graphs TensorRT-RTX stands
/// in for CUDA on, from the next session.
pub fn compiled(model: &Path) -> bool {
    compiled_dir(model).is_some()
}

/// TensorRT-RTX runs `model` in CUDA's place in this process: compiled, and
/// the plugin can register beside the loaded CUDA core. A caller choosing a
/// graph for TensorRT-RTX asks this, or CUDA runs a graph made for another
/// engine.
pub fn serves(model: &Path) -> bool {
    crate::runtime::tensorrt_rtx_serves(model)
}

/// `model` is routed here and its engine is still to compile.
pub fn needs_compile(model: &Path) -> bool {
    slot(model).is_some_and(|slot| slot.hit().is_none())
}

/// The plugin can stand in for CUDA in this process: a compiled engine would
/// serve from its next session.
pub fn usable() -> bool {
    crate::runtime::tensorrt_rtx_usable()
}

pub(crate) fn context_model(compiled: &Path) -> PathBuf {
    compiled.join(CONTEXT_MODEL)
}

pub(crate) fn discard(model: &Path) {
    if let Some(mut slot) = slot(model) {
        slot.discard();
    }
}

/// The plugin options of a session on the engine compiled into `compiled`.
/// `per_run`: its activations are allocated at each Run and freed at its end,
/// as CUDA's shrunk arena does for the masks: a mask leaves its raster and
/// gives the device back to the develop. Otherwise the plugin's pool keeps
/// them for the next Run, as the NR loop's many Runs want. RTX 4070: per Run
/// the hair matting holds 0.68 GB between Runs instead of 2.8 and runs in 164
/// ms instead of 107, BiRefNet General 0.66 GB instead of 1.3 and 87 ms
/// instead of 68; with the pool a 45 MP photo opened after the masks took
/// 1.8-2.6 s instead of 1.1, the device near full. A dynamic graph names the
/// shapes its engine is built for ([`PROFILES`]).
pub(crate) fn session_options(
    model: &Path,
    compiled: &Path,
    per_run: bool,
) -> Vec<(String, String)> {
    let mut options = vec![(
        format!("{EP_NAME}.nv_runtime_cache_path"),
        compiled.join(RUNTIME_CACHE).display().to_string(),
    )];
    if per_run {
        options.push((
            format!("{EP_NAME}.nv_use_sync_gpu_allocator"),
            "1".to_string(),
        ));
    }
    if let Some((_, [min, opt, max], _)) = profile(model) {
        for (key, shape) in [("min", min), ("opt", opt), ("max", max)] {
            options.push((
                format!("{EP_NAME}.nv_profile_{key}_shapes"),
                shape.to_string(),
            ));
        }
    }
    options
}

static REGISTERED: OnceLock<std::result::Result<(), String>> = OnceLock::new();

/// Hand back to the driver the device memory the plugin keeps and no session
/// uses. Its pool holds the memory of a session that ran on it (the NR's, see
/// `session_options`) past the session and lets it go only at the end of a
/// Run that asks for it: a one-node graph is run on TensorRT-RTX for that
/// request, in 50-140 ms. Live sessions keep what they use. A no-op before the
/// plugin registered.
pub fn release_pool() {
    use ort::editor::{Graph, Model, Node, ONNX_DOMAIN, Opset};
    use ort::value::{Outlet, Shape, SymbolicDimensions, Tensor, TensorElementType, ValueType};
    if !matches!(REGISTERED.get(), Some(Ok(()))) {
        return;
    }
    let trim = || -> std::result::Result<(), String> {
        let error = |e: ort::Error| e.to_string();
        let outlet = |name: &str| {
            Outlet::new(
                name,
                ValueType::Tensor {
                    ty: TensorElementType::Float32,
                    shape: Shape::new([1]),
                    dimension_symbols: SymbolicDimensions::empty(1),
                },
            )
        };
        let mut graph = Graph::new().map_err(error)?;
        graph.set_inputs([outlet("x")]).map_err(error)?;
        graph.set_outputs([outlet("y")]).map_err(error)?;
        graph
            .add_node(Node::new("Add", ONNX_DOMAIN, "add", ["x", "x"], ["y"], []).map_err(error)?)
            .map_err(error)?;
        let mut model = Model::new([Opset::new(ONNX_DOMAIN, 17).map_err(error)?]).map_err(error)?;
        model.set_graph(graph).map_err(error)?;
        let environment = crate::runtime::ort_environment().map_err(|e| e.to_string())?;
        let builder = ort::session::Session::builder(environment)
            .map_err(|e| e.to_string())?
            .with_devices([device()?], None)
            .map_err(|e| e.to_string())?
            .with_disable_cpu_fallback()
            .map_err(|e| e.to_string())?;
        let mut session = model.into_session(&builder).map_err(error)?;
        let mut options = ort::session::RunOptions::new().map_err(error)?;
        options
            .set("memory.enable_memory_arena_shrinkage", "gpu:0")
            .map_err(error)?;
        let x = Tensor::from_array(([1i64], vec![0f32])).map_err(error)?;
        session
            .run_with_options(ort::inputs![x], &options)
            .map(drop)
            .map_err(error)
    };
    if let Err(error) = trim() {
        tracing::warn!(%error, "TensorRT-RTX memory pool not trimmed");
    }
}

/// The plugin's device in the process environment, the library registered on
/// the first call.
pub(crate) fn device() -> std::result::Result<ort::device::Device<'static>, String> {
    let environment = crate::runtime::ort_environment().map_err(|error| error.to_string())?;
    REGISTERED
        .get_or_init(|| {
            let plugin = plugin_path().ok_or("the TensorRT-RTX plugin is not installed")?;
            environment
                .register_ep_library(EP_NAME, &plugin)
                .map_err(|error| format!("register {}: {error}", plugin.display()))
        })
        .clone()?;
    environment
        .devices()
        .find(|device| device.ep().is_ok_and(|ep| ep == EP_NAME))
        .ok_or_else(|| "the TensorRT-RTX plugin lists no supported GPU".to_string())
}

/// One Run on zeros, a dynamic graph at each shape [`PROFILES`] warms. The
/// first Run of a fresh engine builds kernels (2.0 s for BiRefNet against 0.25
/// s after it, RTX 4070): paid here, not by a click. MIGraphX compiles one
/// program per input shape, so the same Runs fill its cache.
pub(crate) fn run_once(model: &Path, session: &mut ort::session::Session) -> ort::Result<()> {
    match profile(model) {
        Some((_, _, warm)) => warm
            .iter()
            .try_for_each(|shape| run_at(session, Some(shape))),
        None => run_at(session, None),
    }
}

fn run_at(session: &mut ort::session::Session, shape: Option<&str>) -> ort::Result<()> {
    use ort::value::{DynValue, Tensor, TensorElementType, ValueType};
    let given = |name: &str| -> Option<Vec<i64>> {
        let dims = shape?
            .split(',')
            .find_map(|input| input.strip_prefix(name)?.strip_prefix(':'))?;
        dims.split('x').map(|dim| dim.parse().ok()).collect()
    };
    let mut inputs: Vec<(String, DynValue)> = Vec::new();
    for outlet in session.inputs() {
        let ValueType::Tensor { ty, shape, .. } = outlet.dtype() else {
            return Ok(());
        };
        let dims: Vec<i64> =
            given(outlet.name()).unwrap_or_else(|| shape.iter().map(|dim| (*dim).max(1)).collect());
        let count = dims.iter().product::<i64>() as usize;
        let value = match ty {
            TensorElementType::Float32 => Tensor::from_array((dims, vec![0f32; count]))?.into_dyn(),
            TensorElementType::Float16 => {
                Tensor::from_array((dims, vec![half::f16::ZERO; count]))?.into_dyn()
            }
            _ => return Ok(()),
        };
        inputs.push((outlet.name().to_string(), value));
    }
    session.run(inputs).map(drop)
}

/// Compile `model`'s engine, then load it and run it once, so its runtime
/// cache holds the kernels the first session would otherwise build. Minutes
/// for BiRefNet; the caller runs it at rest, or while a mask waits for it.
/// `Ok(false)` when nothing was left to compile.
pub fn compile(model: &Path) -> Result<bool> {
    let consumer = routed_consumer(model).ok_or_else(|| {
        PhotoStyleError::Inference(format!("{} is not a TensorRT-RTX graph", model.display()))
    })?;
    let slot = slot(model).ok_or_else(|| {
        PhotoStyleError::Inference("the TensorRT-RTX plugin is not installed".to_string())
    })?;
    // An engine of an earlier plugin, model or runtime weighs a gigabyte.
    let reclaimed = slot.reclaim_superseded();
    if reclaimed.files > 0 {
        redlnx_common::trace_event!(
            "tensorrt_rtx_reclaimed",
            "model={} files={} bytes={}",
            redlnx_common::trace::quoted(&(model.display()).to_string()),
            reclaimed.files,
            reclaimed.bytes
        );
    }
    let Some(staged) = slot.stage() else {
        return Ok(false);
    };
    let directory = staged.path().to_path_buf();
    std::fs::create_dir_all(&directory).map_err(|error| {
        PhotoStyleError::Inference(format!("create {}: {error}", directory.display()))
    })?;
    let started = std::time::Instant::now();
    let builder = crate::runtime::tensorrt_rtx_builder(model, consumer, &directory)?;
    ort::compiler::ModelCompiler::new(builder)
        .and_then(|compiler| compiler.with_model_from_file(model))
        .and_then(|compiler| compiler.compile_to_file(context_model(&directory)))
        .map_err(|error| {
            PhotoStyleError::Inference(format!(
                "compile {} for TensorRT-RTX: {error}",
                model.display()
            ))
        })?;
    let compiled_s = started.elapsed().as_secs_f32();
    let loading = std::time::Instant::now();
    let mut session = crate::runtime::tensorrt_rtx_session(model, consumer, &directory)?;
    let first_load_s = loading.elapsed().as_secs_f32();
    let running = std::time::Instant::now();
    run_once(model, &mut session).map_err(|error| {
        PhotoStyleError::Inference(format!("run the compiled {}: {error}", model.display()))
    })?;
    // Windows renames the staged directory only with its files closed.
    drop(session);
    redlnx_common::trace_event!(
        "tensorrt_rtx_engine_compiled",
        "consumer={} model={} compiled_s={} first_load_s={} first_run_ms={}",
        consumer,
        redlnx_common::trace::quoted(&(model.display()).to_string()),
        compiled_s,
        first_load_s,
        running.elapsed().as_millis()
    );
    Ok(staged.publish().is_some())
}
