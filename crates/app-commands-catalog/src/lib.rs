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

//! Catalog command handlers.
#![recursion_limit = "256"]

pub mod tauri_commands;
pub(crate) use redlnx_app::{logging, types, user_profile};
pub(crate) use redlnx_app_commands_develop::state;

pub fn owns_command(command: &str) -> bool {
    matches!(
        command,
        "photo_merge_prepare"
            | "photo_merge_save"
            | "photo_merge_progress"
            | "photo_merge_cancel"
            | "photo_merge_preview"
            | "photo_merge_discard"
            | "library_merge_stacks"
            | "library_set_merge_stacked"
            | "library_create_stack"
            | "app_warmup"
            | "console_first_paint"
            | "find_photos_in_folders"
            | "analyze_cull_batch"
            | "save_cull_ratings"
            | "retry_unwritten_metadata"
            | "record_cull_choices"
            | "load_photo_previews"
            | "library_status"
            | "library_import_lrcats"
            | "library_inspect_lrcat"
            | "library_import_lrcat_scoped"
            | "library_prepare_lrcat_sync"
            | "library_apply_lrcat_sync"
            | "library_cancel_lrcat_sync"
            | "library_undo_last_lrcat_sync"
            | "library_catalog_import_progress"
            | "library_catalog_sources"
            | "library_buckets"
            | "library_bucket_assets"
            | "library_thumbnail"
            | "library_search"
            | "library_scope_position"
            | "library_facet_vocab"
            | "library_ingest_start"
            | "library_ingest_pause"
            | "library_ingest_progress"
            | "library_fingerprint_start"
            | "library_semantic_start"
            | "library_semantic_pause"
            | "library_semantic_progress"
            | "library_faces_embed_start"
            | "library_faces_embed_pause"
            | "library_faces_embed_progress"
            | "library_faces_recent"
            | "library_people_list"
            | "library_people_photos"
            | "library_people_faces"
            | "library_people_regroup"
            | "library_people_grouping_progress"
            | "library_people_similar"
            | "library_people_assign_faces"
            | "library_people_set_cover"
            | "library_people_event_span"
            | "library_faces_stale"
            | "library_faces_drop_stale"
            | "library_people_of_face"
            | "library_people_photo_faces"
            | "library_people_face_crop"
            | "library_people_rename"
            | "library_people_hide"
            | "library_people_merge"
            | "library_people_undo_merge"
            | "library_people_reject_faces"
            | "library_people_keep_apart"
            | "library_people_not_faces"
            | "library_people_forget"
            | "library_people_erase_vectors"
            | "library_people_erase_all_vectors"
            | "library_fingerprint_pause"
            | "library_fingerprint_progress"
            | "library_previews_start"
            | "library_previews_pause"
            | "library_previews_progress"
            | "library_previews_config_get"
            | "library_previews_config_set"
            | "library_previews_stats"
            | "library_previews_purge"
            | "library_previews_retry_failed"
            | "library_preview_large"
            | "library_asset_details"
            | "library_iptc"
            | "library_iptc_update"
            | "library_iptc_backfill_start"
            | "library_iptc_backfill_pause"
            | "library_iptc_backfill_progress"
            | "library_iptc"
            | "library_iptc_update"
            | "library_keywords"
            | "library_keywords_update"
            | "library_map_extent"
            | "library_map_assets"
            | "library_map_members"
            | "library_map_close"
            | "map_place_search"
            | "preview_gpx_geotag"
            | "gpx_track_geometry"
            | "apply_gpx_geotag"
            | "geotag_progress"
            | "undo_gpx_geotag"
            | "library_asset_details_for_path"
            | "similar_photos"
            | "library_collection_create"
            | "library_collection_rename"
            | "library_collection_move"
            | "library_collection_delete"
            | "library_collection_set_cover"
            | "library_collection_set_style"
            | "library_collection_reorder"
            | "library_collection_add_assets"
            | "library_collection_remove_assets"
            | "library_collection_toggle_assets"
            | "library_collection_transfer_assets"
            | "library_collections_rebuild"
            | "library_workspace_list"
            | "library_workspace_create"
            | "library_workspace_from_source"
            | "library_workspace_update"
            | "library_workspace_delete"
            | "library_workspace_folders"
            | "library_workspace_collections"
            | "library_workspace_auto_import"
            | "library_train_include_set"
            | "library_train_clear"
            | "library_train_flags"
            | "library_train_sources"
            | "train_invitation"
            | "library_smart_collection_save"
            | "library_smart_collection_update"
            | "library_smart_collection_run"
            | "library_folder_tree"
            | "library_collection_tree"
            | "library_collection_cards"
            | "library_capture_time_targets"
            | "library_capture_time_apply"
            | "library_import_paths"
            | "import_list_dir"
            | "import_dir_exists"
            | "import_create_folder"
            | "import_rename_folder"
            | "library_import_scan"
            | "library_import_scan_cancel"
            | "library_import_inspect"
            | "library_import_page"
            | "library_import_duplicate_scan"
            | "library_import_dates"
            | "library_import_developed"
            | "library_import_start"
            | "library_import_pause"
            | "library_import_resume"
            | "library_import_job_progress"
            | "library_import_job_photos"
            | "library_asset_availability"
            | "library_set_variant_grading"
            | "library_volume_availability"
            | "library_volume_space"
            | "library_missing_scan_start"
            | "library_missing_scan_cancel"
            | "library_missing_scan_progress"
            | "library_missing_groups"
            | "library_recent_operations"
            | "library_operation_action"
            | "library_asset_disk_usage"
            | "library_delete_from_disk"
            | "library_trash_status"
            | "library_trash_restore"
            | "library_trash_purge"
            | "library_relocate_preview"
            | "library_relocate_apply"
            | "library_missing_locate"
            | "library_missing_locate_cancel"
            | "library_missing_twins"
            | "library_missing_twins_merge"
            | "library_relocate_apply_located"
            | "library_remove_from_catalog"
            | "library_fileops_plan"
            | "library_fileops_plan_folder"
            | "library_rename_photos"
            | "library_rename_scope"
            | "library_fileops_move"
            | "library_rename_photo"
            | "library_rename_photos"
            | "library_rename_scope"
            | "library_rename_photos"
            | "library_rename_scope"
            | "library_fileops_move_folder"
            | "library_fileops_undo"
            | "auto_cull_assist"
            | "mood_apply_style"
            | "plan_import_apply"
            | "plan_smart_apply"
            | "adjusted_photos"
            | "job_correction_suggestions"
            | "cancel_import_apply"
            | "commit_import_apply"
            | "undo_import_apply"
            | "record_style_prediction"
            | "restore_style_version"
            | "get_style_learning"
            | "reset_style_learning"
            | "set_style_auto_flags"
            | "lock_style"
            | "library_dedup_groups"
            | "library_dedup_merge_groups"
            | "library_dedup_pause"
            | "library_dedup_progress"
            | "library_neardup_scan_start"
            | "library_neardup_scan_pause"
            | "library_neardup_progress"
            | "library_neardup_groups"
            | "library_neardup_merge"
            | "ui_activity_heartbeat"
            | "governor_status"
            | "hot_folder_status"
            | "hot_folder_start"
            | "hot_folder_pause"
            | "hot_folder_resume"
            | "hot_folder_stop"
            | "job_policy_list"
            | "job_policy_set"
            | "restart_app"
            | "library_store_failed"
            | "repair_library_and_restart"
            | "security_blocks"
            | "dismiss_security_block"
            | "catalog_backup_estimate"
            | "catalog_compact_estimate"
            | "catalog_compact"
            | "catalog_backup_create"
            | "catalog_backup_inspect"
            | "catalog_backup_restore"
            | "catalog_status"
            | "catalog_open"
            | "catalog_create"
            | "catalog_move"
            | "catalog_pending_workspace"
            | "catalog_pending_workspace_done"
            | "train_style_pack"
            | "get_training_snapshot"
            | "cancel_xmp_profiling"
            | "pause_xmp_profiling"
            | "resume_xmp_profiling"
    )
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        tauri_commands::photo_merge::photo_merge_prepare,
        tauri_commands::photo_merge::photo_merge_save,
        tauri_commands::photo_merge::photo_merge_progress,
        tauri_commands::photo_merge::photo_merge_cancel,
        tauri_commands::photo_merge::photo_merge_preview,
        tauri_commands::photo_merge::photo_merge_discard,
        tauri_commands::photo_merge::library_merge_stacks,
        tauri_commands::photo_merge::library_set_merge_stacked,
        tauri_commands::photo_merge::library_create_stack,
        tauri_commands::warmup::app_warmup,
        tauri_commands::warmup::console_first_paint,
        tauri_commands::processing::find_photos_in_folders,
        tauri_commands::processing::analyze_cull_batch,
        tauri_commands::processing::save_cull_ratings,
        tauri_commands::processing::retry_unwritten_metadata,
        tauri_commands::processing::record_cull_choices,
        tauri_commands::processing::previews::load_photo_previews,
        tauri_commands::library::library_status,
        tauri_commands::library_catalog_import::library_import_lrcats,
        tauri_commands::library_catalog_import::library_inspect_lrcat,
        tauri_commands::library_catalog_import::library_import_lrcat_scoped,
        tauri_commands::library_catalog_import::library_prepare_lrcat_sync,
        tauri_commands::library_catalog_import::library_apply_lrcat_sync,
        tauri_commands::library_catalog_import::library_cancel_lrcat_sync,
        tauri_commands::library_catalog_import::library_undo_last_lrcat_sync,
        tauri_commands::library_catalog_import::library_catalog_import_progress,
        tauri_commands::library_catalog_import::library_catalog_sources,
        tauri_commands::library::library_buckets,
        tauri_commands::library::library_bucket_assets,
        tauri_commands::library::library_thumbnail,
        tauri_commands::library::library_search,
        tauri_commands::library::library_scope_position,
        tauri_commands::library::library_facet_vocab,
        tauri_commands::library_ingest::library_ingest_start,
        tauri_commands::library_ingest::library_ingest_pause,
        tauri_commands::library_ingest::library_ingest_progress,
        tauri_commands::library_fingerprint::library_fingerprint_start,
        tauri_commands::library_semantic::library_semantic_start,
        tauri_commands::library_semantic::library_semantic_pause,
        tauri_commands::library_semantic::library_semantic_progress,
        tauri_commands::library_faces::library_faces_embed_start,
        tauri_commands::library_faces::library_faces_embed_pause,
        tauri_commands::library_faces::library_faces_embed_progress,
        tauri_commands::library_faces::library_faces_recent,
        tauri_commands::library_people::library_people_list,
        tauri_commands::library_people::library_people_photos,
        tauri_commands::library_people::library_people_faces,
        tauri_commands::library_people::library_people_regroup,
        tauri_commands::library_people::library_people_grouping_progress,
        tauri_commands::library_people::library_people_similar,
        tauri_commands::library_people::library_people_assign_faces,
        tauri_commands::library_people::library_people_set_cover,
        tauri_commands::library_people::library_people_event_span,
        tauri_commands::library_people::library_faces_stale,
        tauri_commands::library_people::library_faces_drop_stale,
        tauri_commands::library_people::library_people_of_face,
        tauri_commands::library_people::library_people_photo_faces,
        tauri_commands::library_people::library_people_face_crop,
        tauri_commands::library_people::library_people_rename,
        tauri_commands::library_people::library_people_hide,
        tauri_commands::library_people::library_people_merge,
        tauri_commands::library_people::library_people_undo_merge,
        tauri_commands::library_people::library_people_reject_faces,
        tauri_commands::library_people::library_people_keep_apart,
        tauri_commands::library_people::library_people_not_faces,
        tauri_commands::library_people::library_people_forget,
        tauri_commands::library_people::library_people_erase_vectors,
        tauri_commands::library_people::library_people_erase_all_vectors,
        tauri_commands::library_fingerprint::library_fingerprint_pause,
        tauri_commands::library_fingerprint::library_fingerprint_progress,
        tauri_commands::library_previews::library_previews_start,
        tauri_commands::library_previews::library_previews_pause,
        tauri_commands::library_previews::library_previews_progress,
        tauri_commands::library_previews::library_previews_config_get,
        tauri_commands::library_iptc::library_iptc,
        tauri_commands::library_iptc::library_iptc_update,
        tauri_commands::library_iptc::library_iptc_backfill_start,
        tauri_commands::library_iptc::library_iptc_backfill_pause,
        tauri_commands::library_iptc::library_iptc_backfill_progress,
        tauri_commands::library_previews::library_previews_config_set,
        tauri_commands::library_previews::library_previews_stats,
        tauri_commands::library_previews::library_previews_purge,
        tauri_commands::library_previews::library_previews_retry_failed,
        tauri_commands::library_iptc::library_iptc,
        tauri_commands::library_iptc::library_iptc_update,
        tauri_commands::library::library_preview_large,
        tauri_commands::library::library_asset_details,
        tauri_commands::library_keywords::library_keywords,
        tauri_commands::library_keywords::library_keywords_update,
        tauri_commands::library_map::library_map_extent,
        tauri_commands::library_map::library_map_assets,
        tauri_commands::library_map::library_map_members,
        tauri_commands::library_map::library_map_close,
        tauri_commands::library_map::map_place_search,
        tauri_commands::gpx_geotag::preview_gpx_geotag,
        tauri_commands::gpx_geotag::gpx_track_geometry,
        tauri_commands::gpx_geotag::apply_gpx_geotag,
        tauri_commands::gpx_geotag::geotag_progress,
        tauri_commands::gpx_geotag::undo_gpx_geotag,
        tauri_commands::library::library_asset_details_for_path,
        tauri_commands::library::similar_photos,
        tauri_commands::library_collections::library_collection_create,
        tauri_commands::library_collections::library_collection_rename,
        tauri_commands::library_collections::library_collection_move,
        tauri_commands::library_collections::library_collection_delete,
        tauri_commands::library_collections::library_collection_set_cover,
        tauri_commands::library_collections::library_collection_set_style,
        tauri_commands::library_collections::library_collection_reorder,
        tauri_commands::library_collections::library_collection_add_assets,
        tauri_commands::library_collections::library_collection_remove_assets,
        tauri_commands::library_collections::library_collection_toggle_assets,
        tauri_commands::library_collections::library_collection_transfer_assets,
        tauri_commands::library_collections::library_collections_rebuild,
        tauri_commands::library_workspaces::library_workspace_list,
        tauri_commands::library_workspaces::library_workspace_create,
        tauri_commands::library_workspaces::library_workspace_from_source,
        tauri_commands::library_workspaces::library_workspace_update,
        tauri_commands::library_workspaces::library_workspace_delete,
        tauri_commands::library_workspaces::library_workspace_folders,
        tauri_commands::library_workspaces::library_workspace_collections,
        tauri_commands::library_workspaces::library_workspace_auto_import,
        tauri_commands::train_sources::library_train_include_set,
        tauri_commands::train_clear::library_train_clear,
        tauri_commands::train_clear::library_train_flags,
        tauri_commands::train_sources::library_train_sources,
        tauri_commands::train_sources::train_invitation,
        tauri_commands::library::library_smart_collection_save,
        tauri_commands::library::library_smart_collection_update,
        tauri_commands::library::library_smart_collection_run,
        tauri_commands::library::library_folder_tree,
        tauri_commands::library::library_collection_tree,
        tauri_commands::library::library_collection_cards,
        tauri_commands::library::library_capture_time_targets,
        tauri_commands::library::library_capture_time_apply,
        tauri_commands::library::library_import_paths,
        tauri_commands::import_browse::import_list_dir,
        tauri_commands::import_browse::import_dir_exists,
        tauri_commands::import_folder_ops::import_create_folder,
        tauri_commands::import_folder_ops::import_rename_folder,
        tauri_commands::library_import::library_import_scan,
        tauri_commands::library_import::library_import_scan_cancel,
        tauri_commands::import_door::library_import_inspect,
        tauri_commands::import_page::library_import_page,
        tauri_commands::library_import_duplicate_scan::library_import_duplicate_scan,
        tauri_commands::import_dates::library_import_dates,
        tauri_commands::import_door::library_import_developed,
        tauri_commands::library_import::library_import_start,
        tauri_commands::library_import::library_import_pause,
        tauri_commands::library_import::library_import_resume,
        tauri_commands::library_import::library_import_job_progress,
        tauri_commands::library_import::library_import_job_photos,
        tauri_commands::library_file_ops::library_asset_availability,
        tauri_commands::library_file_ops::library_set_variant_grading,
        tauri_commands::library_file_ops::library_volume_availability,
        tauri_commands::library_file_ops::library_volume_space,
        tauri_commands::library_file_ops::library_missing_scan_start,
        tauri_commands::library_file_ops::library_missing_scan_cancel,
        tauri_commands::library_file_ops::library_missing_scan_progress,
        tauri_commands::library_file_ops::library_missing_groups,
        tauri_commands::library_recent_ops::library_recent_operations,
        tauri_commands::library_recent_ops::library_operation_action,
        tauri_commands::library_trash::library_asset_disk_usage,
        tauri_commands::library_trash::library_delete_from_disk,
        tauri_commands::library_trash::library_trash_status,
        tauri_commands::library_trash::library_trash_restore,
        tauri_commands::library_trash::library_trash_purge,
        tauri_commands::library_file_ops::library_relocate_preview,
        tauri_commands::library_file_ops::library_relocate_apply,
        tauri_commands::library_missing_locate::library_missing_locate,
        tauri_commands::library_missing_locate::library_missing_locate_cancel,
        tauri_commands::library_fileops_apply::library_rename_photos,
        tauri_commands::library_fileops_plan::library_rename_scope,
        tauri_commands::library_missing_locate::library_relocate_apply_located,
        tauri_commands::library_missing_twins::library_missing_twins,
        tauri_commands::library_missing_twins::library_missing_twins_merge,
        tauri_commands::library_file_ops::library_remove_from_catalog,
        tauri_commands::library_fileops_plan::library_fileops_plan,
        tauri_commands::library_fileops_plan::library_fileops_plan_folder,
        tauri_commands::library_fileops_apply::library_rename_photos,
        tauri_commands::library_fileops_plan::library_rename_scope,
        tauri_commands::library_fileops_apply::library_fileops_move,
        tauri_commands::library_fileops_apply::library_rename_photo,
        tauri_commands::library_fileops_apply::library_rename_photos,
        tauri_commands::library_fileops_plan::library_rename_scope,
        tauri_commands::library_fileops_apply::library_fileops_move_folder,
        tauri_commands::library_fileops_apply::library_fileops_undo,
        tauri_commands::cull_assist::auto_cull_assist,
        tauri_commands::mood_style::mood_apply_style,
        tauri_commands::import_apply::plan_import_apply,
        tauri_commands::import_apply::plan_smart_apply,
        tauri_commands::import_apply::adjusted_photos,
        tauri_commands::import_apply::job_correction_suggestions,
        tauri_commands::import_apply::cancel_import_apply,
        tauri_commands::import_apply::commit_import_apply,
        tauri_commands::import_apply::undo_import_apply,
        tauri_commands::import_apply::record_style_prediction,
        tauri_commands::style_versions::restore_style_version,
        tauri_commands::style_learning::get_style_learning,
        tauri_commands::style_learning::reset_style_learning,
        tauri_commands::style_learning::set_style_auto_flags,
        tauri_commands::style_learning::lock_style,
        tauri_commands::library_dedup::library_dedup_groups,
        tauri_commands::library_dedup::library_dedup_merge_groups,
        tauri_commands::library_dedup::library_dedup_pause,
        tauri_commands::library_dedup::library_dedup_progress,
        tauri_commands::library_neardup::library_neardup_scan_start,
        tauri_commands::library_neardup::library_neardup_scan_pause,
        tauri_commands::library_neardup::library_neardup_progress,
        tauri_commands::library_neardup::library_neardup_groups,
        tauri_commands::library_neardup::library_neardup_merge,
        tauri_commands::governor::ui_activity_heartbeat,
        tauri_commands::governor::governor_status,
        tauri_commands::hot_folder::hot_folder_status,
        tauri_commands::hot_folder::hot_folder_start,
        tauri_commands::hot_folder::hot_folder_pause,
        tauri_commands::hot_folder::hot_folder_resume,
        tauri_commands::hot_folder::hot_folder_stop,
        tauri_commands::governor::job_policy_list,
        tauri_commands::governor::job_policy_set,
        tauri_commands::app_control::restart_app,
        tauri_commands::library_failure::library_store_failed,
        tauri_commands::library_failure::repair_library_and_restart,
        tauri_commands::security_blocks::security_blocks,
        tauri_commands::security_blocks::dismiss_security_block,
        tauri_commands::catalog_backup::catalog_backup_estimate,
        tauri_commands::catalog_maintenance::catalog_compact_estimate,
        tauri_commands::catalog_maintenance::catalog_compact,
        tauri_commands::catalog_backup::catalog_backup_create,
        tauri_commands::catalog_backup::catalog_backup_inspect,
        tauri_commands::catalog_backup::catalog_backup_restore,
        tauri_commands::catalog_folder::catalog_status,
        tauri_commands::catalog_folder::catalog_open,
        tauri_commands::catalog_folder::catalog_create,
        tauri_commands::catalog_folder::catalog_move,
        tauri_commands::catalog_folder::catalog_pending_workspace,
        tauri_commands::catalog_folder::catalog_pending_workspace_done,
        tauri_commands::profiling::pack::train_style_pack,
        tauri_commands::profiling::pack::get_training_snapshot,
        tauri_commands::profiling::cancel_xmp_profiling,
        tauri_commands::profiling::pause_xmp_profiling,
        tauri_commands::profiling::resume_xmp_profiling,
    ]
}
