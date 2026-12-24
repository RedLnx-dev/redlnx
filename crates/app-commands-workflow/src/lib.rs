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

//! Workflow command handlers.
#![recursion_limit = "256"]

pub mod tauri_commands;
pub(crate) use redlnx_app::{logging, runtime_setup, types, user_profile};
pub(crate) use redlnx_app_commands_develop::state;

pub fn owns_command(command: &str) -> bool {
    matches!(
        command,
        "user_profile_status"
            | "load_user_profile"
            | "save_user_profile"
            | "complete_wizard"
            | "get_liberation_summary"
            | "log_ui_error"
            | "import_lr_preset"
            | "import_lr_preset_folder"
            | "save_develop_preset"
            | "preview_style_sample"
            | "get_available_styles"
            | "get_style_detail"
            | "get_personal_style_detail"
            | "update_style_preview_image"
            | "set_style_cover_from_bytes"
            | "get_style_set_photos"
            | "get_runtime_settings"
            | "update_runtime_settings"
            | "set_ui_zoom"
            | "set_media_watcher_enabled"
            | "suppress_media_device"
            | "get_runtime_status"
            | "setup_acceleration_runtime"
            | "download_cuda_runtime"
            | "download_directml_runtime"
            | "download_migraphx_runtime"
            | "download_tensorrt_rtx_runtime"
            | "get_feature_model_status"
            | "get_engine_compile_status"
            | "engine_compile_plan"
            | "compile_engines_now"
            | "check_for_update"
            | "download_feature_models"
            | "download_search_model"
            | "remove_feature_model"
            | "repair_models"
            | "remove_unused_models"
            | "get_hardware_offer"
            | "get_camera_profile_assets_status"
            | "download_camera_looks"
            | "import_system_camera_profiles"
            | "import_camera_profiles_from_folder"
            | "create_style_variant"
            | "rename_style_bundle"
            | "set_style_edit"
            | "delete_style_bundle"
            | "get_app_storage_info"
            | "export_style_bundle"
            | "inspect_jpg_folder"
            | "train_from_jpg_folder"
            | "library_workspace_export"
            | "catalog_from_workspace"
            | "library_workspace_import"
            | "export_style_as_pack"
            | "import_style_pack"
    )
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        tauri_commands::wizard::user_profile_status,
        tauri_commands::wizard::load_user_profile,
        tauri_commands::wizard::save_user_profile,
        tauri_commands::wizard::complete_wizard,
        tauri_commands::wizard::get_liberation_summary,
        tauri_commands::ui_log::log_ui_error,
        tauri_commands::lr_preset::import_lr_preset,
        tauri_commands::lr_preset::import_lr_preset_folder,
        tauri_commands::lr_preset::save_develop_preset,
        tauri_commands::batch_bridge::preview_style_sample,
        tauri_commands::style::get_available_styles,
        tauri_commands::style::get_style_detail,
        tauri_commands::style::get_personal_style_detail,
        tauri_commands::style::update_style_preview_image,
        tauri_commands::style::set_style_cover_from_bytes,
        tauri_commands::style::get_style_set_photos,
        tauri_commands::settings::get_runtime_settings,
        tauri_commands::settings::update_runtime_settings,
        tauri_commands::settings::set_ui_zoom,
        tauri_commands::settings::set_media_watcher_enabled,
        tauri_commands::settings::suppress_media_device,
        tauri_commands::settings::get_runtime_status,
        tauri_commands::settings::setup_acceleration_runtime,
        tauri_commands::settings::download_cuda_runtime,
        tauri_commands::settings::download_directml_runtime,
        tauri_commands::settings::download_migraphx_runtime,
        tauri_commands::settings::download_tensorrt_rtx_runtime,
        tauri_commands::settings::get_feature_model_status,
        tauri_commands::settings::get_engine_compile_status,
        tauri_commands::settings::engine_compile_plan,
        tauri_commands::settings::compile_engines_now,
        tauri_commands::settings::check_for_update,
        tauri_commands::settings::download_feature_models,
        tauri_commands::settings::download_search_model,
        tauri_commands::settings::remove_feature_model,
        tauri_commands::settings::repair::repair_models,
        tauri_commands::settings::repair::remove_unused_models,
        tauri_commands::settings::get_hardware_offer,
        tauri_commands::settings::get_camera_profile_assets_status,
        tauri_commands::settings::download_camera_looks,
        tauri_commands::settings::import_system_camera_profiles,
        tauri_commands::settings::import_camera_profiles_from_folder,
        tauri_commands::style::create_style_variant,
        tauri_commands::style::rename_style_bundle,
        tauri_commands::style::set_style_edit,
        tauri_commands::style::delete_style_bundle,
        tauri_commands::style::get_app_storage_info,
        tauri_commands::style::export_style_bundle,
        tauri_commands::train_jpg_folder::inspect_jpg_folder,
        tauri_commands::train_jpg_folder::train_from_jpg_folder,
        tauri_commands::workspace_transfer::library_workspace_export,
        tauri_commands::workspace_transfer::catalog_from_workspace,
        tauri_commands::workspace_transfer::library_workspace_import,
        tauri_commands::style_pack::export_style_as_pack,
        tauri_commands::style_pack::import_style_pack,
    ]
}
