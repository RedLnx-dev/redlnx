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

//! RedLnx - Core Library
//!
//! Handles RAW image decoding, EXIF extraction, and file utilities.

pub mod cache_identity;
pub mod content_identity;
mod cr3_preview;
mod exif_head;
pub mod exif_native;
pub mod exif_normalizer;
pub mod files;
pub mod image_dimensions;
pub mod photo_files;
pub mod preview_decoders;
pub mod preview_jpeg;
pub mod preview_store;
pub mod previews;
pub mod raw_processor;
pub mod tiff_ifd0;

#[cfg(test)]
mod test_support;

pub use files::{find_raw_files, pair_raw_with_xmp};
pub use raw_processor::linear_dng;
pub use raw_processor::raw_cfa;
pub use raw_processor::{
    BayerCfaPattern, BayerModelSource, BayerSourceProvenance, CaptureWhite, DngFixVignetteRadial,
    DngGainMap, DngOpcode, DngOpcodeKind, DngOpcodeLists, DngOpcodeStage, DngWarpRectilinear,
    ExifExtractionDiagnostics, ExifExtractionSource, FeaturePreviewSource, FeatureSourceBundle,
    FeatureSourceDiagnostics, FeatureSourceStats, FeatureWbSource, RawDecodeOptions,
    RawLinearFrame, RawProcessor, apply_exif_orientation, compute_inscribed_crop_bounds,
    dng_temperature, feature_source_stats_snapshot, load_dcp_cam_to_xyz, read_raf_film_simulation,
};
