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

//! Process-start ONNX Runtime setup, and where every model file is found.
//!
//! `configure_onnxruntime_runtime` runs once in `main`, before any session:
//! it promotes the flavours an install staged
//! (`runtime_install::apply_pending_installs`), picks one core
//! (`redlnx_ml::resolve_core_dylib_where`) and puts its directory first on the
//! library search path. On a fresh install that core is the CPU build the
//! bundle carries in `gen/runtime` (Windows, macOS); Linux carries none until
//! a flavour is installed. The `resolve_*` functions look for bundled and
//! downloaded models in the directories `redlnx_ml::managed_runtime_search_dirs`
//! lists and a Linux package's resource directory (`collect_runtime_dirs`).

use crate::app_paths::{
    default_runtime_assets_dir, default_runtime_settings_path, load_runtime_settings,
};
use crate::command_support::security_block::{self, Feature};
use crate::runtime_install::RuntimeInventory;
use crate::types::RuntimeSettings;
use redlnx_common::hardware_offer;
use redlnx_ml::{ORT_DYLIB_FILE, first_existing_runtime_file as find_first_existing_file};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
const ORT_CUDA_PROVIDER_FILE: &str = "onnxruntime_providers_cuda.dll";
#[cfg(target_os = "macos")]
const ORT_CUDA_PROVIDER_FILE: &str = "libonnxruntime_providers_cuda.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_CUDA_PROVIDER_FILE: &str = "libonnxruntime_providers_cuda.so";

#[cfg(target_os = "windows")]
const ORT_ROCM_PROVIDER_FILE: &str = "onnxruntime_providers_rocm.dll";
#[cfg(target_os = "macos")]
const ORT_ROCM_PROVIDER_FILE: &str = "libonnxruntime_providers_rocm.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_ROCM_PROVIDER_FILE: &str = "libonnxruntime_providers_rocm.so";

#[cfg(target_os = "windows")]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "onnxruntime_providers_migraphx.dll";
#[cfg(target_os = "macos")]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "libonnxruntime_providers_migraphx.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_MIGRAPHX_PROVIDER_FILE: &str = "libonnxruntime_providers_migraphx.so";

#[cfg(target_os = "windows")]
const ORT_WEBGPU_PROVIDER_FILE: &str = "onnxruntime_providers_webgpu.dll";
#[cfg(target_os = "macos")]
const ORT_WEBGPU_PROVIDER_FILE: &str = "libonnxruntime_providers_webgpu.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_WEBGPU_PROVIDER_FILE: &str = "libonnxruntime_providers_webgpu.so";

#[cfg(target_os = "windows")]
const ORT_WEBGPU_DAWN_FILE: &str = "webgpu_dawn.dll";
#[cfg(target_os = "windows")]
const ORT_DXCOMPILER_FILE: &str = "dxcompiler.dll";

#[cfg(target_os = "windows")]
const ORT_SHARED_PROVIDER_FILE: &str = "onnxruntime_providers_shared.dll";
#[cfg(target_os = "macos")]
const ORT_SHARED_PROVIDER_FILE: &str = "libonnxruntime_providers_shared.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const ORT_SHARED_PROVIDER_FILE: &str = "libonnxruntime_providers_shared.so";

const SCENE_MODEL_FILE: &str = "scene_classifier.onnx";
const CULL_FACE_DETECTOR_MODEL_FILE: &str = "cull_face_detector.onnx";
// Newest first; older installs still ship the 2023mar file. All variants share
// input shape and output tensor names, so the decoder in
// `cull_face_detector.rs` reads any of them.
const CULL_FACE_DETECTOR_ALIASES: [&str; 3] = [
    "face_detection_yunet_n_2024.onnx",
    "face_detection_yunet_2023mar.onnx",
    "yunet.onnx",
];
const CULL_EYE_MODEL_FILE: &str = "open_closed_eye.onnx";
// RawNIND linear-RGB raw denoiser (UtNet2 U-Net, ~31 MB), looked up in every
// runtime dir and its `models/`. The training filename stays an alias so an
// un-renamed export still resolves.
const RAW_DENOISER_MODEL_FILE: &str = "raw_denoiser.onnx";
const RAW_DENOISER_MODEL_ALIASES: [&str; 1] = ["REF_prgb_denoiser_iter3900000.onnx"];
const RAW_DENOISER_BAYER_MODEL_FILE: &str = "raw_denoiser_bayer.onnx";
pub const BIREFNET_MODEL_FILE: &str = "birefnet-general-fp16.onnx";
pub const BIREFNET_FALLBACK_MODEL_FILE: &str = "birefnet_lite_fp16.onnx";
/// General as ORT's WebGPU provider runs it: each Split wider than a shader
/// binds as Slices, each Sum as Adds; bit-identical to the original on CUDA.
pub const BIREFNET_WEBGPU_MODEL_FILE: &str = "birefnet-general-fp16-webgpu.onnx";
/// BiRefNet_dynamic (MIT) exported at a fixed 512 input in fp16: the Subject
/// of the cards that do not hold Lite.
pub const BIREFNET_DYNAMIC_MODEL_FILE: &str = "birefnet-dynamic-512-fp16.onnx";
/// BiRefNet lite (MIT) exported at a fixed 512 input in fp32: the Subject of
/// the machines whose subject model runs on the CPU or on WebGPU, drawn on the
/// frame and again on the subject's box.
pub const BIREFNET_LITE_512_MODEL_FILE: &str = "birefnet-lite-512-fp32.onnx";

/// The directory a Linux package (deb, rpm, Flatpak) installs the bundle's
/// resources in, `<prefix>/lib/<productName>` beside `<prefix>/bin`.
const LINUX_RESOURCE_DIR: &str = "RedLnx";

/// The directories models, packs and runtime files are looked up in:
/// [`redlnx_ml::managed_runtime_search_dirs`], with a Linux package's
/// resource directory ahead of its executable's.
fn collect_runtime_dirs() -> Vec<PathBuf> {
    let mut dirs = redlnx_ml::managed_runtime_search_dirs();
    if cfg!(target_os = "linux")
        && let Some(bin) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
        && let Some(prefix) = bin.parent()
    {
        let resources = prefix.join("lib").join(LINUX_RESOURCE_DIR);
        if !dirs.contains(&resources) {
            let at = dirs
                .iter()
                .position(|dir| *dir == bin)
                .unwrap_or(dirs.len());
            dirs.insert(at, resources);
        }
    }
    dirs
}

/// Whether the sessions run on ORT's WebGPU provider: the graphs rewritten
/// for it serve there.
fn webgpu_sessions() -> bool {
    // MIGraphX serves only the graphs it compiled; the provider behind it
    // runs every other one.
    redlnx_ml::provider_fallback_chain()
        .iter()
        .find(|provider| *provider != redlnx_ml::migraphx::LABEL)
        .is_some_and(|provider| provider == "Vulkan")
}
pub const MATTING_PORTRAIT_MODEL_FILE: &str = "birefnet-portrait-fp16.onnx";
pub const MATTING_FINE_MODEL_FILE: &str = "birefnet-matting-fp32.onnx";
/// The Fine matting graph lightened: its deformable convolutions' Einsums as
/// 1x1 Conv, the constants folded, fp16 with GridSample fp32 (0.011% of the
/// pixels change side against the fp32; CUDA 434 -> 276 ms and 6.0 -> 3.0 GB,
/// DirectML 2058 -> 273 ms and 11.5 -> 5.5 GB).
pub const MATTING_FINE_FP16_MODEL_FILE: &str = "birefnet-matting-fp16.onnx";
/// The same with each GridSample written as its bilinear gathers: ORT's
/// WebGPU provider has no GridSample, and without it this is the only matting
/// WebGPU runs (1074 ms, 6.0 GB). Slower than the native GridSample elsewhere.
pub const MATTING_FINE_GATHER_MODEL_FILE: &str = "birefnet-matting-fp16-gather.onnx";
/// The Fine matting graph in fp16 with every LayerNorm in fp32, the one
/// TensorRT-RTX runs: it does not fuse the LayerNorms CUDA computes in fp32,
/// and in fp16 their variance overflows.
pub const MATTING_FINE_TRT_MODEL_FILE: &str = "birefnet-matting-fp16-ln32.onnx";
pub const LIGHT_MATTING_RVM_MODEL_FILE: &str = "rvm_mobilenetv3_fp32.onnx";
/// ViTMatte-S exported in-house at a fixed 512 tile: the Subject's edge
/// refiner where the hair matting does not fit.
pub const VITMATTE_MODEL_FILE: &str = "vitmatte-small-512-fp32.onnx";

pub fn resolve_vitmatte_model_path() -> Option<PathBuf> {
    find_matting_model_file(VITMATTE_MODEL_FILE)
}
/// ViTMatte-B (`Xenova/vitmatte-base-composition-1k`, free input size): the
/// sky's edge and the crowns near it, matted behind the landscape model.
pub const SKY_EDGE_MODEL_FILE: &str = "vitmatte-base-fp32.onnx";

/// The sky's edge matte applies here: its model is installed, the System
/// Check offers it to this machine, and the landscape model draws the
/// vegetation it reads. Elsewhere the sky keeps the edge it had.
pub fn resolve_sky_edge_model_path() -> Option<PathBuf> {
    resolve_sky_mask_model_path().filter(|sky| !sky.ends_with(SKY_ONLY_MASK_MODEL_FILE))?;
    let model = find_matting_model_file(SKY_EDGE_MODEL_FILE)?;
    offered_model_files()
        .contains(&SKY_EDGE_MODEL_FILE)
        .then_some(model)
}
/// BiRefNet HR-matting exported at a 1024 input in FP16, its deformable
/// convolutions as gathers over groups of taps: the Subject's edge at the
/// photo's own size where the hair matting runs on the GPU.
pub const HR_MATTING_MODEL_FILE: &str = "birefnet-hr-matting-1024-fp16.onnx";
pub fn resolve_hr_matting_model_path() -> Option<PathBuf> {
    find_matting_model_file(HR_MATTING_MODEL_FILE)
}
pub const LIGHT_MATTING_MODNET_MODEL_FILE: &str = "modnet-fp32.onnx";
pub const DEPTH_MODEL_FILE: &str = "depth-anything-v2-small-fp16.onnx";
/// The same graph with ORT's contrib attention written as standard ONNX, the
/// one TensorRT-RTX runs: its importer refuses MultiHeadAttention and with it
/// the whole graph.
pub const DEPTH_TRT_MODEL_FILE: &str = "depth-anything-v2-small-fp16-plain.onnx";
pub const SAM_MODEL_FILE: &str = "efficient-sam-ti-2025apr.onnx";
/// ZIM ViT-B (NAVER, CC BY 4.0): the encoder with its Einsums as MatMuls in
/// fp16, the published decoder; the planes between them in fp16 (`zim.rs`).
pub const ZIM_ENCODER_MODEL_FILE: &str = "zim-vitb-encoder-fp16-f16out.onnx";
pub const ZIM_DECODER_MODEL_FILE: &str = "zim-vitb-decoder-f16in.onnx";
/// UperNet with the sky and the other landscape planes; v2 counts the
/// ADE20K sidewalk as Artificial ground (`models/upernet_landscape.py`).
pub const SKY_MASK_MODEL_FILE: &str = "upernet_convnext_large_landscape_768_v2_fp16.onnx";
/// The first landscape file: still serves every plane until v2 is installed.
pub const LEGACY_SKY_MASK_MODEL_FILE: &str = "upernet_convnext_large_landscape_768_fp16.onnx";
/// The earlier sky-only file: still serves the sky until the download above.
pub const SKY_ONLY_MASK_MODEL_FILE: &str = "upernet_convnext_large_sky_768_fp16.onnx";
/// The face parser with its global pools written as GlobalAveragePool, which
/// every GPU provider computes correctly (`models/face_parser_gpu.py`).
pub const FACE_PARSER_MODEL_FILE: &str = "parsing_resnet18_gpu.onnx";
/// The same parser in fp16, the one TensorRT-RTX runs: it keeps a graph's own
/// types, and in fp32 it runs no faster than CUDA.
pub const FACE_PARSER_TRT_MODEL_FILE: &str = "parsing_resnet18_gpu-fp16.onnx";
/// The published parser: right on CPU and CUDA, wrong on WebGPU.
pub const LEGACY_FACE_PARSER_MODEL_FILE: &str = "parsing_resnet18.onnx";
/// ArcFace R50 (InsightFace, WebFace600K) in fp16 with a symbolic batch: the
/// people index's recognizer. Its weights are for non-commercial use.
pub const FACE_RECOGNIZER_MODEL_FILE: &str = "w600k_r50_fp16.onnx";
/// YOLOv8n-face at a fixed batch of four 1024 px squares: the people index's
/// detector, bundled.
pub const FACE_INDEX_DETECTOR_MODEL_FILE: &str = "face_detection_yolov8n_1024x4.onnx";
/// SFace with a symbolic batch: the people index's bundled recognizer, where
/// ArcFace R50 is not installed.
pub const FACE_INDEX_SFACE_MODEL_FILE: &str = "face_recognition_sface_2021dec_dyn.onnx";
pub const GEOCALIB_MODEL_FILE: &str = "geocalib-perspective-field-pinhole.onnx";
/// The same network in fp16, the one TensorRT-RTX runs: over a range of frame
/// shapes it computes the fp32 graph's strip depthwise convolutions wrong,
/// the fp16 ones right.
pub const GEOCALIB_TRT_MODEL_FILE: &str = "geocalib-perspective-field-pinhole-fp16.onnx";

/// Environment variables removed from the NR worker's environment: it receives
/// its configuration through the NR plan, never through these.
pub const LEGACY_NR_ENV_KEYS: [&str; 6] = [
    "REDLNX_AI_DENOISE_MODEL",
    "REDLNX_AI_DENOISE_BAYER_MODEL",
    "REDLNX_AI_DENOISE_VARIANT",
    "REDLNX_DEVICE",
    "REDLNX_ENGINE_PRIORITY",
    "ORT_DYLIB_PATH",
];

pub struct RuntimePaths {
    pub ort_dylib_path: Option<PathBuf>,
    pub cuda_provider_path: Option<PathBuf>,
    pub rocm_provider_path: Option<PathBuf>,
    pub migraphx_provider_path: Option<PathBuf>,
    pub webgpu_provider_path: Option<PathBuf>,
    pub shared_provider_path: Option<PathBuf>,
}

/// Bring up the ONNX Runtime for this process, in this order: activate what
/// the last install staged, choose one core, publish exactly its directory,
/// initialise.
///
/// Promotion precedes any dylib resolution because Windows refuses to rename a
/// directory the process holds. Only the chosen core's directory goes on the
/// search path: a second flavour's dependencies beside it can bind a CUDA
/// provider to WebGPU's Dawn.
pub fn configure_onnxruntime_runtime() {
    configure_onnxruntime_runtime_with(&load_runtime_settings(&default_runtime_settings_path()));
}

/// [`configure_onnxruntime_runtime`] over given settings: a headless bench
/// pins a device without rewriting the user's saved settings.
pub fn configure_onnxruntime_runtime_with(settings: &RuntimeSettings) {
    // The saved device/priority reach the flavour order through the
    // environment, because this runs before `AppState` exists. Re-applying
    // from `AppState` later is idempotent.
    apply_runtime_settings_environment(settings);

    let runtime_dir = default_runtime_assets_dir();
    // SAFETY: edition-2024 `set_var` is `unsafe` because of cross-thread
    // races. This function runs once during startup before the Tauri runtime
    // (and thus any user-facing thread) has spawned.
    unsafe {
        std::env::set_var("REDLNX_RUNTIME_DIR", &runtime_dir);
    }

    for flavour in crate::runtime_install::apply_pending_installs(&runtime_dir) {
        tracing::info!(
            flavour = flavour.id(),
            "activated the ONNX Runtime staged by the last install"
        );
    }

    let core =
        redlnx_ml::resolve_core_dylib_where(&|dir| crate::runtime_install::dir_is_complete(dir));
    let device = settings.device.trim().to_ascii_lowercase();
    // Log the inputs of the pick beside its outcome: they (saved order, what is
    // complete on disk) change between boots.
    let inventory = RuntimeInventory::scan_at(&runtime_dir);
    tracing::info!(
        device = %device,
        order = %settings.engine_priority.join(","),
        installed = %inventory
            .flavours
            .iter()
            .map(|state| format!(
                "{}={}",
                state.flavour.id(),
                match (state.installed, state.pending) {
                    (true, true) => "complete+pending",
                    (true, false) => "complete",
                    (false, true) => "pending",
                    (false, false) => "absent",
                }
            ))
            .collect::<Vec<_>>()
            .join(" "),
        legacy_root_core = inventory.legacy_core.is_some(),
        "ONNX Runtime flavour selection inputs"
    );
    // Off the startup path: opening a runtime's files can wait on a scanner.
    let probed = inventory.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("runtime-file-probe".to_string())
        .spawn(move || record_refused_runtime_files(&probed))
    {
        tracing::warn!(%error, "runtime file probe did not start");
    }
    if let Some(requested) = crate::runtime_install::RuntimeFlavour::from_engine_id(&device)
        && !inventory.installed(requested)
    {
        tracing::warn!(
            device = %device,
            "device={device} but its runtime is not installed under <runtime>/{}/; the \
             bootstrap runtime is loaded instead and inference falls back loudly",
            requested.id()
        );
    }

    if let Some(dylib_path) = core.as_ref() {
        // SAFETY: same startup-only justification as the block above.
        unsafe {
            std::env::set_var("ORT_DYLIB_PATH", dylib_path);
        }
        if let Some(parent) = dylib_path.parent() {
            redlnx_ml::prepend_path_dir(parent);
            prepend_library_path_dir(parent);
        }
        tracing::info!(
            dylib = %dylib_path.display(),
            "ONNX Runtime core selected for this process"
        );
    } else {
        tracing::warn!("no managed ONNX Runtime core found; ORT falls back to the system loader");
    }

    if let Err(error) = redlnx_ml::initialize_onnxruntime(core.as_deref()) {
        tracing::warn!(error = %error, "failed to initialize ONNX Runtime environment");
    }
}

/// List under the runtime's security blocks a required file of a runtime
/// RedLnx installed that does not open: quarantined in place, refused by an
/// antivirus or a policy after the install, or gone from the folder.
/// Reinstalling the engine is the retry.
fn record_refused_runtime_files(inventory: &RuntimeInventory) {
    for state in inventory
        .flavours
        .iter()
        .filter(|state| state.installed || state.damaged)
    {
        let dir = crate::runtime_install::flavour_dir(&inventory.root, state.flavour);
        let scope = Some(state.flavour.engine_id());
        for file in state.flavour.required_files() {
            let path = dir.join(file);
            match std::fs::File::open(&path) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    security_block::record_missing(Feature::Runtime, scope, &path, &error);
                }
                Err(error) => {
                    security_block::record(Feature::Runtime, scope, &path, &error);
                }
            }
        }
    }
}

pub fn apply_runtime_settings_environment(settings: &RuntimeSettings) {
    redlnx_common::resource_budget::configure(settings.memory_percent);
    let onnx_priority = if settings.device == "ncnn-vulkan" {
        RuntimeSettings::default().engine_priority
    } else {
        settings.engine_priority.clone()
    };
    // SAFETY: invoked from the Tauri command handler when the user
    // changes runtime settings. Provider selection in `redlnx_ml` reads
    // these vars only at session-start / first-inference time on a
    // dedicated worker. Changes take effect at process restart, so racing
    // readers cannot observe a torn write here.
    unsafe {
        // `custom` is `auto` over the user's own order; `auto`'s order is
        // already the app's (`RuntimeSettings::normalized`).
        std::env::set_var(
            "REDLNX_DEVICE",
            if matches!(settings.device.as_str(), "ncnn-vulkan" | "custom") {
                "auto"
            } else {
                settings.device.trim()
            },
        );
        std::env::set_var(
            "REDLNX_ENGINE_PRIORITY",
            onnx_priority
                .iter()
                .filter(|engine| engine.as_str() != "ncnn-vulkan")
                .cloned()
                .collect::<Vec<_>>()
                .join(","),
        );
        std::env::set_var(
            "REDLNX_SUBJECT_MODEL",
            settings.subject_model.trim().to_ascii_lowercase(),
        );
        std::env::set_var(
            "REDLNX_EMBEDDING_MODEL",
            settings.embedding_model.trim().to_ascii_lowercase(),
        );
        // Matting tier, matting model and light-matting model are not projected
        // from settings: every install runs Auto, and the variables are only a
        // diagnostic override (`mask_light_smoke --tier`).
        // The ingest probe has no AppState: this is how the privacy switch
        // reaches it (`crate::privacy`).
        std::env::set_var(
            crate::privacy::INDEX_GPS_ENV,
            if settings.index_gps { "1" } else { "0" },
        );
        // Exports are encoded in the render crate, which has no settings
        // state either (`crate::privacy`).
        std::env::set_var(
            redlnx_render::EXPORT_IDENTITY_ENV,
            if settings.export_identity_metadata {
                "1"
            } else {
                "0"
            },
        );
    }
    let proxy_url = settings.proxy_url.trim();
    redlnx_ml::download::set_proxy((!proxy_url.is_empty()).then(|| {
        redlnx_ml::download::ManualProxy {
            url: proxy_url.to_string(),
            username: settings.proxy_username.trim().to_string(),
            password: settings.proxy_password.clone(),
        }
    }));
}

pub fn detect_runtime_paths() -> RuntimePaths {
    let runtime_dirs = collect_runtime_dirs();
    let provider_dirs = collect_provider_runtime_dirs(&runtime_dirs);
    RuntimePaths {
        // The core dylib has its own precedence (`redlnx_ml::resolve_core_dylib`):
        // a flavor installed from Settings outranks the staged bootstrap, while
        // the dirs above keep their bundled-first order for every other asset.
        ort_dylib_path: redlnx_ml::resolve_core_dylib(),
        cuda_provider_path: find_first_existing_file(&provider_dirs, ORT_CUDA_PROVIDER_FILE),
        rocm_provider_path: find_first_existing_file(&provider_dirs, ORT_ROCM_PROVIDER_FILE),
        migraphx_provider_path: find_first_existing_file(
            &provider_dirs,
            ORT_MIGRAPHX_PROVIDER_FILE,
        ),
        webgpu_provider_path: find_webgpu_runtime_file(&provider_dirs),
        shared_provider_path: find_first_existing_file(&provider_dirs, ORT_SHARED_PROVIDER_FILE),
    }
}

/// Diagnostic snapshot of every runtime directory we search and which model
/// files exist there. Returned as a multi-line string for logging at startup.
pub fn debug_resource_resolution_report() -> String {
    let mut lines = vec!["resource resolution report:".to_string()];
    for (idx, dir) in collect_runtime_dirs().into_iter().enumerate() {
        let dir_exists = dir.exists();
        let scene = dir.join(SCENE_MODEL_FILE);
        let scene_models = dir.join("models").join(SCENE_MODEL_FILE);
        let face_det = dir.join(CULL_FACE_DETECTOR_MODEL_FILE);
        let face_det_alias = dir.join(CULL_FACE_DETECTOR_ALIASES[0]);
        let face_det_models = dir.join("models").join(CULL_FACE_DETECTOR_ALIASES[0]);
        let ort = dir.join(ORT_DYLIB_FILE);
        lines.push(format!(
            "  [{idx}] dir='{}' exists={} | scene={} | scene_in_models={} | face_det={} | face_det_models={} | face_det_alias={} | ort_dll={}",
            dir.display(),
            dir_exists,
            scene.exists(),
            scene_models.exists(),
            face_det.exists(),
            face_det_models.exists(),
            face_det_alias.exists(),
            ort.exists(),
        ));
    }
    lines.push(format!(
        "resolved scene_classifier_model_path = {:?}",
        resolve_scene_classifier_model_path()
    ));
    lines.push(format!(
        "resolved cull_face_detector_model_path = {:?}",
        resolve_cull_face_detector_model_path()
    ));
    lines.push(format!(
        "resolved cull_eye_model_path = {:?}",
        resolve_cull_eye_model_path()
    ));
    let runtime_paths = detect_runtime_paths();
    lines.push(format!(
        "resolved onnxruntime provider paths: cuda={:?} rocm={:?} migraphx={:?} webgpu={:?} shared={:?}",
        runtime_paths.cuda_provider_path,
        runtime_paths.rocm_provider_path,
        runtime_paths.migraphx_provider_path,
        runtime_paths.webgpu_provider_path,
        runtime_paths.shared_provider_path,
    ));
    lines.join("\n")
}

pub fn resolve_scene_classifier_model_path() -> Option<PathBuf> {
    if let Ok(explicit_model_path) = std::env::var("REDLNX_SCENE_MODEL_PATH") {
        let explicit_candidate = PathBuf::from(explicit_model_path);
        if explicit_candidate.exists() {
            return Some(explicit_candidate);
        }
    }

    // `models/` across every runtime dir before any bare-dir copy: the
    // installer and the engine resolver (`crates/engine/src/pipeline/io.rs`)
    // use `<runtime>/models/`, and a stale bare copy (an old flat 20-class
    // model) must not win. `main.rs` pins this result into
    // REDLNX_SCENE_MODEL_PATH for every other consumer.
    let dirs = collect_runtime_dirs();
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(dirs.len() * 2);
    for dir in &dirs {
        candidates.push(dir.join("models").join(SCENE_MODEL_FILE));
    }
    for dir in &dirs {
        candidates.push(dir.join(SCENE_MODEL_FILE));
    }

    candidates.into_iter().find(|path| path.exists())
}

/// Resolve the bundled RawNIND raw-denoiser ONNX model. Product callers carry
/// this typed path in `NrExecutionPlan`; command-line diagnostics inject their
/// own path directly.
pub fn resolve_raw_denoiser_model_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join(RAW_DENOISER_MODEL_FILE));
        candidates.push(dir.join("models").join(RAW_DENOISER_MODEL_FILE));
        for alias in RAW_DENOISER_MODEL_ALIASES {
            candidates.push(dir.join(alias));
            candidates.push(dir.join("models").join(alias));
        }
    }

    candidates.into_iter().find(|path| path.exists())
}

/// Resolve the joint Bayer denoise+demosaic asset independently from linear.
pub fn resolve_raw_denoiser_bayer_model_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join(RAW_DENOISER_BAYER_MODEL_FILE));
        candidates.push(dir.join("models").join(RAW_DENOISER_BAYER_MODEL_FILE));
    }
    candidates.into_iter().find(|path| path.exists())
}

/// The graphs on disk TensorRT-RTX would run here, its engine compiled or not:
/// the masks' among the mask models, the NR's in the directory the NR plan
/// names, the ones the app ships beside the scene classifier, the search
/// model's in its cache.
pub fn tensorrt_rtx_graphs() -> Vec<PathBuf> {
    let parent = |path: PathBuf| path.parent().map(Path::to_path_buf);
    let nr_dir = resolve_raw_denoiser_model_path()
        .or_else(resolve_raw_denoiser_bayer_model_path)
        .and_then(parent);
    let shipped_dir = resolve_scene_classifier_model_path().and_then(parent);
    let in_dir = |dir: &Option<PathBuf>, file: &str| {
        dir.as_ref()
            .map(|dir| dir.join(file))
            .filter(|path| path.is_file())
    };
    redlnx_ml::tensorrt_rtx::ROUTED_GRAPHS
        .iter()
        .filter_map(|(file, consumer)| match *consumer {
            "sensor-denoise" => in_dir(&nr_dir, file),
            "scene_classifier" => in_dir(&shipped_dir, file),
            "mask_face_detect" => resolve_cull_face_detector_model_path()
                .filter(|path| path.file_name().is_some_and(|name| name == *file)),
            "clip_visual" | "clip_textual" => {
                let tower = if *consumer == "clip_visual" {
                    "visual"
                } else {
                    "textual"
                };
                Some(
                    redlnx_ml::clip::clip_cache_dir(redlnx_ml::clip::search_model())
                        .join(tower)
                        .join(file),
                )
                .filter(|path| path.is_file())
            }
            _ => find_matting_model_file(file),
        })
        .collect()
}

pub fn build_nr_execution_plan(
    settings: &RuntimeSettings,
) -> redlnx_render::nr_execution::NrExecutionPlan {
    use redlnx_ml::ProviderProbe;
    use redlnx_render::nr_execution::{
        AdapterVendor, HostPlatform, NrAdapterIdentity, NrExecutionPlan, NrModelPaths, NrPlanInput,
        NrProvider, NrRuntimeIdentity, ShaderBackend,
    };

    let adapter = {
        #[cfg(feature = "gpu")]
        {
            // Warm-only: the shader identity attaches once the off-thread
            // warmup initialized WGPU and is absent before; building the plan
            // must not pay a cold adapter enumeration on the main thread.
            redlnx_render::gpu::probe::adapter_snapshot_warm().map_or_else(
                NrAdapterIdentity::unavailable,
                |snapshot| {
                    let backend = ShaderBackend::from_wgpu_label(&snapshot.backend);
                    NrAdapterIdentity {
                        name: snapshot.name,
                        // Metal reports no PCI ids, an Intel Mac's GPU
                        // included: every Mac takes Apple's chain.
                        vendor: if backend == ShaderBackend::Metal {
                            AdapterVendor::Apple
                        } else {
                            AdapterVendor::from_pci(snapshot.vendor)
                        },
                        device: snapshot.device,
                        backend,
                        driver: snapshot.driver,
                    }
                },
            )
        }
        #[cfg(not(feature = "gpu"))]
        {
            NrAdapterIdentity::unavailable()
        }
    };
    let mut available: Vec<NrProvider> = redlnx_ml::provider_snapshots()
        .into_iter()
        .filter(|snapshot| {
            snapshot.assets_present && !matches!(snapshot.probe, ProviderProbe::Rejected { .. })
        })
        .filter_map(|snapshot| match snapshot.provider {
            "CUDA" => Some(NrProvider::Cuda),
            "ROCm" => Some(NrProvider::Rocm),
            "MIGraphX" => Some(NrProvider::MiGraphX),
            "Vulkan" => Some(NrProvider::WebGpu),
            "DirectML" => Some(NrProvider::DirectMl),
            "CoreML" => Some(NrProvider::CoreMl),
            _ => None,
        })
        .collect();
    let ncnn = match ncnn_plan_for_adapter(&adapter) {
        Ok(plan) => plan,
        Err(error) => {
            tracing::warn!(%error, "ncnn Vulkan probe rejected; existing NR provider chain remains available");
            None
        }
    };
    if ncnn.is_some() {
        available.push(NrProvider::NcnnVulkan);
    }
    NrExecutionPlan::resolve(NrPlanInput {
        host: HostPlatform::current(),
        device: settings.device.clone(),
        priority: settings.engine_priority.clone(),
        runtime: NrRuntimeIdentity {
            dylib_path: redlnx_ml::loaded_core_path(),
            build: format!("ort-api-{}", redlnx_ml::ORT_API_MINOR),
        },
        adapter,
        available,
        models: NrModelPaths {
            linear: resolve_raw_denoiser_model_path(),
            bayer: resolve_raw_denoiser_bayer_model_path(),
        },
        ncnn,
    })
}

pub fn ncnn_plan_for_adapter(
    adapter: &redlnx_render::nr_execution::NrAdapterIdentity,
) -> Result<Option<redlnx_render::nr_execution::NcnnPlan>, String> {
    use redlnx_render::nr_execution::{
        AdapterVendor, NcnnDevice, NcnnPlan, ShaderBackend, matching_ncnn_device,
    };
    // The render opens on another backend only where Vulkan offers no usable
    // device or its driver failed the probe; ncnn would load that driver here.
    if adapter.backend != ShaderBackend::Vulkan {
        return Ok(None);
    }
    // Apple: the denoise chain is CoreML, then WebGPU on Metal, on every Mac.
    if matches!(
        adapter.vendor,
        AdapterVendor::Nvidia
            | AdapterVendor::Apple
            | AdapterVendor::Other
            | AdapterVendor::Unavailable
    ) {
        return Ok(None);
    }
    let model_dir = collect_runtime_dirs()
        .into_iter()
        .flat_map(|dir| [dir.join("models/ncnn"), dir.join("ncnn")])
        .find(|dir| {
            ["ansel", "treenet-bayer", "treenet-xtrans"]
                .iter()
                .all(|stem| {
                    dir.join(format!("{stem}.param")).is_file()
                        && dir.join(format!("{stem}.bin")).is_file()
                })
        });
    let Some(model_dir) = model_dir else {
        return Ok(None);
    };
    static DEVICES: std::sync::OnceLock<Result<Vec<NcnnDevice>, String>> =
        std::sync::OnceLock::new();
    let devices = DEVICES.get_or_init(|| {
        let output =
            std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
                .arg("--nr-ncnn-probe")
                .output()
                .map_err(|e| format!("start isolated ncnn Vulkan probe: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "isolated ncnn Vulkan probe exited {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("decode isolated ncnn probe: {e}"))
    });
    let device = matching_ncnn_device(adapter, devices.as_ref().map_err(Clone::clone)?);
    Ok(device.map(|device| NcnnPlan {
        device,
        model_dir,
        cache_dir: default_runtime_assets_dir().join("cache/ncnn"),
    }))
}

/// The argument the app answers with [`run_gpu_probe_child`].
pub const GPU_PROBE_ARG: &str = "--gpu-probe";
/// Opening a device takes about a second; a driver still silent here hangs.
#[cfg(feature = "gpu")]
const GPU_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// Starts the line the probe prints once its device is open.
#[cfg(feature = "gpu")]
const GPU_PROBE_OPENED: &str = "gpu-probe opened: ";

/// The child side: the render context opened on `backend` alone.
#[cfg(feature = "gpu")]
pub fn run_gpu_probe_child(backend: Option<String>) -> std::process::ExitCode {
    use std::process::ExitCode;
    let Some(backend) = backend else {
        eprintln!("usage: {GPU_PROBE_ARG} <vulkan|dx12>");
        return ExitCode::from(2);
    };
    // A crash ends the process at once, with no error window to dismiss.
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
        }
        const SEM_FAILCRITICALERRORS: u32 = 0x1;
        const SEM_NOGPFAULTERRORBOX: u32 = 0x2;
        // SAFETY: sets a flag of this process; no pointer is involved.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    }
    // The app ends a probe past its time; this ends one whose app is gone.
    std::thread::spawn(|| {
        std::thread::sleep(GPU_PROBE_TIMEOUT * 2);
        std::process::abort();
    });
    if let Err(error) = redlnx_render::gpu::context::pin_backends(&backend) {
        eprintln!("{error}");
        return ExitCode::from(2);
    }
    match redlnx_render::gpu::context::try_init() {
        Some(gpu) => {
            println!(
                "{GPU_PROBE_OPENED}{} ({:?})",
                gpu.adapter_name, gpu.adapter_info.device_type
            );
            ExitCode::SUCCESS
        }
        None => ExitCode::FAILURE,
    }
}

/// Open `backend` in a child process: the adapter it opened, or why it did
/// not. The outer error is a child that never started, which says nothing
/// about the driver.
#[cfg(all(feature = "gpu", not(target_os = "macos")))]
fn probe_gpu_backend(backend: &str) -> std::io::Result<Result<String, String>> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe()?)
        .arg(GPU_PROBE_ARG)
        .arg(backend)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take();
    // Drained as it comes: a full pipe would stop the child.
    let output = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stdout) = stdout {
            let _ = stdout.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let deadline = std::time::Instant::now() + GPU_PROBE_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            waited => {
                let _ = child.kill();
                // Reaped apart: a process stuck inside its driver may not end.
                std::thread::spawn(move || child.wait());
                return Ok(Err(match waited {
                    Err(error) => format!("waiting for the probe failed: {error}"),
                    Ok(_) => format!("no answer in {} s", GPU_PROBE_TIMEOUT.as_secs()),
                }));
            }
        }
    };
    // Both must hold: heap corruption can surface only as the process ends,
    // after the device opened.
    let output = output.join().unwrap_or_default();
    Ok(output
        .lines()
        .find_map(|line| line.strip_prefix(GPU_PROBE_OPENED))
        .filter(|_| status.success())
        .map(str::to_owned)
        .ok_or_else(|| format!("the probe ended with {status}")))
}

/// Whether this process may open the render context, and on which backends
/// (`context::set_open_gate`). Some Vulkan drivers corrupt the heap or hang
/// while they load, which nothing in the process that loads them can catch: a
/// child loads them first. Where Vulkan opens, the context chooses among all
/// the backends as it does with no gate.
#[cfg(all(feature = "gpu", not(target_os = "macos")))]
pub fn gpu_opens_safely() -> bool {
    match probe_gpu_backend("vulkan") {
        Ok(Ok(adapter)) => {
            tracing::info!(%adapter, "render gpu: Vulkan passed its probe");
            return true;
        }
        Ok(Err(reason)) => {
            tracing::warn!(%reason, "render gpu: Vulkan failed its probe and stays unloaded");
        }
        Err(error) => {
            tracing::warn!(%error, "render gpu: the probe did not start; opening the GPU without it");
            return true;
        }
    }
    #[cfg(windows)]
    match probe_gpu_backend("dx12") {
        Ok(Ok(adapter)) => match redlnx_render::gpu::context::pin_backends("dx12") {
            Ok(()) => {
                tracing::info!(%adapter, "render gpu: DX12 passed its probe and replaces Vulkan");
                return true;
            }
            Err(error) => tracing::error!(%error, "render gpu: DX12 not selected"),
        },
        Ok(Err(reason)) => tracing::warn!(%reason, "render gpu: DX12 failed its probe"),
        Err(error) => tracing::warn!(%error, "render gpu: the DX12 probe did not start"),
    }
    tracing::warn!("render gpu: no backend passed its probe; using CPU render");
    false
}

/// User preference for which BiRefNet subject model to load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectModelPreference {
    /// General FP16 wins across all runtime dirs; Lite FP16 is the fallback.
    Auto,
    /// Force General FP16 — absent is a hard miss (no silent Lite fallback).
    General,
    /// Force Lite FP16 — absent is a hard miss (no silent General fallback).
    Lite,
}

impl SubjectModelPreference {
    pub fn from_env() -> Self {
        match std::env::var("REDLNX_SUBJECT_MODEL")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "general" => Self::General,
            "lite" => Self::Lite,
            _ => Self::Auto,
        }
    }
}

fn push_birefnet_file(candidates: &mut Vec<PathBuf>, dirs: &[PathBuf], file: &str) {
    for dir in dirs {
        candidates.push(dir.join("models").join(file));
        candidates.push(dir.join(file));
    }
}

/// Ordered on-disk candidates for `preference`, spanning every runtime dir.
/// `Auto` lists General across all dirs before any Lite, so a Lite in an
/// earlier dir never shadows a General in a later one. `General`/`Lite` list
/// only their own file: a forced-but-absent model resolves to nothing rather
/// than to the other model.
fn birefnet_model_candidates(dirs: &[PathBuf], preference: SubjectModelPreference) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let general = |candidates: &mut Vec<PathBuf>| {
        if webgpu_sessions()
            && !dirs
                .iter()
                .map(|dir| dir.join(BIREFNET_MODEL_FILE))
                .any(|path| redlnx_ml::migraphx::serves(&path))
        {
            push_birefnet_file(candidates, dirs, BIREFNET_WEBGPU_MODEL_FILE);
        }
        push_birefnet_file(candidates, dirs, BIREFNET_MODEL_FILE);
    };
    match preference {
        SubjectModelPreference::Auto => {
            general(&mut candidates);
            push_birefnet_file(&mut candidates, dirs, BIREFNET_LITE_512_MODEL_FILE);
            push_birefnet_file(&mut candidates, dirs, BIREFNET_FALLBACK_MODEL_FILE);
            push_birefnet_file(&mut candidates, dirs, BIREFNET_DYNAMIC_MODEL_FILE);
        }
        SubjectModelPreference::General => general(&mut candidates),
        SubjectModelPreference::Lite => {
            push_birefnet_file(&mut candidates, dirs, BIREFNET_LITE_512_MODEL_FILE);
            push_birefnet_file(&mut candidates, dirs, BIREFNET_FALLBACK_MODEL_FILE)
        }
    }
    candidates
}

/// Resolve the BiRefNet mask-producer model: the on-disk pick follows the
/// saved subject-model preference (`REDLNX_SUBJECT_MODEL`, mirrored from
/// Settings).
pub fn resolve_birefnet_model_path() -> Option<PathBuf> {
    resolve_birefnet_model_path_for(SubjectModelPreference::from_env())
}

/// The ladder may try Lite only for the automatic subject preference.
pub fn resolve_birefnet_model_path_for(preference: SubjectModelPreference) -> Option<PathBuf> {
    let dirs = collect_runtime_dirs();
    birefnet_model_candidates(&dirs, preference)
        .into_iter()
        .find(|path| path.exists())
}

/// [`resolve_birefnet_model_path_for`] among the files `offered` holds.
pub fn resolve_offered_birefnet_model_path_for(
    preference: SubjectModelPreference,
    offered: &[&str],
) -> Option<PathBuf> {
    birefnet_model_candidates(&collect_runtime_dirs(), preference)
        .into_iter()
        .find(|path| path.exists() && is_offered_file(path, offered))
}

fn is_offered_file(path: &Path, offered: &[&str]) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| offered.contains(&name))
}

/// The machine as the System Check weighs it: the adapter that computes, its
/// memory and the host's. No adapter is the CPU row.
pub fn this_machine() -> hardware_offer::Machine {
    #[cfg(feature = "gpu")]
    let adapter = redlnx_render::gpu::probe::adapter_snapshot().map(|adapter| {
        use crate::runtime_install::{RuntimeFlavour, supported_flavours};
        let vendor = hardware_offer::Vendor::from_pci(adapter.vendor);
        let nvidia = vendor == hardware_offer::Vendor::Nvidia;
        let compute_capability =
            nvidia.then(|| hardware_offer::nvidia_compute_capability(adapter.device));
        let nvidia_driver = nvidia
            .then(|| hardware_offer::nvidia_driver_branch(&adapter.driver))
            .flatten()
            .filter(|_| {
                supported_flavours().contains(&RuntimeFlavour::Cuda)
                    && redlnx_ml::runtime::cuda_driver_library_present()
            });
        let amd = vendor == hardware_offer::Vendor::Amd;
        let amd_rdna3 = amd && hardware_offer::amd_rdna3_or_later(adapter.device);
        let rocm_device = amd
            && supported_flavours().contains(&RuntimeFlavour::MiGraphX)
            && redlnx_ml::migraphx::compute_device_accessible();
        (
            vendor,
            compute_capability,
            nvidia_driver,
            amd_rdna3,
            rocm_device,
        )
    });
    #[cfg(not(feature = "gpu"))]
    let adapter: Option<(
        hardware_offer::Vendor,
        Option<(u32, u32)>,
        Option<u32>,
        bool,
        bool,
    )> = None;
    // Read after the adapter: probing it is what sizes the device.
    let (ram, vram) = redlnx_common::resource_budget::totals();
    hardware_offer::Machine {
        os: hardware_offer::Os::current(),
        gpu: adapter.map(
            |(vendor, compute_capability, nvidia_driver, amd_rdna3, rocm_device)| {
                hardware_offer::Gpu {
                    vendor,
                    compute_capability,
                    nvidia_driver,
                    amd_rdna3,
                    rocm_device,
                    vram: vram.unwrap_or(0),
                    unified: vram.is_none(),
                }
            },
        ),
        ram,
    }
}

/// The System Check's id of ArcFace R50, the people index's recognizer.
const FACE_RECOGNIZER_MODEL_ID: &str = "arcface-r50";

/// The faces model saved in the settings (`face_model`) is ArcFace R50.
pub fn face_model_is_r50() -> bool {
    load_runtime_settings(&default_runtime_settings_path()).face_model == "r50"
}

/// The user saves faces for search (the onboarding's faces answer). A profile
/// that cannot be read holds no consent.
pub fn faces_consent() -> bool {
    crate::user_profile::load().is_ok_and(|profile| profile.onboarding.ingest_consents.faces)
}

/// The offered models the user wants installed: ArcFace R50 (non-commercial
/// weights) only while it is the faces model and faces are saved for search.
/// The offer itself keeps R50 wherever it fits, so the choice can be shown.
pub fn wanted_model_ids<'a>(
    offered: impl Iterator<Item = &'a str>,
) -> impl Iterator<Item = &'a str> {
    let r50 = face_model_is_r50() && faces_consent();
    offered.filter(move |id| r50 || *id != FACE_RECOGNIZER_MODEL_ID)
}

/// The model ids the System Check offers this machine on `engine`, else on
/// the CPU when that is the chosen device, else on the machine's own engine;
/// ArcFace R50 only as [`wanted_model_ids`] keeps it.
pub fn offered_model_ids(engine: Option<hardware_offer::Engine>) -> Vec<&'static str> {
    wanted_model_ids(fitting_model_ids(engine).into_iter()).collect()
}

/// Every model id that runs and fits on this machine on `engine` (resolved as
/// [`offered_model_ids`] does), whatever the user chose to install.
pub fn fitting_model_ids(engine: Option<hardware_offer::Engine>) -> Vec<&'static str> {
    let machine = this_machine();
    let engine = engine.unwrap_or_else(|| {
        if redlnx_ml::requested_device() == "cpu" {
            hardware_offer::Engine::Cpu
        } else {
            hardware_offer::engine(&machine)
        }
    });
    hardware_offer::offer(&machine, engine)
        .model_ids()
        .collect()
}

/// The graph files of the models [`offered_model_ids`] names.
pub fn offered_model_files() -> Vec<&'static str> {
    offered_model_ids(None)
        .into_iter()
        .flat_map(hardware_offer::model_files)
        .collect()
}

/// The resolved matting-refinement model: its on-disk path and whether the
/// raw output needs a sigmoid before the shared clamp (Portrait is already
/// sigmoid-like, Matting emits logits).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMatting {
    pub path: PathBuf,
    pub apply_sigmoid: bool,
}

/// On-disk lookup for one matting asset file, independent of the saved
/// preference; shared by the readiness check and the preference resolver.
pub fn find_matting_model_file(file: &str) -> Option<PathBuf> {
    let dirs = collect_runtime_dirs();
    let mut candidates: Vec<PathBuf> = Vec::new();
    push_birefnet_file(&mut candidates, &dirs, file);
    candidates.into_iter().find(|path| path.exists())
}

/// Resolve the BiRefNet matting-refinement model among the installed ones:
/// the `matting_model` saved in the settings file first, then Fine, then
/// Portrait; none installed is a logged miss.
pub fn resolve_matting_model_path() -> Option<ResolvedMatting> {
    const FINE: (&str, bool) = (MATTING_FINE_MODEL_FILE, true);
    const PORTRAIT: (&str, bool) = (MATTING_PORTRAIT_MODEL_FILE, false);
    // Fine resolves to its fp16 graph for the provider the sessions run on,
    // the fp32 one while only that is installed.
    let find = |file: &str| {
        if file != MATTING_FINE_MODEL_FILE {
            return find_matting_model_file(file);
        }
        if let Some(served) = tensorrt_rtx_variant(MATTING_FINE_TRT_MODEL_FILE) {
            return Some(served);
        }
        // WebGPU over Metal runs GridSample: there the GridSample graph loads
        // in 0.4 s and runs in 0.9-1.1 s, the gathers in 1.0 s and 1.1-1.5 s
        // (M4 Pro), with the same alpha.
        let fp16 = if webgpu_sessions() && !cfg!(target_os = "macos") {
            MATTING_FINE_GATHER_MODEL_FILE
        } else {
            MATTING_FINE_FP16_MODEL_FILE
        };
        find_matting_model_file(fp16).or_else(|| find_matting_model_file(file))
    };
    let saved = load_runtime_settings(&default_runtime_settings_path()).matting_model;
    let order = if saved == "portrait" {
        [PORTRAIT, FINE]
    } else {
        [FINE, PORTRAIT]
    };
    let resolved = order.into_iter().find_map(|(file, apply_sigmoid)| {
        find(file).map(|path| ResolvedMatting {
            path,
            apply_sigmoid,
        })
    });
    if resolved.is_none() {
        tracing::warn!(
            "no matting model installed ({MATTING_FINE_MODEL_FILE} or {MATTING_PORTRAIT_MODEL_FILE}); the subject skips matting refinement"
        );
    }
    resolved
}

/// Matting tier of the subject producer: the tier a bench pins
/// ([`pin_mask_engine_tier`], not a Settings choice), else Auto, or Light
/// where the System Check offered people matting in place of a BiRefNet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskEngineTier {
    Auto,
    Quality,
    Light,
}

static PINNED_MASK_ENGINE_TIER: std::sync::OnceLock<MaskEngineTier> = std::sync::OnceLock::new();

/// Pin the matting tier of this process (`mask_light_smoke --tier`).
pub fn pin_mask_engine_tier(tier: MaskEngineTier) {
    let _ = PINNED_MASK_ENGINE_TIER.set(tier);
}

/// The requested tier is independent of runtime provider availability. The
/// auto producer settles its plan after actual Runs, not from registration.
pub fn resolve_mask_engine_tier() -> MaskEngineTier {
    if let Some(tier) = PINNED_MASK_ENGINE_TIER.get() {
        return *tier;
    }
    // A BiRefNet left on disk from another offer is not this machine's subject.
    let offered = offered_model_files();
    if resolve_offered_birefnet_model_path_for(SubjectModelPreference::from_env(), &offered)
        .is_none()
        && resolve_light_matting_model().is_some()
    {
        MaskEngineTier::Light
    } else {
        MaskEngineTier::Auto
    }
}

/// User pick inside the light tier; RVM is the primary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightMattingModel {
    Rvm,
    Modnet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedLightMatting {
    pub model: LightMattingModel,
    pub path: PathBuf,
}

static PINNED_LIGHT_MATTING_MODEL: std::sync::OnceLock<LightMattingModel> =
    std::sync::OnceLock::new();

/// Pin the light-tier matting model of this process
/// (`mask_light_smoke --light-model`).
pub fn pin_light_matting_model(model: LightMattingModel) {
    let _ = PINNED_LIGHT_MATTING_MODEL.set(model);
}

/// Resolve the light-tier matting model: a pinned model
/// ([`pin_light_matting_model`], not a Settings choice) is RVM or MODNet
/// alone; a pinned-but-absent file resolves to `None`, never to the other
/// model. Without it RVM, then MODNet.
pub fn resolve_light_matting_model() -> Option<ResolvedLightMatting> {
    const RVM: (LightMattingModel, &str) = (LightMattingModel::Rvm, LIGHT_MATTING_RVM_MODEL_FILE);
    const MODNET: (LightMattingModel, &str) =
        (LightMattingModel::Modnet, LIGHT_MATTING_MODNET_MODEL_FILE);
    let order: &[_] = match PINNED_LIGHT_MATTING_MODEL.get() {
        Some(LightMattingModel::Modnet) => &[MODNET],
        Some(LightMattingModel::Rvm) => &[RVM],
        None => &[RVM, MODNET],
    };
    order.iter().find_map(|&(model, file)| {
        find_matting_model_file(file).map(|path| ResolvedLightMatting { model, path })
    })
}

pub fn resolve_depth_model_path() -> Option<PathBuf> {
    tensorrt_rtx_variant(DEPTH_TRT_MODEL_FILE)
        .or_else(|| resolve_downloaded_model(DEPTH_MODEL_FILE))
}

/// A graph only the vendor engine runs, TensorRT-RTX or MIGraphX, where it
/// is compiled.
fn tensorrt_rtx_variant(file: &str) -> Option<PathBuf> {
    find_matting_model_file(file)
        .filter(|path| redlnx_ml::tensorrt_rtx::serves(path) || redlnx_ml::migraphx::serves(path))
}

pub fn resolve_sam_model_path() -> Option<PathBuf> {
    resolve_downloaded_model(SAM_MODEL_FILE)
}

/// The click-select model on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickModel {
    Zim { encoder: PathBuf, decoder: PathBuf },
    EfficientSam(PathBuf),
}

/// ZIM-B (best on the click bench), else EfficientSAM, which the System Check
/// offers where ZIM-B does not fit. ZIM-L is not offered: resident beside the
/// mask chain it pushed a 12 GB card into paging at every photo.
pub fn resolve_click_model() -> Option<ClickModel> {
    if let (Some(encoder), Some(decoder)) = (
        resolve_downloaded_model(ZIM_ENCODER_MODEL_FILE),
        resolve_downloaded_model(ZIM_DECODER_MODEL_FILE),
    ) {
        return Some(ClickModel::Zim { encoder, decoder });
    }
    resolve_sam_model_path().map(ClickModel::EfficientSam)
}

pub fn resolve_face_parser_model_path() -> Option<PathBuf> {
    tensorrt_rtx_variant(FACE_PARSER_TRT_MODEL_FILE)
        .or_else(|| find_matting_model_file(FACE_PARSER_MODEL_FILE))
        .or_else(|| find_matting_model_file(LEGACY_FACE_PARSER_MODEL_FILE))
}

pub fn resolve_face_index_detector_model_path() -> Option<PathBuf> {
    resolve_downloaded_model(FACE_INDEX_DETECTOR_MODEL_FILE)
}

/// ArcFace R50 where it is installed and the faces model the user keeps,
/// else the bundled SFace.
pub fn resolve_face_recognizer_model() -> Option<(PathBuf, redlnx_ml::RecognizerKind)> {
    face_model_is_r50()
        .then(|| resolve_downloaded_model(FACE_RECOGNIZER_MODEL_FILE))
        .flatten()
        .map(|path| (path, redlnx_ml::RecognizerKind::ArcFaceR50))
        .or_else(|| {
            resolve_downloaded_model(FACE_INDEX_SFACE_MODEL_FILE)
                .map(|path| (path, redlnx_ml::RecognizerKind::SFace))
        })
}

fn resolve_downloaded_model(file_name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join("models").join(file_name));
        candidates.push(dir.join(file_name));
    }
    candidates.into_iter().find(|path| path.exists())
}

/// Resolve the UperNet-ConvNeXt-Large FP16 sky-producer model: the
/// runtime-deps install under `<runtime>/models/` (or a bare runtime-dir copy),
/// the landscape file before the sky-only one.
pub fn resolve_sky_mask_model_path() -> Option<PathBuf> {
    let dirs = collect_runtime_dirs();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for file in [
        SKY_MASK_MODEL_FILE,
        LEGACY_SKY_MASK_MODEL_FILE,
        SKY_ONLY_MASK_MODEL_FILE,
    ] {
        for dir in &dirs {
            candidates.push(dir.join("models").join(file));
            candidates.push(dir.join(file));
        }
    }

    candidates.into_iter().find(|path| path.exists())
}

pub fn resolve_geocalib_model_path() -> Option<PathBuf> {
    if let Some(trt) = tensorrt_rtx_variant(GEOCALIB_TRT_MODEL_FILE) {
        return Some(trt);
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join("models").join(GEOCALIB_MODEL_FILE));
        candidates.push(dir.join(GEOCALIB_MODEL_FILE));
    }

    candidates.into_iter().find(|path| path.exists())
}

pub fn resolve_cull_eye_model_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join(CULL_EYE_MODEL_FILE));
        candidates.push(dir.join("models").join(CULL_EYE_MODEL_FILE));
    }

    candidates.into_iter().find(|path| path.exists())
}

pub fn resolve_cull_face_detector_model_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for dir in collect_runtime_dirs() {
        candidates.push(dir.join(CULL_FACE_DETECTOR_MODEL_FILE));
        candidates.push(dir.join("models").join(CULL_FACE_DETECTOR_MODEL_FILE));
        for alias in CULL_FACE_DETECTOR_ALIASES {
            candidates.push(dir.join(alias));
            candidates.push(dir.join("models").join(alias));
        }
    }

    candidates.into_iter().find(|path| path.exists())
}

/// Directories the look-pack loader scans, in priority order: every runtime
/// dir's `packs/` (the bundled `../render/assets/packs` resource lands at
/// `<resources>/packs`), the dev-tree render assets, and the user packs dir
/// last so a user pack can shadow a bundled key.
pub fn resolve_pack_asset_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in collect_runtime_dirs() {
        dirs.push(dir.join("packs"));
    }
    // Dev tree: the sibling render crate's bundled packs.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    dirs.push(
        manifest
            .join("..")
            .join("render")
            .join("assets")
            .join("packs"),
    );
    // User packs dir last: `PackLoader::scan` is last-wins.
    dirs.push(crate::catalog_dir::packs_dir());
    dedupe_dirs_by_filesystem_identity(dirs, |dir| std::fs::canonicalize(dir).ok())
}

/// Collapse candidates that are the *same physical directory* reached by
/// different spellings — `%LOCALAPPDATA%\RedLnx\packs` vs
/// `...\redlnx\packs` on NTFS, or a junction and its target. Without this the
/// loader scans one directory twice and every pack "overrides" itself.
///
/// Identity comes from the resolver (canonicalize in production), never from
/// case-folding: on a case-sensitive filesystem `RedLnx` and `redlnx` are two
/// directories.
///
/// On collision the later candidate wins its slot: `PackLoader::scan` is
/// last-wins, so the user packs dir must keep its final position.
///
/// A candidate the resolver cannot identify (in practice a missing one) falls
/// back to lexical dedupe, keeping the first spelling; `PackLoader::scan`
/// skips it later.
fn dedupe_dirs_by_filesystem_identity<F>(candidates: Vec<PathBuf>, identity: F) -> Vec<PathBuf>
where
    F: Fn(&Path) -> Option<PathBuf>,
{
    let mut kept: Vec<(Option<PathBuf>, PathBuf)> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let Some(id) = identity(&candidate) else {
            if !kept.iter().any(|(_, path)| path == &candidate) {
                kept.push((None, candidate));
            }
            continue;
        };
        kept.retain(|(kept_id, _)| kept_id.as_ref() != Some(&id));
        kept.push((Some(id), candidate));
    }
    kept.into_iter().map(|(_, path)| path).collect()
}

fn collect_provider_runtime_dirs(runtime_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = runtime_dirs.to_vec();

    if let Some(ld_library_path) = std::env::var_os("LD_LIBRARY_PATH") {
        for dir in std::env::split_paths(&ld_library_path) {
            push_unique_path(&mut dirs, dir);
        }
    }
    if let Some(dyld_library_path) = std::env::var_os("DYLD_LIBRARY_PATH") {
        for dir in std::env::split_paths(&dyld_library_path) {
            push_unique_path(&mut dirs, dir);
        }
    }
    let path_entries = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_entries) {
        push_unique_path(&mut dirs, dir);
    }
    if let Some(rocm_root) = std::env::var_os("ROCM_PATH").or_else(|| std::env::var_os("HIP_PATH"))
    {
        let rocm_root = PathBuf::from(rocm_root);
        push_unique_path(&mut dirs, rocm_root.join("lib"));
        push_unique_path(&mut dirs, rocm_root.join("lib64"));
    }
    if cfg!(target_os = "linux") {
        push_unique_path(&mut dirs, PathBuf::from("/opt/rocm/lib"));
        push_unique_path(&mut dirs, PathBuf::from("/opt/rocm/lib64"));
        push_unique_path(&mut dirs, PathBuf::from("/usr/local/lib"));
        push_unique_path(&mut dirs, PathBuf::from("/usr/lib64"));
        push_unique_path(&mut dirs, PathBuf::from("/usr/lib"));
    }

    dirs
}

#[cfg(target_os = "windows")]
fn find_webgpu_runtime_file(runtime_dirs: &[PathBuf]) -> Option<PathBuf> {
    if let Some(plugin_provider) = find_first_existing_file(runtime_dirs, ORT_WEBGPU_PROVIDER_FILE)
    {
        return Some(plugin_provider);
    }

    let dawn = find_first_existing_file(runtime_dirs, ORT_WEBGPU_DAWN_FILE)?;
    find_first_existing_file(runtime_dirs, ORT_DXCOMPILER_FILE)?;
    Some(dawn)
}

#[cfg(not(target_os = "windows"))]
fn find_webgpu_runtime_file(runtime_dirs: &[PathBuf]) -> Option<PathBuf> {
    find_first_existing_file(runtime_dirs, ORT_WEBGPU_PROVIDER_FILE)
}

fn prepend_library_path_dir(dir: &Path) {
    if !dir.exists() || !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }

    let var_name = if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
    };
    let current_path = std::env::var_os(var_name).unwrap_or_else(OsString::new);
    let mut entries: Vec<PathBuf> = std::env::split_paths(&current_path).collect();
    if entries.iter().any(|entry| entry == dir) {
        return;
    }

    entries.insert(0, dir.to_path_buf());
    if let Ok(joined) = std::env::join_paths(entries) {
        // SAFETY: called only from `configure_onnxruntime_runtime` on the
        // startup thread, before any worker thread spawns.
        unsafe {
            std::env::set_var(var_name, joined);
        }
    }
}

fn push_unique_path(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if paths.iter().any(|path| path == &candidate) {
        return;
    }
    paths.push(candidate);
}
