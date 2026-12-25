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

//! Shared desktop services, state helpers, and runtime setup.

// App-level modules shared between the Tauri binary (`main.rs`) and the
// headless diagnostic bins of `redlnx-diag`, which consume them as an ordinary
// dependency. UI-agnostic: no tauri imports in here except where a module is
// explicitly an adapter.
pub mod app_paths;
pub mod auto_crop;
pub mod camera_looks;
pub mod capture_time_backfill;
pub mod catalog_dir;
pub mod collateral;
pub mod collateral_jobs;
pub mod command_support;
pub mod cull_frame;
pub mod denoise_precompute;
pub mod engine_compile;
pub mod export_budget;
pub mod export_run;
pub mod face_grouping;
pub mod governor;
pub mod gpx_geotag;
pub mod import_grading;
pub mod iptc_authoring;
pub mod job_runner;
pub mod keyword_authoring;
pub mod library_faces;
pub mod library_fingerprint;
pub mod library_ingest;
pub mod library_previews;
pub mod library_semantic;
pub mod logging;
pub mod mask_selection;
pub mod mask_source;
pub mod nr_worker_client;
pub mod photo_merge;
pub mod place_search;
pub mod plugins;
pub mod print_sheet;
pub mod privacy;
pub mod profiling_core;
pub mod runtime_capability;
mod runtime_defaults;
pub mod runtime_download;
pub mod runtime_install;
pub mod runtime_setup;
pub mod settings_clipboard;
pub mod stored_faces;
pub mod system_memory;
pub mod types;
pub mod user_profile;
pub mod volume_kind;
pub mod winml_plugin;

pub use redlnx_engine::adaptive_model;
pub use redlnx_engine::genre;
pub use redlnx_engine::pipeline;
pub use redlnx_engine::pipeline::ProcessingPipeline;
pub use redlnx_engine::profiling;
pub use redlnx_engine::style_tags;

pub use redlnx_interop::lrcat;

pub use redlnx_common::PipelineConfig;
