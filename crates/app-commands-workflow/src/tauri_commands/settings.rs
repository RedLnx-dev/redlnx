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

//! Settings commands, and every install the System Check and Settings start:
//! runtime flavours (`download_*_runtime`, `setup_acceleration_runtime`),
//! feature models (`download_feature_models`, into `<runtime>/models`), the
//! search model the content-search consent asks for (`download_search_model`)
//! and camera looks (`download_camera_looks`), each started by a user action.
//! Every archive goes through the shared downloader (`redlnx_ml::download`),
//! pinned by SHA-256; the Windows MIGraphX plugin itself comes through Windows
//! ML (`redlnx_app::winml_plugin`).

use crate::runtime_setup::{
    BIREFNET_DYNAMIC_MODEL_FILE, BIREFNET_FALLBACK_MODEL_FILE, BIREFNET_LITE_512_MODEL_FILE,
    BIREFNET_MODEL_FILE, BIREFNET_WEBGPU_MODEL_FILE, DEPTH_MODEL_FILE, DEPTH_TRT_MODEL_FILE,
    FACE_PARSER_MODEL_FILE, FACE_PARSER_TRT_MODEL_FILE, FACE_RECOGNIZER_MODEL_FILE,
    GEOCALIB_MODEL_FILE, GEOCALIB_TRT_MODEL_FILE, HR_MATTING_MODEL_FILE,
    LIGHT_MATTING_MODNET_MODEL_FILE, LIGHT_MATTING_RVM_MODEL_FILE, MATTING_FINE_FP16_MODEL_FILE,
    MATTING_FINE_GATHER_MODEL_FILE, MATTING_FINE_TRT_MODEL_FILE, SAM_MODEL_FILE,
    SKY_EDGE_MODEL_FILE, SKY_MASK_MODEL_FILE, VITMATTE_MODEL_FILE, ZIM_DECODER_MODEL_FILE,
    ZIM_ENCODER_MODEL_FILE, apply_runtime_settings_environment, find_matting_model_file,
    fitting_model_ids, offered_model_ids, resolve_birefnet_model_path, resolve_depth_model_path,
    resolve_scene_classifier_model_path, resolve_sky_mask_model_path, this_machine,
    wanted_model_ids,
};
use crate::state::AppState;
use crate::types::{
    AccelerationSetupResult, EngineRuntimeStatus, ProviderUse, RuntimeSettings, RuntimeStatus,
};
use redlnx_app::app_paths::{default_runtime_assets_dir, save_runtime_settings};
use redlnx_app::command_support::security_block::Feature;
use redlnx_app::runtime_download::{
    ArchiveSpec, InstallProgress, ProgressSink, fetch_pinned_archive, no_progress, sha256_hex,
};
use redlnx_app::runtime_install::{
    RuntimeFlavour, RuntimeInventory, download_bytes, downloads_dir, flavour_dir, install_flavour,
    is_complete, supported_flavours,
};
use redlnx_common::hardware_offer::{self, Engine, Offer};
use redlnx_ml::ProviderProbe;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::copy;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::Emitter;
use tauri::Manager;
use tauri::State;
use zip::ZipArchive;

pub mod repair;

/// A process loads exactly one ONNX Runtime core at startup, for its lifetime,
/// so an install takes effect only after a restart.
const RESTART_TO_LOAD_RUNTIME: &str =
    "Restart RedLnx to load it: the ONNX Runtime core is chosen once at startup.";

const FEATURE_MODEL_RELEASE: &str =
    "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v1-models";

static FEATURE_MODEL_INSTALL: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
struct ModelFile {
    name: &'static str,
    sha256: &'static str,
    size: u64,
    serves: Serves,
}

/// The engines a graph file is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Serves {
    Every,
    /// The graph only ORT's WebGPU provider runs.
    WebGpu,
    /// The one every other engine runs.
    NotWebGpu,
    /// The graph TensorRT-RTX runs in CUDA's place, where it is offered.
    TensorRtRtx,
}

/// One installable model; ZIM ships its encoder and decoder as two files.
/// Only the models the System Check offers this machine are installed.
#[derive(Clone, Copy)]
struct FeatureModelAsset {
    id: &'static str,
    files: &'static [ModelFile],
    license: &'static str,
}

const fn single(name: &'static str, sha256: &'static str, size: u64) -> ModelFile {
    ModelFile {
        name,
        sha256,
        size,
        serves: Serves::Every,
    }
}

/// The mask pieces: depth, click, subject drawer, its hair matting, landscape
/// regions and the face parser; the edge refiner has no weights. The smaller
/// subject and click models are what the System Check offers machines the
/// full ones do not fit.
const FEATURE_MODEL_ASSETS: [FeatureModelAsset; 17] = [
    // Auto Upright's perspective field where the lines are too few.
    FeatureModelAsset {
        id: "geocalib",
        files: &[
            single(
                GEOCALIB_MODEL_FILE,
                "1d59fa256989dabb33e03fdcd85813d2c860c4fab7c127e470f924647b06d13c",
                116_477_360,
            ),
            ModelFile {
                name: GEOCALIB_TRT_MODEL_FILE,
                sha256: "6ab0020b818ebe2e7bfb0cb5b19de05a3ebc77bd1c30ac34f88783e30b7af317",
                size: 58_530_538,
                serves: Serves::TensorRtRtx,
            },
        ],
        license: "CC-BY-4.0",
    },
    FeatureModelAsset {
        id: "depth-anything-v2-small",
        files: &[
            ModelFile {
                name: DEPTH_MODEL_FILE,
                sha256: "10d35ac4e5e705a6d2bcbcb7685e11846fc02e2658cc61ac3a7c6984bb807e11",
                size: 50_563_960,
                serves: Serves::Every,
            },
            ModelFile {
                name: DEPTH_TRT_MODEL_FILE,
                sha256: "c4511a3a3e7ccc381b7823a19781822d5a29ccb7daaf4cf292acaa8e77c811e6",
                size: 50_629_440,
                serves: Serves::TensorRtRtx,
            },
        ],
        license: "Apache-2.0",
    },
    FeatureModelAsset {
        id: "zim-vitb",
        files: &[
            ModelFile {
                name: ZIM_ENCODER_MODEL_FILE,
                sha256: "6230d56276f47eef5dd6f7d02f2fe21355a3c1ae7376a251da226319b8f90916",
                size: 180_599_160,
                serves: Serves::Every,
            },
            ModelFile {
                name: ZIM_DECODER_MODEL_FILE,
                sha256: "70dfe514006ce011ee44f0d4264fce62670f0a1c586137b2de7f8931b4fa5c56",
                size: 19_330_440,
                serves: Serves::Every,
            },
        ],
        license: "CC-BY-4.0",
    },
    FeatureModelAsset {
        id: "birefnet-general",
        // The second graph is the one ORT's WebGPU provider runs.
        files: &[
            ModelFile {
                name: BIREFNET_MODEL_FILE,
                sha256: "3654c741eb80bd926ada8fed1713b506ccf8d30eb1f6487e87eb9f234f33df09",
                size: 489_666_272,
                serves: Serves::NotWebGpu,
            },
            ModelFile {
                name: BIREFNET_WEBGPU_MODEL_FILE,
                sha256: "0da495879ec1ca03d7a8f876ec7da72a5b60cf3cfae264c9f41bce904575ec3d",
                size: 488_532_602,
                serves: Serves::WebGpu,
            },
        ],
        license: "MIT",
    },
    // July's matting refiner draws the Subject's hair; Fine is the one served.
    FeatureModelAsset {
        id: "birefnet-matting",
        // fp16 for every provider; the gather graph is the one WebGPU runs,
        // the one with fp32 LayerNorms the one TensorRT-RTX runs.
        files: &[
            ModelFile {
                name: MATTING_FINE_FP16_MODEL_FILE,
                sha256: "355a76c0c68f6a896a11c566765e0f57bbb732c5cb1b8518a0f7cf4b87b84d68",
                size: 637_311_566,
                serves: Serves::NotWebGpu,
            },
            ModelFile {
                name: MATTING_FINE_GATHER_MODEL_FILE,
                sha256: "4395dedf8d0f2e14defa243235914f944d559553909d53feccb03f5be083ae0b",
                size: 638_219_951,
                serves: Serves::WebGpu,
            },
            ModelFile {
                name: MATTING_FINE_TRT_MODEL_FILE,
                sha256: "c2ab7c9ca41bf00afbb2dcb938c22fe65876b7a6d0252c8aa43886e82d3dd248",
                size: 637_909_473,
                serves: Serves::TensorRtRtx,
            },
        ],
        license: "MIT",
    },
    // The Subject's edge at the photo's own size, behind the hair matting:
    // one graph for every engine.
    FeatureModelAsset {
        id: "birefnet-hr-matting",
        files: &[single(
            HR_MATTING_MODEL_FILE,
            "09526f688c23fbb5d590f9c4f70823dbb9690269702d86eecde90aed9bf370ce",
            541_359_698,
        )],
        license: "MIT",
    },
    FeatureModelAsset {
        id: "upernet-sky",
        files: &[ModelFile {
            name: SKY_MASK_MODEL_FILE,
            sha256: "03768bd516f8bc88a84ab2b2aa20f226fee455efd749a23a9bd5ec8c4649c2f3",
            size: 466_648_771,
            serves: Serves::Every,
        }],
        license: "MIT",
    },
    FeatureModelAsset {
        id: "face-parts-resnet18",
        files: &[
            ModelFile {
                name: FACE_PARSER_MODEL_FILE,
                sha256: "80498345d01c4ff371aa98f292937736749e7222ce8da05a7b6d8ebcf8f50101",
                size: 53_204_968,
                serves: Serves::Every,
            },
            ModelFile {
                name: FACE_PARSER_TRT_MODEL_FILE,
                sha256: "9f7b87b71213841ff68a36b2746aa3420b31825363796226b77e086c78599245",
                size: 26_623_731,
                serves: Serves::TensorRtRtx,
            },
        ],
        license: "MIT (upstream code)",
    },
    // The people index's recognizer; the bundled SFace serves without it.
    FeatureModelAsset {
        id: "arcface-r50",
        files: &[single(
            FACE_RECOGNIZER_MODEL_FILE,
            "321fb75e7027e18a65656759179101265593c1de1486cf4a135629a4a6ac0d5f",
            87_202_009,
        )],
        license: "InsightFace, non-commercial research only",
    },
    FeatureModelAsset {
        id: "birefnet-lite-512",
        files: &[single(
            BIREFNET_LITE_512_MODEL_FILE,
            "d14251e9421cf9e92cd27281109a47b8e4e45fa7a32cf2fc34a080af69f01471",
            181_171_019,
        )],
        license: "MIT",
    },
    FeatureModelAsset {
        id: "vitmatte-small",
        files: &[single(
            VITMATTE_MODEL_FILE,
            "6cec4099aee37d67f1038a94f9495e241ed7c7d5384e28e5a873f91d4ab13ed3",
            104_043_570,
        )],
        license: "Apache-2.0 (weights), MIT (code)",
    },
    // The sky's edge and the crowns near it, matted behind the landscape
    // model on the GPUs it fits.
    FeatureModelAsset {
        id: "vitmatte-base",
        files: &[single(
            SKY_EDGE_MODEL_FILE,
            "f6978437f5068849bcbf49b1f4e37b90aaca5155744e9fde4e6c689f70c2b9ee",
            387_371_620,
        )],
        license: "Apache-2.0 (weights), MIT (code)",
    },
    FeatureModelAsset {
        id: "birefnet-lite",
        files: &[single(
            BIREFNET_FALLBACK_MODEL_FILE,
            "311cfd8088ee71224ba0687b00dfad1ed28fc05aae0ce64e87965cc3d4b29d6a",
            114_538_787,
        )],
        license: "MIT",
    },
    FeatureModelAsset {
        id: "birefnet-dynamic-512",
        files: &[single(
            BIREFNET_DYNAMIC_MODEL_FILE,
            "aec798e8ee8d816956c589e7163446d3d5d2cbb5e117082179a16ac3b0e8e1e4",
            478_583_534,
        )],
        license: "MIT",
    },
    FeatureModelAsset {
        id: "rvm",
        files: &[single(
            LIGHT_MATTING_RVM_MODEL_FILE,
            "88d4531297118f595bf2fd60f6f566aec2e559393802d1f436c380f0cbbd2828",
            14_975_696,
        )],
        license: "GPL-3.0",
    },
    FeatureModelAsset {
        id: "modnet",
        files: &[single(
            LIGHT_MATTING_MODNET_MODEL_FILE,
            "1e7ce054eb030ba3e297f8878d5e7be0b3c1b89b20ea80f35646bae2ec8865b6",
            25_961_503,
        )],
        license: "Apache-2.0",
    },
    FeatureModelAsset {
        id: "efficient-sam",
        files: &[single(
            SAM_MODEL_FILE,
            "4eb496e0a7259d435b49b66faf1754aa45a5c382a34558ddda9a8c6fe5915d77",
            48_312_857,
        )],
        license: "Apache-2.0",
    },
];

impl ModelFile {
    /// Whether `engine` runs this file; no engine keeps every variant but
    /// TensorRT-RTX's, which only a machine it is offered to downloads. An
    /// AMD machine on Linux keeps the WebGPU graphs and the ones MIGraphX
    /// compiles, which WebGPU serves until it has.
    fn serves(&self, engine: Option<Engine>) -> bool {
        let migraphx = || {
            let machine = this_machine();
            engine.is_none_or(|engine| engine == hardware_offer::engine(&machine))
                && hardware_offer::migraphx(&machine)
        };
        match (engine, self.serves) {
            (_, Serves::TensorRtRtx) => {
                (engine.is_none_or(|engine| engine == Engine::Cuda)
                    && hardware_offer::tensorrt_rtx(&this_machine()))
                    || migraphx()
            }
            (None | Some(Engine::CoreMl), _) | (_, Serves::Every) => true,
            (Some(engine), Serves::WebGpu) => engine == Engine::WebGpu,
            (Some(engine), Serves::NotWebGpu) => engine != Engine::WebGpu || migraphx(),
        }
    }
}

fn feature_model_url(file: &ModelFile) -> String {
    format!("{FEATURE_MODEL_RELEASE}/{}", file.name)
}

#[tauri::command]
pub fn get_runtime_settings(state: State<'_, AppState>) -> Result<RuntimeSettings, String> {
    state
        .runtime_settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_runtime_settings(
    settings: RuntimeSettings,
    state: State<'_, AppState>,
) -> Result<RuntimeSettings, String> {
    let mut normalized = settings.normalized();
    {
        let mut runtime_settings = state.runtime_settings.lock().map_err(|e| e.to_string())?;
        // Set by its own file dialog alone (`choose_external_editor`).
        normalized
            .external_editor
            .clone_from(&runtime_settings.external_editor);
        *runtime_settings = normalized.clone();
    }

    save_runtime_settings(&state.runtime_settings_path, &normalized)?;
    apply_runtime_settings_environment(&normalized);
    // Push settings to the Governor on every save so the next quota grant uses
    // the new worker and batch numbers.
    redlnx_app::governor::governor().configure(
        redlnx_app::governor::GovernorSettings::from_runtime(&normalized),
    );
    Ok(normalized)
}

/// UI scale: zoom the whole main webview (text and hit targets), like a
/// browser's Ctrl+/-. `percent` is one of the panel's steps, clamped anyway.
#[tauri::command]
pub fn set_ui_zoom(app: tauri::AppHandle, percent: u32) -> Result<(), String> {
    let factor = f64::from(percent.clamp(75, 150)) / 100.0;
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_string())?;
    window.set_zoom(factor).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_media_watcher_enabled(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let settings = {
        let mut settings = state.runtime_settings.lock().map_err(|e| e.to_string())?;
        settings.media_watcher_enabled = enabled;
        settings.clone()
    };
    save_runtime_settings(&state.runtime_settings_path, &settings)?;
    Ok(enabled)
}

#[tauri::command]
pub fn suppress_media_device(device_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let device_id = device_id.trim();
    if device_id.is_empty() {
        return Err("device identity is empty".to_string());
    }
    let settings = {
        let mut settings = state.runtime_settings.lock().map_err(|e| e.to_string())?;
        if !settings
            .suppressed_media_devices
            .iter()
            .any(|suppressed| suppressed == device_id)
        {
            settings
                .suppressed_media_devices
                .push(device_id.to_string());
            settings.suppressed_media_devices.sort();
        }
        settings.clone()
    };
    save_runtime_settings(&state.runtime_settings_path, &settings)
}

/// Engine id for a provider label, so the panel and the saved order speak one
/// vocabulary. WebGPU answers to `vulkan` in the order.
fn engine_id_for_provider(provider: &str) -> &'static str {
    match provider {
        "CUDA" => "cuda",
        "ROCm" => "rocm",
        "MIGraphX" => "migraphx",
        "Vulkan" => "vulkan",
        "DirectML" => "directml",
        "CoreML" => "metal",
        redlnx_ml::tensorrt_rtx::LABEL => redlnx_ml::tensorrt_rtx::PLUGIN_DIR,
        _ => "cpu",
    }
}

/// The flavour whose directory the loaded core came from, or `None` for the
/// legacy flat layout and the staged bootstrap — neither of which belongs to
/// one flavour.
fn loaded_core_flavour(core: Option<&Path>) -> Option<RuntimeFlavour> {
    let parent = core?.parent()?.file_name()?.to_str()?;
    RuntimeFlavour::from_engine_id(parent).filter(|flavour| flavour.id() == parent)
}

/// The engine the System Check proposes, while its runtime is not on disk.
/// macOS installs nothing: its providers are compiled into the bundled core.
fn recommended_install(inventory: &RuntimeInventory) -> Option<&'static str> {
    if supported_flavours().is_empty() {
        return None;
    }
    let machine = this_machine();
    // An AMD GPU on Linux takes the MIGraphX core: WebGPU is inside it. On
    // Windows MIGraphX is a plugin beside the DirectML core, offered as
    // TensorRT-RTX is beside CUDA.
    let engine = if cfg!(target_os = "linux") && hardware_offer::migraphx(&machine) {
        RuntimeFlavour::MiGraphX.engine_id()
    } else {
        hardware_offer::engine(&machine).id()
    };
    let flavour = RuntimeFlavour::from_engine_id(engine)?;
    (!inventory.installed(flavour)).then_some(engine)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareOffer {
    #[serde(flatten)]
    offer: Offer,
    /// The engine this machine's figures call for, whichever was weighed.
    recommended: Engine,
    /// Offered models whose files for the weighed engine are not on disk,
    /// ArcFace R50 only while it is the faces model.
    missing_models: Vec<&'static str>,
    /// Where AMD's plugin comes through Windows ML's catalog, whose component
    /// may send Microsoft usage data during the install.
    migraphx_catalog: bool,
}

/// What the System Check proposes: the machine's engine, or `engine` when the
/// user keeps to another, and the models that fit it.
#[tauri::command(async)]
pub fn get_hardware_offer(engine: Option<String>) -> HardwareOffer {
    let machine = this_machine();
    let recommended = hardware_offer::engine(&machine);
    let weighed = engine
        .as_deref()
        .and_then(Engine::from_id)
        .unwrap_or(recommended);
    let offer = hardware_offer::offer(&machine, weighed);
    let missing_models = wanted_model_ids(offer.model_ids())
        .filter_map(|id| FEATURE_MODEL_ASSETS.iter().find(|asset| asset.id == id))
        .filter(|asset| {
            asset
                .files
                .iter()
                .filter(|file| file.serves(Some(weighed)))
                .any(|file| find_matting_model_file(file.name).is_none())
        })
        .map(|asset| asset.id)
        .collect();
    let migraphx_catalog = offer.migraphx && cfg!(target_os = "windows");
    HardwareOffer {
        offer,
        recommended,
        missing_models,
        migraphx_catalog,
    }
}

#[tauri::command(async)]
pub fn get_runtime_status(state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    let settings = state
        .runtime_settings
        .lock()
        .map_err(|e| e.to_string())?
        .clone();
    let inventory = RuntimeInventory::scan_at(&default_runtime_assets_dir());
    let core = redlnx_ml::loaded_core_path();
    let core_flavour = loaded_core_flavour(core.as_deref());
    let registry = redlnx_ml::provider_registry_snapshot();
    let scene_model_path = resolve_scene_classifier_model_path();

    let machine = this_machine();
    // CUDA is listed where it is the machine's engine or it is on disk: on any
    // other GPU it cannot run.
    let cuda_listed = hardware_offer::engine(&machine) == Engine::Cuda
        || inventory.installed(RuntimeFlavour::Cuda)
        || inventory.pending(RuntimeFlavour::Cuda)
        || inventory.damaged(RuntimeFlavour::Cuda);
    // TensorRT-RTX is listed where the System Check offers it or it is on disk.
    let tensorrt_rtx_listed = hardware_offer::tensorrt_rtx(&machine)
        || inventory.installed(RuntimeFlavour::TensorRtRtx)
        || inventory.pending(RuntimeFlavour::TensorRtRtx)
        || inventory.damaged(RuntimeFlavour::TensorRtRtx);
    // MIGraphX likewise.
    let migraphx_listed = hardware_offer::migraphx(&machine)
        || inventory.installed(RuntimeFlavour::MiGraphX)
        || inventory.pending(RuntimeFlavour::MiGraphX)
        || inventory.damaged(RuntimeFlavour::MiGraphX);
    let mut engines: Vec<EngineRuntimeStatus> = redlnx_ml::provider_snapshots()
        .into_iter()
        .filter(|snapshot| match snapshot.provider {
            "CUDA" => cuda_listed,
            redlnx_ml::tensorrt_rtx::LABEL => tensorrt_rtx_listed,
            redlnx_ml::migraphx::LABEL => migraphx_listed,
            _ => true,
        })
        .map(|snapshot| {
            let engine = engine_id_for_provider(snapshot.provider);
            // A flavour this platform cannot install is compiled into the
            // core (WebGPU on macOS): there is nothing to download for it.
            let flavour = RuntimeFlavour::from_engine_id(engine)
                .filter(|flavour| supported_flavours().contains(flavour));
            let stale = flavour.and_then(|flavour| stale_flavour_minor(&inventory, flavour));
            EngineRuntimeStatus {
                engine: engine.to_string(),
                // A provider with no installable flavour (ROCm, MIGraphX,
                // CoreML) is installed exactly when its libraries are present.
                installed: flavour
                    .map(|flavour| inventory.installed(flavour))
                    .unwrap_or(snapshot.assets_present),
                pending_restart: flavour.is_some_and(|flavour| inventory.pending(flavour)),
                damaged: flavour.is_some_and(|flavour| inventory.damaged(flavour)),
                // Without a flavour the provider is compiled into whichever
                // core this process loaded (CoreML in the macOS bundle); the
                // plugin is loaded once it registered into that core.
                loaded_core: match flavour {
                    Some(flavour) if !flavour.carries_core() => {
                        matches!(snapshot.probe, ProviderProbe::Registered)
                    }
                    Some(_) => flavour == core_flavour,
                    None => core.is_some() && matches!(snapshot.probe, ProviderProbe::Registered),
                },
                probe_state: if stale.is_some() {
                    "rejected".to_string()
                } else {
                    snapshot.probe.state().to_string()
                },
                reject_reason: stale
                    .map(|minor| {
                        format!(
                            "its ONNX Runtime 1.{minor} is older than the 1.{} this version \
                             loads; install it again",
                            redlnx_ml::ORT_API_MINOR
                        )
                    })
                    .or_else(|| snapshot.probe.reason().map(str::to_string)),
                observed_consumers: registry
                    .iter()
                    .filter(|(_, provider)| provider == snapshot.provider)
                    .map(|(consumer, _)| consumer.clone())
                    .collect(),
                download_bytes: flavour.and_then(download_bytes),
            }
        })
        .collect();
    // The cached plan the renders use; building a new one can wait on
    // the ncnn probe.
    let ready = state.nr_plan().ncnn.is_some();
    engines.push(EngineRuntimeStatus {
        engine: "ncnn-vulkan".to_string(),
        installed: ready,
        pending_restart: false,
        damaged: false,
        loaded_core: false,
        probe_state: if ready { "registered" } else { "rejected" }.to_string(),
        reject_reason: (!ready)
            .then_some("No matching Vulkan GPU or ncnn sensor models".to_string()),
        observed_consumers: Vec::new(),
        download_bytes: None,
    });
    // CPU ends every chain: always present, never installed, "in use" only
    // through the registry like the rest.
    engines.push(EngineRuntimeStatus {
        engine: "cpu".to_string(),
        installed: true,
        pending_restart: false,
        damaged: false,
        loaded_core: false,
        probe_state: ProviderProbe::Registered.state().to_string(),
        reject_reason: None,
        observed_consumers: registry
            .iter()
            .filter(|(_, provider)| provider == "CPU")
            .map(|(consumer, _)| consumer.clone())
            .collect(),
        download_bytes: None,
    });
    #[cfg(target_os = "macos")]
    let (denoise_chain, models_chain) = engine_chains(&settings);

    Ok(RuntimeStatus {
        requested_device: settings.device,
        configured_order: settings.engine_priority,
        session_fallback_chain: session_fallback_chain(),
        #[cfg(target_os = "macos")]
        denoise_chain,
        #[cfg(target_os = "macos")]
        models_chain,
        engines,
        provider_registry: session_provider_uses(registry),
        core_path: core.as_ref().map(|path| path.display().to_string()),
        core_flavour: core_flavour.map(|flavour| flavour.engine_id().to_string()),
        recommended_install: recommended_install(&inventory).map(str::to_string),
        scene_model_ready: scene_model_path.is_some(),
        scene_model_path: scene_model_path.map(|path| path.to_string_lossy().to_string()),
        notes: redlnx_ml::runtime_notes(),
    })
}

/// The ONNX Runtime minor of a complete flavour whose core is too old to
/// load. The inventory reads such a flavour as missing; this says why.
fn stale_flavour_minor(inventory: &RuntimeInventory, flavour: RuntimeFlavour) -> Option<u32> {
    let dir = flavour_dir(&inventory.root, flavour);
    if !flavour.carries_core() || !is_complete(&dir, flavour) {
        return None;
    }
    redlnx_ml::stale_core_minor(&dir.join(redlnx_ml::ORT_DYLIB_FILE))
}

/// The chain this process tries: TensorRT-RTX ahead of CUDA once it serves a
/// graph it has compiled.
fn session_fallback_chain() -> Vec<String> {
    let mut chain = redlnx_ml::provider_fallback_chain();
    let serves = redlnx_ml::tensorrt_rtx::usable()
        && crate::runtime_setup::tensorrt_rtx_graphs()
            .iter()
            .any(|graph| redlnx_ml::tensorrt_rtx::compiled(graph));
    if serves && let Some(cuda) = chain.iter().position(|provider| provider == "CUDA") {
        chain.insert(cuda, redlnx_ml::tensorrt_rtx::LABEL.to_string());
    }
    chain
}

/// macOS: the sensor denoise's chain and every other model's, by engine id.
/// The denoise's is the plan `settings` build, as the app builds it at start;
/// the other models' is the chain their sessions take from the environment
/// these settings were applied to.
#[cfg(target_os = "macos")]
pub fn engine_chains(settings: &RuntimeSettings) -> (Vec<String>, Vec<String>) {
    let denoise = crate::runtime_setup::build_nr_execution_plan(settings)
        .providers
        .iter()
        .map(|provider| provider.wire_name().to_string())
        .collect();
    let models = redlnx_ml::provider_fallback_chain()
        .iter()
        .map(|provider| engine_id_for_provider(provider).to_string())
        .collect();
    (denoise, models)
}

/// Every consumer that loaded a session in this process, on the provider of
/// its last one: a released session still says where its model ran. A live
/// session's entry wins, a downgrade at run time included.
fn session_provider_uses(live: Vec<(String, String)>) -> Vec<ProviderUse> {
    let mut latest: BTreeMap<String, (u64, String)> = BTreeMap::new();
    for (_, session) in redlnx_ml::runtime::graph_sessions() {
        if latest
            .get(&session.consumer)
            .is_none_or(|(order, _)| *order < session.order)
        {
            latest.insert(session.consumer, (session.order, session.provider));
        }
    }
    for (consumer, provider) in live {
        latest.insert(consumer, (u64::MAX, provider));
    }
    latest
        .into_iter()
        .map(|(consumer, (_, provider))| ProviderUse { consumer, provider })
        .collect()
}

/// The compilation the app shows now, for a window that was not listening
/// when it began or missed an event.
#[tauri::command]
pub fn get_engine_compile_status() -> redlnx_app::engine_compile::EngineCompileProgress {
    redlnx_app::engine_compile::current()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileFeature {
    feature: &'static str,
    pending: bool,
}

/// What the setup's GPU preparation offers: each feature with vendor-engine
/// graphs here, and whether one of them still has to compile.
#[tauri::command]
pub fn engine_compile_plan() -> Vec<CompileFeature> {
    redlnx_app::engine_compile::compile_plan()
        .into_iter()
        .map(|(feature, pending)| CompileFeature { feature, pending })
        .collect()
}

/// Compile the chosen features' engines now, in the background.
#[tauri::command]
pub fn compile_engines_now(features: Vec<String>) {
    redlnx_app::engine_compile::compile_features(&features);
}

/// The latest published release, read from GitHub's API. The request carries
/// nothing about the user; GitHub sees the address it comes from.
const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/RedLnx-dev/redlnx/releases/latest";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    latest: String,
    url: String,
    newer: bool,
    /// The release notes, markdown as published.
    notes: String,
}

/// Whether a newer release than this build is published.
#[tauri::command]
pub async fn check_for_update(app: tauri::AppHandle) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let response = redlnx_ml::download::client()?
            .get(LATEST_RELEASE_URL)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "RedLnx")
            .send()
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(format!("GitHub answered {}", response.status()));
        }
        let body = response.text().map_err(|error| error.to_string())?;
        let release: serde_json::Value =
            serde_json::from_str(&body).map_err(|error| error.to_string())?;
        let latest = release["tag_name"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches('v')
            .to_string();
        let url = release["html_url"].as_str().unwrap_or_default().to_string();
        let notes = release["body"].as_str().unwrap_or_default().to_string();
        let newer = semver::Version::parse(&latest).is_ok_and(|version| version > current);
        Ok(UpdateCheck {
            latest,
            url,
            newer,
            notes,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureModelInfo {
    pub id: &'static str,
    file_name: &'static str,
    license: &'static str,
    /// The System Check offers it to this machine: anything else does not run
    /// here or does not fit, and is not downloaded.
    offered: bool,
    pub ready: bool,
    /// Managed bytes on disk, or expected download size when none are on disk.
    bytes: u64,
    /// Whether at least one managed file exists on disk and can be deleted.
    removable: bool,
    loaded: bool,
    in_use: bool,
    loading: bool,
    error: Option<String>,
    /// The engines its graphs last ran on in this process, the latest first;
    /// empty before its first session.
    providers: Vec<String>,
    /// One of its graphs compiles now, or waits its turn.
    compiling: bool,
}

struct SearchModelAsset {
    id: &'static str,
    hub_id: &'static str,
    license: &'static str,
}

const SEARCH_MODEL_ASSETS: [SearchModelAsset; 2] = [
    SearchModelAsset {
        id: "search-siglip",
        hub_id: redlnx_ml::clip::DEFAULT_CLIP_MODEL,
        license: "Apache-2.0",
    },
    SearchModelAsset {
        id: "search-gemma",
        hub_id: redlnx_ml::clip::EMBEDDING_GEMMA_MODEL,
        license: "Apache-2.0",
    },
];

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchModelInfo {
    pub id: &'static str,
    license: &'static str,
    active: bool,
    ready: bool,
    bytes: u64,
    removable: bool,
    loaded: bool,
    in_use: bool,
    loading: bool,
    compiling: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureModelStatus {
    pub installed_count: usize,
    pub total_count: usize,
    birefnet_fallback_ready: bool,
    pub models: Vec<FeatureModelInfo>,
    /// The search model is installed: the setup downloads it only when not.
    search_model_ready: bool,
    /// Downloadable search models (SigLIP 2, EmbeddingGemma 2) and their footprint.
    search_models: Vec<SearchModelInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reload_recommended: Vec<&'static str>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRemovalResult {
    freed_bytes: u64,
    status: FeatureModelStatus,
}

#[tauri::command(async)]
pub fn get_feature_model_status() -> FeatureModelStatus {
    feature_model_status()
}

#[tauri::command]
pub async fn download_feature_models(
    app: tauri::AppHandle,
    model_ids: Option<Vec<String>>,
    engine: Option<String>,
) -> Result<FeatureModelStatus, String> {
    // The System Check names the engine it proposes: only its variant lands.
    let engine = engine.as_deref().and_then(Engine::from_id);
    let assets = selected_feature_models(model_ids.as_deref(), engine)?;
    let reload_recommended = tauri::async_runtime::spawn_blocking(move || {
        let emit = progress_emitter(app);
        install_selected_feature_models(&assets, engine, &emit)
    })
    .await
    .map_err(|error| format!("feature-model download task panicked: {error}"))??;
    let mut status = feature_model_status();
    status.reload_recommended = reload_recommended;
    Ok(status)
}

/// The search model, downloaded by the setup when the content-search consent
/// is on; the indexing pass then finds it installed.
#[tauri::command]
pub async fn download_search_model(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let emit = progress_emitter(app);
        redlnx_ml::clip::ensure_model_cached(redlnx_ml::clip::search_model(), &emit, None)
            .map(|_| ())
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("search model download task panicked: {error}"))?
}

/// Remove one downloaded feature or search model from RedLnx's managed model
/// folders, releasing idle cached sessions and pruning compiled caches whose
/// source graph was removed. Bundled models beside the executable are untouched.
#[tauri::command]
pub async fn remove_feature_model(model_id: String) -> Result<ModelRemovalResult, String> {
    let (freed_bytes, removed_search_hub) =
        tauri::async_runtime::spawn_blocking(move || remove_managed_model(&model_id))
            .await
            .map_err(|error| format!("model removal task panicked: {error}"))??;
    // Pause the removed search model's background ingest stage so the idle
    // scheduler does not silently download it again.
    if let Some(hub_id) = removed_search_hub
        && let Ok(pool) = super::library::library_pool().await
    {
        let stage = redlnx_catalog::embedding_stage(hub_id);
        let _ = redlnx_catalog::Store::new(pool)
            .job_policy_set_user_paused(&stage, true)
            .await;
    }
    Ok(ModelRemovalResult {
        freed_bytes,
        status: feature_model_status(),
    })
}

fn managed_feature_models_dir() -> Option<PathBuf> {
    let dir = default_runtime_assets_dir().join("models");
    repair::is_managed_path(&dir).then_some(dir)
}

/// Cache directory for a downloaded search model (`<data>/models/clip/<id>`).
/// On Windows user installs `<data>` and the executable folder are the same
/// directory (case-insensitively), so `models/clip/<id>` sits under
/// `bundled_models_dir()`; bundled installers never ship `models/clip/`.
fn managed_search_model_dir(hub_id: &str) -> Option<PathBuf> {
    let dir = redlnx_ml::clip::clip_cache_dir(hub_id);
    let meta = fs::symlink_metadata(&dir).ok()?;
    (!meta.file_type().is_symlink() && meta.is_dir()).then_some(dir)
}

fn asset_disk_bytes(asset: &FeatureModelAsset, managed_dir: Option<&Path>) -> u64 {
    let Some(dir) = managed_dir else {
        return 0;
    };
    asset
        .files
        .iter()
        .flat_map(|file| [dir.join(file.name), dir.join(format!("{}.part", file.name))])
        .filter_map(|path| fs::symlink_metadata(path).ok())
        .filter(|meta| !meta.file_type().is_symlink() && meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

fn asset_download_bytes(asset: &FeatureModelAsset) -> u64 {
    asset
        .files
        .iter()
        .filter(|file| file.serves(None))
        .map(|file| file.size)
        .sum()
}

fn search_model_status(asset: &SearchModelAsset, compiling: &[String]) -> SearchModelInfo {
    let active = redlnx_ml::clip::search_model() == asset.hub_id;
    let bytes =
        managed_search_model_dir(asset.hub_id).map_or(0, |cache_dir| repair::disk_size(&cache_dir));
    let text = super::library::clip_text_status(asset.hub_id);
    let visual = if asset.hub_id == redlnx_ml::clip::DEFAULT_CLIP_MODEL {
        redlnx_ml::clip::ClipVisual::cached_status()
    } else {
        redlnx_ml::ModelLoadStatus::NotStarted
    };
    let ingest_running = active && super::library_ingest::is_running();
    let is_compiling = asset.hub_id == redlnx_ml::clip::DEFAULT_CLIP_MODEL
        && redlnx_ml::clip::SIGLIP2_TENSORRT_RTX_GRAPHS
            .iter()
            .any(|&(_, name, _)| compiling.iter().any(|graph| graph == name));
    SearchModelInfo {
        id: asset.id,
        license: asset.license,
        active,
        ready: redlnx_ml::clip::model_installed(asset.hub_id),
        bytes,
        removable: bytes > 0,
        loaded: matches!(text, redlnx_ml::ModelLoadStatus::Loaded { .. })
            || matches!(visual, redlnx_ml::ModelLoadStatus::Loaded { .. }),
        in_use: ingest_running
            || matches!(text, redlnx_ml::ModelLoadStatus::Loaded { in_use: true })
            || matches!(visual, redlnx_ml::ModelLoadStatus::Loaded { in_use: true }),
        loading: text == redlnx_ml::ModelLoadStatus::Loading
            || visual == redlnx_ml::ModelLoadStatus::Loading,
        compiling: is_compiling,
    }
}

fn remove_managed_model(model_id: &str) -> Result<(u64, Option<&'static str>), String> {
    let _install = FEATURE_MODEL_INSTALL
        .lock()
        .map_err(|_| "Model installer lock poisoned")?;
    let compiling = redlnx_app::engine_compile::compiling_graphs();

    if let Some(asset) = FEATURE_MODEL_ASSETS
        .iter()
        .find(|asset| asset.id == model_id)
    {
        if matches!(
            feature_model_load_status(asset.id),
            redlnx_ml::ModelLoadStatus::Loaded { in_use: true }
                | redlnx_ml::ModelLoadStatus::Loading
        ) {
            return Err("Model is currently in use; try again when it finishes.".to_string());
        }
        if asset
            .files
            .iter()
            .any(|file| compiling.iter().any(|graph| graph == file.name))
        {
            return Err("Model is currently compiling; try again when it finishes.".to_string());
        }
        redlnx_ml::release_idle_models(&[]);
        let Some(dir) = managed_feature_models_dir() else {
            return Ok((0, None));
        };
        let mut freed = 0u64;
        for file in asset.files {
            for candidate in [dir.join(file.name), dir.join(format!("{}.part", file.name))] {
                let Ok(meta) = fs::symlink_metadata(&candidate) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_file() {
                    continue;
                }
                fs::remove_file(&candidate)
                    .map_err(|error| format!("Failed to remove {}: {error}", file.name))?;
                freed += meta.len();
            }
        }
        if freed > 0 {
            redlnx_ml::runtime::prune_compiled_caches(|_| true);
        }
        return Ok((freed, None));
    }

    if let Some(asset) = SEARCH_MODEL_ASSETS
        .iter()
        .find(|asset| asset.id == model_id)
    {
        let info = search_model_status(asset, &compiling);
        if info.in_use || info.loading {
            return Err(
                "Search model is currently in use; pause indexing or wait for search to finish."
                    .to_string(),
            );
        }
        if info.compiling {
            return Err("Model is currently compiling; try again when it finishes.".to_string());
        }
        redlnx_ml::release_idle_models(&[]);
        let Some(cache_dir) = managed_search_model_dir(asset.hub_id) else {
            return Ok((0, Some(asset.hub_id)));
        };
        let freed = repair::disk_size(&cache_dir);
        fs::remove_dir_all(&cache_dir)
            .map_err(|error| format!("Failed to remove search model: {error}"))?;
        if freed > 0 {
            redlnx_ml::runtime::prune_compiled_caches(|_| true);
        }
        return Ok((freed, Some(asset.hub_id)));
    }

    Err(format!("Unknown model: {model_id}"))
}

pub fn feature_model_status() -> FeatureModelStatus {
    let birefnet_path = resolve_birefnet_model_path();
    let model_ready = |asset: &FeatureModelAsset| match asset.id {
        "depth-anything-v2-small" => resolve_depth_model_path().is_some(),
        "zim-vitb" => [ZIM_ENCODER_MODEL_FILE, ZIM_DECODER_MODEL_FILE]
            .iter()
            .all(|file| find_matting_model_file(file).is_some()),
        "birefnet-general" => [BIREFNET_MODEL_FILE, BIREFNET_WEBGPU_MODEL_FILE]
            .iter()
            .all(|file| find_matting_model_file(file).is_some()),
        // The fp16 pair; an earlier fp32 or portrait file still serves the
        // hair until it is installed (`resolve_matting_model_path`).
        "birefnet-matting" => [MATTING_FINE_FP16_MODEL_FILE, MATTING_FINE_GATHER_MODEL_FILE]
            .iter()
            .all(|file| find_matting_model_file(file).is_some()),
        // The sky producer owns its own resolver (bare runtime dir as well as
        // `models/`), so readiness asks it rather than the matting lookup.
        "upernet-sky" => {
            resolve_sky_mask_model_path().is_some_and(|path| path.ends_with(SKY_MASK_MODEL_FILE))
        }
        "face-parts-resnet18" => find_matting_model_file(FACE_PARSER_MODEL_FILE).is_some(),
        _ => asset
            .files
            .iter()
            .filter(|file| file.serves != Serves::TensorRtRtx)
            .all(|file| find_matting_model_file(file.name).is_some()),
    };
    // TensorRT-RTX's graph of a model counts where it is offered.
    let tensorrt_rtx_ready = |asset: &FeatureModelAsset| {
        asset
            .files
            .iter()
            .filter(|file| file.serves == Serves::TensorRtRtx && file.serves(None))
            .all(|file| find_matting_model_file(file.name).is_some())
    };
    let offered = offered_model_ids(None);
    let sessions = redlnx_ml::runtime::graph_sessions();
    let compiling = redlnx_app::engine_compile::compiling_graphs();
    let managed_dir = managed_feature_models_dir();
    let models: Vec<FeatureModelInfo> = FEATURE_MODEL_ASSETS
        .iter()
        .map(|asset| {
            let status = feature_model_load_status(asset.id);
            let graphs = || asset.files.iter().map(|file| file.name);
            let ready = model_ready(asset) && tensorrt_rtx_ready(asset);
            let disk_bytes = asset_disk_bytes(asset, managed_dir.as_deref());
            FeatureModelInfo {
                id: asset.id,
                file_name: asset.files[0].name,
                license: asset.license,
                offered: offered.contains(&asset.id),
                ready,
                bytes: if disk_bytes > 0 {
                    disk_bytes
                } else {
                    asset_download_bytes(asset)
                },
                removable: disk_bytes > 0,
                loaded: matches!(status, redlnx_ml::ModelLoadStatus::Loaded { .. }),
                in_use: matches!(status, redlnx_ml::ModelLoadStatus::Loaded { in_use: true }),
                loading: status == redlnx_ml::ModelLoadStatus::Loading,
                error: match status {
                    redlnx_ml::ModelLoadStatus::Failed(error) => Some(error),
                    _ => None,
                },
                providers: if ready || disk_bytes > 0 {
                    model_providers(graphs(), &sessions)
                } else {
                    Vec::new()
                },
                compiling: graphs().any(|graph| compiling.iter().any(|name| name == graph)),
            }
        })
        .collect();
    let search_models: Vec<SearchModelInfo> = SEARCH_MODEL_ASSETS
        .iter()
        .map(|asset| search_model_status(asset, &compiling))
        .collect();
    let required = |model: &&FeatureModelInfo| model.offered;
    FeatureModelStatus {
        installed_count: models
            .iter()
            .filter(required)
            .filter(|model| model.ready)
            .count(),
        total_count: models.iter().filter(required).count(),
        birefnet_fallback_ready: birefnet_path.as_ref().is_some_and(|path| {
            matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some(BIREFNET_FALLBACK_MODEL_FILE | BIREFNET_LITE_512_MODEL_FILE)
            )
        }),
        models,
        search_model_ready: search_models
            .iter()
            .find(|model| model.active)
            .is_some_and(|model| model.ready),
        search_models,
        reload_recommended: Vec::new(),
    }
}

/// The engines a model's graphs last ran on: per session consumer (ZIM's
/// encoder and decoder are two) the graph loaded last, the latest first.
fn model_providers<'a>(
    graphs: impl Iterator<Item = &'a str> + Clone,
    sessions: &[(String, redlnx_ml::runtime::GraphSession)],
) -> Vec<String> {
    let mut latest: Vec<&redlnx_ml::runtime::GraphSession> = Vec::new();
    for (_, session) in sessions
        .iter()
        .filter(|(graph, _)| graphs.clone().any(|name| name == graph))
    {
        match latest
            .iter_mut()
            .find(|kept| kept.consumer == session.consumer)
        {
            Some(kept) if kept.order < session.order => *kept = session,
            Some(_) => {}
            None => latest.push(session),
        }
    }
    latest.sort_by_key(|session| std::cmp::Reverse(session.order));
    let mut providers: Vec<String> = Vec::new();
    for session in latest {
        if !providers.contains(&session.provider) {
            providers.push(session.provider.clone());
        }
    }
    providers
}

pub fn install_feature_models(progress: ProgressSink<'_>) -> Result<(), String> {
    install_selected_feature_models(&selected_feature_models(None, None)?, None, progress)
        .map(|_| ())
}

/// `ids`, or every offered model; a model that does not run or fit here on
/// `engine` is refused. A model asked for by id (ArcFace R50 from People) is
/// the user's own choice; every offered model holds only what they want.
fn selected_feature_models(
    ids: Option<&[String]>,
    engine: Option<Engine>,
) -> Result<Vec<&'static FeatureModelAsset>, String> {
    let offered = offered_model_ids(engine);
    if let Some(ids) = ids {
        if ids.is_empty() {
            return Err("Select at least one model to install".to_string());
        }
        let fitting = fitting_model_ids(engine);
        for id in ids {
            if !FEATURE_MODEL_ASSETS.iter().any(|asset| asset.id == id) {
                return Err(format!("Unknown feature model: {id}"));
            }
            if !fitting.contains(&id.as_str()) {
                return Err(format!("{id} does not run on this machine"));
            }
        }
    }
    Ok(FEATURE_MODEL_ASSETS
        .iter()
        .filter(|asset| match ids {
            Some(ids) => ids.iter().any(|id| id == asset.id),
            None => offered.contains(&asset.id),
        })
        .collect())
}

fn feature_model_load_status(id: &str) -> redlnx_ml::ModelLoadStatus {
    super::mask_producer::feature_model_status(id)
}

fn install_selected_feature_models(
    assets: &[&FeatureModelAsset],
    engine: Option<Engine>,
    progress: ProgressSink<'_>,
) -> Result<Vec<&'static str>, String> {
    let _install = FEATURE_MODEL_INSTALL
        .lock()
        .map_err(|_| "Model installer lock poisoned")?;
    let models_dir = default_runtime_assets_dir().join("models");
    fs::create_dir_all(&models_dir)
        .map_err(|error| format!("Failed to create model directory: {error}"))?;

    let mut reload_recommended = Vec::new();
    let files: Vec<(&FeatureModelAsset, &ModelFile)> = assets
        .iter()
        .flat_map(|asset| asset.files.iter().map(move |file| (*asset, file)))
        .filter(|(_, file)| file.serves(engine))
        .collect();
    let mut installed = HashSet::new();
    for (index, (asset, file)) in files.iter().enumerate() {
        let target = models_dir.join(file.name);
        if target.is_file() && sha256_hex(&target)? == file.sha256 {
            continue;
        }
        if target.exists() {
            fs::remove_file(&target).map_err(|error| {
                format!("Failed to remove invalid {}: {error}", target.display())
            })?;
        }
        let url = feature_model_url(file);
        let spec = ArchiveSpec {
            url: &url,
            archive_name: file.name,
            label: asset.id,
            expected_sha256: Some(file.sha256),
            expected_size: Some(file.size),
            host_locked: true,
            flavour: None,
            package_index: index + 1,
            package_count: files.len(),
        };
        // The setup counts and names the models, not their files.
        let model_progress = |event: InstallProgress| {
            progress(InstallProgress {
                artifact: asset.id.to_string(),
                ..event
            })
        };
        fetch_pinned_archive(&spec, &models_dir, &model_progress, Feature::Models)?;
        if !installed.insert(asset.id) {
            continue;
        }
        // Replacing a file does not reload an existing ORT session. This is
        // install feedback, not sticky live status: a cache may later unload.
        if matches!(
            feature_model_load_status(asset.id),
            redlnx_ml::ModelLoadStatus::Loaded { .. } | redlnx_ml::ModelLoadStatus::Loading
        ) {
            reload_recommended.push(asset.id);
        }
    }
    Ok(reload_recommended)
}

/// Emit the one install-progress event the panel listens to.
fn progress_emitter(app: tauri::AppHandle) -> impl Fn(InstallProgress) {
    move |progress| {
        let _ = app.emit("runtime-install-progress", progress);
    }
}

async fn stage_runtime_flavour(
    app: tauri::AppHandle,
    flavour: RuntimeFlavour,
) -> Result<AccelerationSetupResult, String> {
    let runtime_dir = default_runtime_assets_dir();
    let worker_dir = runtime_dir.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let emit = progress_emitter(app);
        let sink: ProgressSink<'_> = &emit;
        install_flavour(&worker_dir, flavour, sink)
    })
    .await
    .map_err(|error| format!("runtime install task panicked: {error}"))??;

    let mut notes = outcome.notes;
    notes.push(RESTART_TO_LOAD_RUNTIME.to_string());
    Ok(AccelerationSetupResult {
        runtime_dir: runtime_dir.to_string_lossy().to_string(),
        downloaded_runtime: outcome.downloaded,
        staged_files: outcome.staged_files,
        selected_device: String::new(),
        notes,
    })
}

/// Installing an accelerated runtime takes the saved device off an explicit
/// pin, so the order the user arranged is what decides at the next start.
fn release_device_pin(state: &State<'_, AppState>) -> Result<String, String> {
    let mut runtime_settings = state.runtime_settings.lock().map_err(|e| e.to_string())?;
    if runtime_settings.device != "cpu" {
        runtime_settings.device = "auto".to_string();
        save_runtime_settings(&state.runtime_settings_path, &runtime_settings)?;
        apply_runtime_settings_environment(&runtime_settings);
    }
    Ok(runtime_settings.device.clone())
}

#[tauri::command]
pub async fn setup_acceleration_runtime(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<AccelerationSetupResult, String> {
    let mut result = stage_runtime_flavour(app, RuntimeFlavour::WebGpu).await?;
    result.selected_device = release_device_pin(&state)?;
    Ok(result)
}

#[tauri::command]
pub async fn download_cuda_runtime(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<AccelerationSetupResult, String> {
    let mut result = stage_runtime_flavour(app, RuntimeFlavour::Cuda).await?;
    result.selected_device = release_device_pin(&state)?;
    Ok(result)
}

/// Unlike CUDA and WebGPU this never touches the saved device: `auto` plus the
/// flavour on disk is exactly what the startup pick keys on.
#[tauri::command]
pub async fn download_directml_runtime(
    app: tauri::AppHandle,
) -> Result<AccelerationSetupResult, String> {
    stage_runtime_flavour(app, RuntimeFlavour::DirectMl).await
}

/// Like DirectML: `auto` plus the flavour on disk is what the startup pick
/// keys on, so the saved device stays as it is.
#[tauri::command]
pub async fn download_migraphx_runtime(
    app: tauri::AppHandle,
) -> Result<AccelerationSetupResult, String> {
    stage_runtime_flavour(app, RuntimeFlavour::MiGraphX).await
}

/// The plugin rides on the CUDA engine: the saved device stays as it is.
#[tauri::command]
pub async fn download_tensorrt_rtx_runtime(
    app: tauri::AppHandle,
) -> Result<AccelerationSetupResult, String> {
    stage_runtime_flavour(app, RuntimeFlavour::TensorRtRtx).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraProfileAssetsStatus {
    installed_look_count: usize,
    imported_dcp_count: usize,
    system_dcp_count: usize,
    system_dcp_available: bool,
}

#[tauri::command(async)]
pub async fn get_camera_profile_assets_status() -> Result<CameraProfileAssetsStatus, String> {
    // Off the main thread: counting the system's DCP profiles walks
    // thousands of files (0.7-2.2 s here).
    tauri::async_runtime::spawn_blocking(camera_profile_assets_status)
        .await
        .map_err(|error| format!("camera-profile status task panicked: {error}"))
}

#[tauri::command]
pub async fn download_camera_looks() -> Result<CameraProfileAssetsStatus, String> {
    tauri::async_runtime::spawn_blocking(install_camera_looks)
        .await
        .map_err(|error| format!("camera-look download task panicked: {error}"))??;
    Ok(camera_profile_assets_status())
}

#[tauri::command]
pub async fn import_system_camera_profiles() -> Result<CameraProfileAssetsStatus, String> {
    tauri::async_runtime::spawn_blocking(import_system_dcp_files)
        .await
        .map_err(|error| format!("camera-profile import task panicked: {error}"))??;
    Ok(camera_profile_assets_status())
}

#[tauri::command]
pub async fn import_camera_profiles_from_folder(
    folder: String,
) -> Result<CameraProfileAssetsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || import_profiles_from_folder(Path::new(&folder)))
        .await
        .map_err(|error| format!("camera-profile import task panicked: {error}"))??;
    Ok(camera_profile_assets_status())
}

fn camera_profile_assets_status() -> CameraProfileAssetsStatus {
    let system_dcp_files = find_system_dcp_files();
    CameraProfileAssetsStatus {
        installed_look_count: redlnx_app::camera_looks::installed_looks().len(),
        imported_dcp_count: redlnx_app::camera_looks::imported_dcp_files().len(),
        system_dcp_count: system_dcp_files.len(),
        system_dcp_available: !system_dcp_files.is_empty(),
    }
}

fn camera_looks_spec() -> ArchiveSpec<'static> {
    use redlnx_app::camera_looks::{CAMERA_LOOKS_ARCHIVE, CAMERA_LOOKS_SHA256, CAMERA_LOOKS_URL};
    ArchiveSpec {
        url: CAMERA_LOOKS_URL,
        archive_name: CAMERA_LOOKS_ARCHIVE,
        label: "camera looks",
        expected_sha256: Some(CAMERA_LOOKS_SHA256),
        expected_size: None,
        host_locked: true,
        flavour: None,
        package_index: 1,
        package_count: 1,
    }
}

/// The pack's files that are installed: its looks, its manifest and notice.
fn camera_looks_files() -> Vec<&'static str> {
    let mut files: Vec<&str> = redlnx_app::camera_looks::CAMERA_LOOKS
        .iter()
        .map(|look| look.file)
        .collect();
    files.extend(["manifest.json", "NOTICE.txt"]);
    files
}

fn install_camera_looks() -> Result<(), String> {
    use redlnx_app::camera_looks::camera_looks_dir;

    let cache = downloads_dir(&default_runtime_assets_dir());
    let archive =
        fetch_pinned_archive(&camera_looks_spec(), &cache, &no_progress, Feature::Models)?;

    let destination = camera_looks_dir();
    fs::create_dir_all(&destination)
        .map_err(|error| format!("failed to create camera-look directory: {error}"))?;
    let archive_file = fs::File::open(&archive.path)
        .map_err(|error| format!("failed to open camera-look archive: {error}"))?;
    let mut archive = ZipArchive::new(archive_file)
        .map_err(|error| format!("failed to read camera-look archive: {error}"))?;
    let allowed = camera_looks_files();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("failed to read camera-look entry: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|error| format!("failed to read camera-look entry name: {error}"))?;
        let Some(file_name) = Path::new(&*entry_name)
            .file_name()
            .and_then(|name| name.to_str())
        else {
            continue;
        };
        if !allowed.contains(&file_name) {
            continue;
        }
        let target = destination.join(file_name);
        let mut output = fs::File::create(&target)
            .map_err(|error| format!("failed to create {}: {error}", target.display()))?;
        copy(&mut entry, &mut output)
            .map_err(|error| format!("failed to extract {}: {error}", target.display()))?;
    }
    for required in allowed {
        if !destination.join(required).is_file() {
            return Err(format!("camera-look archive is missing {required}"));
        }
    }
    Ok(())
}

fn import_system_dcp_files() -> Result<(), String> {
    let sources = find_system_dcp_files();
    if sources.is_empty() {
        return Err("no local Adobe camera profiles were found".to_string());
    }
    copy_profiles_into_library(sources)
}

/// Import `.dcp` profiles from a user-chosen folder; on Linux, where there is
/// no install path to scan, this is the only way in.
///
/// `.dcp` only: the XMP "Look" profile documents reference their colour tables
/// by UUID without carrying them, so they could never render.
fn import_profiles_from_folder(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let sources = find_dcp_files_in_roots(vec![folder.to_path_buf()], FOLDER_IMPORT_DEPTH);
    if sources.is_empty() {
        return Err(format!(
            "no .dcp camera profiles were found in {}",
            folder.display()
        ));
    }
    copy_profiles_into_library(sources)
}

/// The one copy-into-library step both import sources share: same destination,
/// same sha dedup, so a profile that arrives twice by two routes lands once.
fn copy_profiles_into_library(sources: Vec<PathBuf>) -> Result<(), String> {
    let destination = redlnx_app::camera_looks::imported_dcp_dir();
    fs::create_dir_all(&destination)
        .map_err(|error| format!("failed to create imported profile directory: {error}"))?;
    for source in sources {
        let Some(file_name) = source.file_name() else {
            continue;
        };
        let target = destination.join(file_name);
        if target.is_file() && sha256_hex(&target)? == sha256_hex(&source)? {
            continue;
        }
        fs::copy(&source, &target).map_err(|error| {
            format!(
                "failed to import camera profile {}: {error}",
                source.display()
            )
        })?;
    }
    Ok(())
}

/// How deep a user-chosen folder is walked, as in the system profile scan: a
/// profile library is at most `<root>/<vendor>/<body>/<profile>.dcp`, and a
/// folder picked by mistake must not walk a whole drive.
const FOLDER_IMPORT_DEPTH: usize = 4;

fn find_system_dcp_files() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for variable in ["PROGRAMDATA", "APPDATA", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(variable) {
                roots.push(
                    PathBuf::from(root)
                        .join("Adobe")
                        .join("CameraRaw")
                        .join("CameraProfiles"),
                );
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        roots.push(PathBuf::from(
            "/Library/Application Support/Adobe/CameraRaw/CameraProfiles",
        ));
        if let Some(home) = dirs::home_dir() {
            roots.push(
                home.join("Library")
                    .join("Application Support")
                    .join("Adobe")
                    .join("CameraRaw")
                    .join("CameraProfiles"),
            );
        }
    }
    find_dcp_files_in_roots(roots, 4)
}

fn find_dcp_files_in_roots(roots: Vec<PathBuf>, max_depth: usize) -> Vec<PathBuf> {
    let mut by_name = BTreeMap::<String, Vec<PathBuf>>::new();
    let mut pending: Vec<(PathBuf, usize)> = roots.into_iter().map(|root| (root, 0)).collect();
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && depth < max_depth {
                pending.push((path, depth + 1));
            } else if path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("dcp"))
            {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                by_name.entry(name).or_default().push(path);
            }
        }
    }
    let mut files = Vec::new();
    for mut candidates in by_name.into_values() {
        candidates.sort();
        if candidates.len() == 1 {
            files.extend(candidates);
            continue;
        }
        let mut digests = HashSet::new();
        for path in candidates {
            if let Ok(digest) = sha256_hex(&path)
                && digests.insert(digest)
            {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}
