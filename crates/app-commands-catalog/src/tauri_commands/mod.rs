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

pub(crate) use redlnx_app::command_support::log_command_error;

pub mod app_control;
pub mod catalog_backup;
pub mod catalog_folder;
pub mod catalog_maintenance;
pub mod cull_assist;
mod folder_access;
pub mod governor;
pub mod gpx_geotag;
pub mod hot_folder;
pub mod import_apply;
pub mod import_browse;
pub mod import_dates;
pub mod import_door;
pub mod import_folder_ops;
mod import_manifest;
pub mod import_page;
mod import_transfer;
pub mod import_work;
pub(crate) mod ingest_probe;
pub mod library;
pub mod library_catalog_import;
pub mod library_collections;
pub mod library_dedup;
pub mod library_faces;
pub mod library_failure;
pub mod library_file_ops;
pub mod library_fileops_apply;
pub mod library_fileops_plan;
mod library_fileops_progress;
pub mod library_fingerprint;
pub mod library_import;
pub mod library_import_duplicate_scan;
pub mod library_ingest;
pub mod library_iptc;
pub mod library_keywords;
pub mod library_map;
mod library_map_scope;
pub mod library_missing_locate;
pub mod library_missing_twins;
pub mod library_mutations;
pub mod library_neardup;
pub mod library_people;
pub mod library_previews;
pub mod library_recent_ops;
pub mod library_semantic;
pub mod library_trash;
pub mod library_workspaces;
pub mod mood_style;
pub mod photo_merge;
pub mod processing;
pub mod profiling;
pub mod security_blocks;
pub mod style_learning;
pub mod style_versions;
pub mod train_clear;
pub mod train_sources;
pub mod warmup;
pub mod workspace_auto_import;

pub(crate) use redlnx_app::command_support::{job_control, library_timing};
pub(crate) use redlnx_app_commands_develop::tauri_commands::{auto_crop, settings_paste};
