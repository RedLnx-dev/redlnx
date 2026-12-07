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

//! RedLnx - ML Library
//!
//! ONNX model runtime and inference.

mod cpu_budget;
pub use cpu_budget::{current_cpu_thread_limit, with_cpu_thread_limit};

pub mod birefnet;
pub mod click_segmenter;
pub mod clip;
mod cpu_session;
pub mod cull_eye_state;
pub mod cull_face_detector;
pub mod depth_anything;
pub mod download;
pub mod efficient_sam;
pub mod face_index;
pub mod face_parser;
pub mod foreground;
pub mod geocalib;
pub mod graph_probe;
mod inference_session;
mod managed_runtime;
pub mod matting;
pub mod migraphx;
mod model_cache;
pub mod modnet;
mod numeric_locale;
mod optimized_graph_cache;
mod optimized_graph_retention;
pub mod provider_capability;
mod raster_map;
pub mod runtime;
pub mod rvm;
pub mod scene_classifier;
pub mod scene_labels;
pub mod scene_multiaxis;
pub mod tensorrt_rtx;
pub mod upernet_sky;
pub mod vitmatte;
pub mod zim;

pub use birefnet::{
    BirefnetSegmenter, ForegroundMap, INPUT_SIZE as BIREFNET_INPUT_SIZE, PreparedBirefnetInput,
    prepare_birefnet_input, prepare_birefnet_input_sized,
};
pub use click_segmenter::ClickSegmenter;
pub use clip::{ClipEngine, ClipVisual, DEFAULT_CLIP_MODEL, ensure_model_cached};
pub use cull_eye_state::{CULL_EYE_INPUT_SIZE, CullEyeStateModel};
pub use cull_face_detector::{CullFaceDetection, CullFaceDetector};
pub use depth_anything::{
    DEFAULT_MAX_DIMENSION as DEPTH_DEFAULT_MAX_DIMENSION, DepthAnythingEstimator, RelativeDepthMap,
};
pub use efficient_sam::{
    ClickSelectionMap, EfficientSamSegmenter, INPUT_SIZE as EFFICIENT_SAM_INPUT_SIZE, SamPrompt,
    SamPromptBox, SamPromptPoint,
};
pub use face_index::{
    ALIGNED_SIDE as FACE_ALIGNED_SIDE, DETECTOR_BATCH as FACE_DETECTOR_BATCH, DetectorInput,
    FaceIndexDetector, FaceRecognizer, FaceVector, IndexedFace, RecognizerKind, align_face,
    eye_distance, yaw_degrees,
};
pub use face_parser::{FACE_PARSER_CLASSES, FACE_PARSER_SIZE, FaceClassMap, FaceParser};
pub use foreground::{ForegroundSegmenter, LightMattingSegmenter};
pub use geocalib::{GeoCalibEstimator, PerspectiveFields};
pub use inference_session::{
    hold_session, holds_idle_sessions, is_provider_run_failure, release_session_hold, session_held,
};
pub use managed_runtime::{
    ORT_API_MINOR, ORT_DYLIB_FILE, bootstrap_ort_for_cli, default_app_config_dir,
    default_app_data_dir, default_runtime_settings_path, first_existing_runtime_file,
    isolated_storage_root, managed_runtime_search_dirs, prepend_path_dir, resolve_core_dylib,
    resolve_core_dylib_where, resolve_managed_onnxruntime, set_isolated_storage_root,
    stale_core_minor,
};
pub use matting::MattingSegmenter;
pub use model_cache::{
    CachedModel, KeyedModelLoadCache, ModelLoadCache, ModelLoadStatus, SEARCH_MODEL_FAMILY,
    release_idle_models, release_least_recent_idle_model,
};
pub use modnet::ModnetMattingSegmenter;
pub use numeric_locale::with_onnx_numeric_locale;
pub use runtime::{
    ONNX_INFERENCE_STACK_BYTES, ProviderProbe, ProviderSnapshot, begin_ort_shutdown,
    cpu_is_the_plan, cuda_runtime_ready, directml_runtime_ready, forget_provider,
    initialize_onnxruntime, last_provider as last_runtime_provider, last_provider_downgrade,
    load_accelerated_session, load_cpu_session_pinned, load_session_with_cpu_threads,
    loaded_core_path, mask_cpu_allowed, physical_cpu_threads, preferred_provider_hint,
    probe_execution_providers, provider_fallback_chain, provider_registry_snapshot,
    provider_snapshots, register_render_adapter, requested_device, runtime_notes,
    spawn_onnx_inference_thread, vulkan_runtime_ready,
};
pub use rvm::RvmMattingSegmenter;
pub use scene_classifier::{
    SceneClassification, SceneClassifier, detect_meta_attributes, detect_meta_attributes_with_path,
    legacy_scene_scores,
};
pub use scene_labels::{MultiAxisPrediction, MultiAxisSubtype, scene_type_from_axes};
pub use scene_multiaxis::{
    AxisCondition, AxisKind, AxisSpec, MultiAxisClassification, MultiAxisSpec,
};
pub use upernet_sky::{SkyMap, UpernetSkySegmenter};
pub use vitmatte::{VITMATTE_TILE, VitMatteRefiner};
pub use zim::ZimSegmenter;
