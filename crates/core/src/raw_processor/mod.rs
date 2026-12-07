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

//! RAW image processor for extracting features and metadata. The submodules'
//! crate-public surface is re-exported through the globs below.

mod analysis_a;
mod analysis_b;
mod bayer_model_source;
mod canon_htp;
mod dcp;
mod dcp_profile;
mod dng_color;
mod dng_opcode;
mod dng_opcode_apply;
pub mod dng_temperature;
mod embedded_lens;
mod face_light;
mod feature_source;
mod frame;
pub mod linear_dng;
mod maker_quirks;
pub mod nonraw;
mod processor;
mod raf_exposure_bias;
mod raf_film_simulation;
pub mod raw_cfa;
mod wb_color;
mod wb_math;
mod white_level;

pub use analysis_a::*;
pub use bayer_model_source::{
    BayerCfaPattern, BayerModelSource, BayerSourceProvenance, RawDecodeOptions,
};
pub use dcp::{DcpIdentity, load_dcp_cam_to_xyz, read_dcp_camera_name, read_dcp_identity};
pub use dcp_profile::{DcpProfile, load_dcp_profile, parse_dcp_profile};
pub use dng_color::CaptureWhite;
pub use dng_opcode::{
    DngFixVignetteRadial, DngGainMap, DngOpcode, DngOpcodeKind, DngOpcodeLists, DngOpcodeStage,
    DngWarpRectilinear,
};
pub use embedded_lens::{
    CameraPreviewDistortion, read_camera_preview_distortion, read_embedded_lens,
};
pub use face_light::{SKIN_BOX_SHARE, measure_face_light};
pub use feature_source::*;
// analysis_b / wb_color export only pub(crate) items, so a `pub use` glob
// re-exports nothing at `pub` visibility (rustc unused_imports). Match the
// real item visibility: the crate-internal re-export surface is preserved.
pub(crate) use analysis_b::*;
pub use frame::*;
pub use processor::*;
pub use raf_film_simulation::read_raf_film_simulation;
pub(crate) use wb_color::*;

#[cfg(test)]
mod tests;
