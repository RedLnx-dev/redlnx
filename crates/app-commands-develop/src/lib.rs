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

//! Develop command handlers and desktop session state.
#![recursion_limit = "256"]

pub mod display_cm;
pub mod idle_memory;
#[cfg(all(target_os = "linux", feature = "gpu"))]
mod linux_photo_surface;
#[cfg(all(target_os = "linux", feature = "gpu"))]
pub mod linux_wayland_preview_host;
#[cfg(feature = "gpu")]
pub mod native_preview_presenter;
pub mod state;
pub mod tauri_commands;
pub(crate) use redlnx_app::settings_clipboard;
pub(crate) use redlnx_app::{runtime_setup, types};

pub fn owns_command(command: &str) -> bool {
    match command {
        "export_perf_config_get" => true,
        "export_perf_config_set" => true,
        "export_perf_memory" => true,
        "export_device_notices" => true,
        "watermark_definitions_list" => true,
        "watermark_definition_save" => true,
        "watermark_definition_delete" => true,
        "watermark_definition_duplicate" => true,
        "watermark_check" => true,
        "watermark_fonts_list" => true,
        "watermark_library_list" => true,
        "watermark_library_import" => true,
        "watermark_package_export" => true,
        "watermark_package_import" => true,
        "watermark_preview" => true,
        "lr_seam_report" => true,
        "activate_imported_style_look" => true,
        "auto_crop_suggest" => true,
        "auto_crop_set_working_set" => true,
        "export_processed_photos" | "render_for_editor" => true,
        "plugin_list" => true,
        "plugin_browser_index" => true,
        "plugin_install" => true,
        "plugin_consent" => true,
        "cancel_raster_export" => true,
        "print_photo_sizes"
        | "print_sheet_write"
        | "print_layouts_list"
        | "print_layout_save"
        | "print_layout_rename"
        | "print_layout_delete"
        | "print_jobs_list"
        | "print_job_save"
        | "print_job_rename"
        | "print_job_delete"
        | "print_watermark_asset_bytes"
        | "print_soft_proof_lut" => true,
        "export_multi_target" => true,
        "multi_export_pause" => true,
        "multi_export_cancel" => true,
        "export_run_status" => true,
        "export_run_pause" => true,
        "export_run_resume" => true,
        "export_run_stop" => true,
        "open_render_session" => true,
        "close_render_session" => true,
        "set_render_state" => true,
        "take_scope_readout" => true,
        "set_scope_demand" => true,
        "subscribe_render_frames" => true,
        "ack_render_frame" => true,
        "prefetch_develop_neighbours" => true,
        "denoise_precompute_enqueue" => true,
        "denoise_precompute_probe" => true,
        "denoise_precompute_cancel" => true,
        "denoise_precompute_progress" => true,
        "denoise_hold_release" => true,
        "get_mask_preview" => true,
        "upright_guided" => true,
        "upright_auto" => true,
        "upload_brush_raster" => true,
        "create_click_selection" => true,
        "click_hover_preview" => true,
        "click_prewarm" => true,
        "copy_mask_selections" => true,
        "detect_faces" => true,
        "create_face_part_selection" => true,
        "skin_tone_status" => true,
        "skin_match_status" => true,
        "switch_colour_mode" => true,
        "colorist_wheel_colours" => true,
        "colorist_wheel_vertices" => true,
        "point_color_chart" => true,
        "point_color_field" => true,
        "point_color_range_map" => true,
        "mask_selection_map" => true,
        "tonal_zone_profile" => true,
        "tonal_zone_histogram" => true,
        "suggest_retouch_source" => true,
        "detect_red_eyes" => true,
        "resolve_transform_crop" => true,
        "retouch_frame" => true,
        "rotate_quarter_turn" => true,
        "prepare_depth_map" => true,
        "load_camera_preview_jpeg" => true,
        "load_embedded_preview_jpeg" => true,
        "pick_wb_sample" => true,
        "film_negative_pick_base" => true,
        "film_negative_detect" => true,
        "film_negative_auto" => true,
        "film_negative_roll" => true,
        "film_negative_frame" => true,
        "film_negative_scope" => true,
        "pick_native_point_color" => true,
        "pick_depth" => true,
        "auto_white_balance" => true,
        "auto_develop" => true,
        "record_auto_develop" => true,
        "read_photo_settings" => true,
        "merge_paste_settings" => true,
        "settings_clipboard" => true,
        "paste_settings_batch" => true,
        "set_match_propose" => true,
        "set_match_preview" => true,
        "export_current_jpg" => true,
        "load_xmp_sidecar" => true,
        "reset_photo_adjustments" => true,
        "develop_history" | "name_develop_version" | "label_develop_version" => true,
        "save_xmp_sidecar" => true,
        "retry_unwritten_sidecars" => true,
        "activate_photo_variant" => true,
        "list_photo_variants" => true,
        "create_photo_variant" => true,
        "duplicate_photo_variant" => true,
        "rename_photo_variant" => true,
        "save_photo_variant" => true,
        "delete_photo_variant" => true,
        "list_camera_profile_options" => true,
        "get_current_scene_label" => true,
        "list_lenses" => true,
        "set_lens_override" => true,
        "load_style_look" => true,
        "clear_style_look" => true,
        "get_style_look_info" => true,
        "list_look_packs" => true,
        "import_cube_lut" => true,
        "reference_colour_match" => true,
        "set_active_look_pack" => true,
        "active_colour_tables" => true,
        "mood_read" => true,
        "mood_preview" => true,
        "mood_write" => true,
        "mood_visible" => true,
        "render_look_pack_thumbnails" => true,
        "publish_develop_preview" => true,
        #[cfg(feature = "gpu")]
        "refresh_develop_preview" => true,
        #[cfg(feature = "gpu")]
        "set_native_preview_viewport" => true,
        #[cfg(feature = "gpu")]
        "set_native_reference" => true,
        #[cfg(feature = "gpu")]
        "soft_proof_profiles"
        | "soft_proof_import"
        | "soft_proof_remove"
        | "soft_proof_out_of_gamut"
        | "set_soft_proof" => true,
        #[cfg(feature = "gpu")]
        "drop_native_baseline" => true,
        #[cfg(feature = "gpu")]
        "sample_native_wb_roi" => true,
        #[cfg(feature = "gpu")]
        "redraw_native_preview_overlay" => true,
        #[cfg(feature = "gpu")]
        "set_native_preview_overlay_animation" => true,
        _ => false,
    }
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        tauri_commands::export_perf::export_perf_config_get,
        tauri_commands::export_perf::export_perf_config_set,
        tauri_commands::export_perf::export_perf_memory,
        tauri_commands::export_perf::export_device_notices,
        tauri_commands::watermark_library::watermark_definitions_list,
        tauri_commands::watermark_library::watermark_definition_save,
        tauri_commands::watermark_library::watermark_definition_delete,
        tauri_commands::watermark_library::watermark_definition_duplicate,
        tauri_commands::watermark_library::watermark_check,
        tauri_commands::watermark_fonts::watermark_fonts_list,
        tauri_commands::watermark::watermark_library_list,
        tauri_commands::watermark::watermark_library_import,
        tauri_commands::watermark_package::watermark_package_export,
        tauri_commands::watermark_package::watermark_package_import,
        tauri_commands::watermark_preview::watermark_preview,
        tauri_commands::lr_seam::lr_seam_report,
        tauri_commands::imported_styles::activate_imported_style_look,
        tauri_commands::auto_crop::auto_crop_suggest,
        tauri_commands::auto_crop::auto_crop_set_working_set,
        tauri_commands::raster_export::export_processed_photos,
        tauri_commands::raster_export::render_for_editor,
        tauri_commands::plugins::plugin_list,
        tauri_commands::plugins::plugin_browser_index,
        tauri_commands::plugins::plugin_install,
        tauri_commands::plugins::plugin_consent,
        tauri_commands::raster_export::cancel_raster_export,
        tauri_commands::print_sheet::print_photo_sizes,
        tauri_commands::print_sheet::print_sheet_write,
        tauri_commands::print_sheet::print_layouts_list,
        tauri_commands::print_sheet::print_layout_save,
        tauri_commands::print_sheet::print_layout_rename,
        tauri_commands::print_sheet::print_layout_delete,
        tauri_commands::print_sheet::print_jobs_list,
        tauri_commands::print_sheet::print_job_save,
        tauri_commands::print_sheet::print_job_rename,
        tauri_commands::print_sheet::print_job_delete,
        tauri_commands::print_sheet::print_watermark_asset_bytes,
        tauri_commands::print_sheet::print_soft_proof_lut,
        tauri_commands::raster_export_multi::export_multi_target,
        tauri_commands::raster_export_multi::multi_export_pause,
        tauri_commands::raster_export_multi::multi_export_cancel,
        tauri_commands::export_run::export_run_status,
        tauri_commands::export_run::export_run_pause,
        tauri_commands::export_run::export_run_resume,
        tauri_commands::export_run::export_run_stop,
        tauri_commands::render_session::open_render_session,
        tauri_commands::render_session::close_render_session,
        tauri_commands::render_session::set_render_state,
        tauri_commands::scope_readout::take_scope_readout,
        tauri_commands::scope_readout::set_scope_demand,
        tauri_commands::render_frame_channel::subscribe_render_frames,
        tauri_commands::render_frame_channel::ack_render_frame,
        tauri_commands::develop_prefetch::prefetch_develop_neighbours,
        tauri_commands::denoise_precompute::denoise_precompute_enqueue,
        tauri_commands::denoise_precompute::denoise_precompute_probe,
        tauri_commands::denoise_precompute::denoise_precompute_cancel,
        tauri_commands::denoise_precompute::denoise_precompute_progress,
        tauri_commands::denoise_precompute::denoise_hold_release,
        tauri_commands::mask_preview::get_mask_preview,
        tauri_commands::upright::upright_guided,
        tauri_commands::upright::upright_auto,
        tauri_commands::brush_raster::upload_brush_raster,
        tauri_commands::sam_select::create_click_selection,
        tauri_commands::sam_select::click_hover_preview,
        tauri_commands::sam_select::click_prewarm,
        tauri_commands::sam_select::copy_mask_selections,
        tauri_commands::face_parts::detect_faces,
        tauri_commands::face_parts::create_face_part_selection,
        tauri_commands::point_color::skin_tone_status,
        tauri_commands::point_color::skin_match_status,
        tauri_commands::colour_mode::switch_colour_mode,
        tauri_commands::colour_mode::colorist_wheel_colours,
        tauri_commands::colorist_wheel::colorist_wheel_vertices,
        tauri_commands::point_color::point_color_chart,
        tauri_commands::point_color::point_color_field,
        tauri_commands::point_color::point_color_range_map,
        tauri_commands::point_color::mask_selection_map,
        tauri_commands::tonal_zones::tonal_zone_profile,
        tauri_commands::tonal_zones::tonal_zone_histogram,
        tauri_commands::manual_edit::suggest_retouch_source,
        tauri_commands::manual_edit::detect_red_eyes,
        tauri_commands::manual_edit::resolve_transform_crop,
        tauri_commands::manual_edit::retouch_frame,
        tauri_commands::quarter_turn::rotate_quarter_turn,
        tauri_commands::depth_map::prepare_depth_map,
        tauri_commands::manual_edit::load_camera_preview_jpeg,
        tauri_commands::manual_edit::load_embedded_preview_jpeg,
        tauri_commands::manual_edit::pick_wb_sample,
        tauri_commands::film_negative::film_negative_pick_base,
        tauri_commands::film_negative::film_negative_detect,
        tauri_commands::film_negative::film_negative_auto,
        tauri_commands::film_negative::film_negative_roll,
        tauri_commands::film_negative::film_negative_frame,
        tauri_commands::film_negative::film_negative_scope,
        tauri_commands::point_color::pick_native_point_color,
        tauri_commands::point_color::pick_depth,
        tauri_commands::manual_edit::auto_white_balance,
        tauri_commands::manual_edit::auto_develop,
        tauri_commands::manual_edit::record_auto_develop,
        tauri_commands::settings_paste::read_photo_settings,
        tauri_commands::settings_paste::merge_paste_settings,
        tauri_commands::settings_paste::settings_clipboard,
        tauri_commands::settings_paste::paste_settings_batch,
        tauri_commands::set_match::set_match_propose,
        tauri_commands::set_match::set_match_preview,
        tauri_commands::manual_edit::export_current_jpg,
        tauri_commands::manual_edit::load_xmp_sidecar,
        tauri_commands::manual_edit::reset_photo_adjustments,
        tauri_commands::manual_edit::develop_history,
        tauri_commands::manual_edit::name_develop_version,
        tauri_commands::manual_edit::label_develop_version,
        tauri_commands::manual_edit::save_xmp_sidecar,
        tauri_commands::manual_edit::retry_unwritten_sidecars,
        tauri_commands::manual_edit::activate_photo_variant,
        tauri_commands::manual_edit::list_photo_variants,
        tauri_commands::manual_edit::create_photo_variant,
        tauri_commands::manual_edit::duplicate_photo_variant,
        tauri_commands::manual_edit::rename_photo_variant,
        tauri_commands::manual_edit::save_photo_variant,
        tauri_commands::manual_edit::delete_photo_variant,
        tauri_commands::manual_edit::list_camera_profile_options,
        tauri_commands::manual_edit::get_current_scene_label,
        tauri_commands::manual_edit::list_lenses,
        tauri_commands::manual_edit::set_lens_override,
        tauri_commands::mood_look::load_style_look,
        tauri_commands::mood_look::clear_style_look,
        tauri_commands::mood_look::get_style_look_info,
        tauri_commands::look_packs::list_look_packs,
        tauri_commands::lut_import::import_cube_lut,
        tauri_commands::reference_match::reference_colour_match,
        tauri_commands::look_packs::set_active_look_pack,
        tauri_commands::colour_tables::active_colour_tables,
        tauri_commands::look_thumbs::render_look_pack_thumbnails,
        tauri_commands::mood::mood_read,
        tauri_commands::mood::mood_preview,
        tauri_commands::mood::mood_write,
        tauri_commands::mood::mood_visible,
        tauri_commands::develop_preview::publish_develop_preview,
        #[cfg(feature = "gpu")]
        tauri_commands::develop_preview::refresh_develop_preview,
        #[cfg(feature = "gpu")]
        native_preview_presenter::set_native_preview_viewport,
        #[cfg(feature = "gpu")]
        native_preview_presenter::set_native_reference,
        #[cfg(feature = "gpu")]
        tauri_commands::soft_proof::soft_proof_profiles,
        #[cfg(feature = "gpu")]
        tauri_commands::soft_proof::soft_proof_import,
        #[cfg(feature = "gpu")]
        tauri_commands::soft_proof::soft_proof_remove,
        #[cfg(feature = "gpu")]
        tauri_commands::soft_proof::soft_proof_out_of_gamut,
        #[cfg(feature = "gpu")]
        tauri_commands::soft_proof::set_soft_proof,
        #[cfg(feature = "gpu")]
        native_preview_presenter::drop_native_baseline,
        #[cfg(feature = "gpu")]
        native_preview_presenter::sample_native_wb_roi,
        #[cfg(feature = "gpu")]
        native_preview_presenter::redraw_native_preview_overlay,
        #[cfg(feature = "gpu")]
        native_preview_presenter::set_native_preview_overlay_animation,
    ]
}
