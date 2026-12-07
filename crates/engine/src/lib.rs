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

//! RedLnx - Engine Library
//!
//! Core business logic: processing pipeline, adaptive model,
//! profiling, genre detection, and style tagging.

pub mod adaptive_model;
pub mod auto_crop;
pub mod auto_develop;
pub mod auto_white_archive;
pub mod auto_white_sequences;
pub mod batch_commit;
pub mod batch_plan;
pub mod batch_preview;
pub mod benchmark;
pub mod bridge;
pub mod burst;
pub mod burst_builder;
pub mod clip_vocab;
pub mod cull;
pub mod dedup_merge;
pub mod develop_record;
pub mod event_grouping;
pub mod face_light;
pub mod face_parts;
pub mod faces;
pub mod feature_io;
pub mod genre;
pub mod gpx;
pub mod hdr_merge;
pub mod job_corrections;
pub mod learned_correction;
pub mod lens_profile;
pub mod lr_seam;
pub mod manual_white_balance;
pub mod mask_asset;
mod mask_distance;
mod mask_edge_refine;
pub mod mask_geometry;
mod mask_matte;
mod mask_orientation;
pub mod mask_producer;
pub mod merge_preview;
pub mod mood;
pub mod pack_hash;
pub mod panorama_merge;
pub mod photo_features;
pub mod photo_threads;
pub mod pipeline;
pub mod predict_style;
pub mod profiling;
pub mod raster_store;
pub mod render_session;
pub mod set_match;
pub mod settings_paste;
pub mod stored_faces;
pub mod style_extract;
pub mod style_tags;

#[cfg(test)]
mod test_support;

pub use pipeline::ProcessingPipeline;
pub mod plugins;
