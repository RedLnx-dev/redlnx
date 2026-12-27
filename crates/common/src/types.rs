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

//! Common types used throughout the RedLnx system.
//!
//! This module is organized into submodules by category:
//! - adjustments: `DevelopSettings` and basic types
//! - tone_curve: Parametric and RGB point curves
//! - lens: Lens corrections (CA, defringe, distortion)
//! - calibration: Camera calibration panel
//! - sharpening: Output sharpening settings
//! - hdr: HDR editing and tone mapping
//! - masking: Comprehensive masking system
//! - effects: Grain, vignette, split toning
//! - transform: Crop, rotation, perspective
//! - profiles: Camera profiles and film simulations
//! - metadata: Image features and EXIF data

pub mod adjustments;
pub mod alter_ego;
pub mod applied_by;
pub mod auto_stamp;
pub mod calibration;
pub mod colorist;
pub mod colour_mode;
pub mod crs_point_color;
pub mod dcp;
pub mod decision_plan;
pub mod develop_record;
pub mod effects;
pub mod fidelity;
pub mod film_negative;
pub mod hdr;
pub mod hsl_perceptual;
pub mod lens;
pub mod masking;
pub mod metadata;
pub mod mood;
pub mod native_point_color;
pub mod prediction;
pub mod profile_bridge;
pub mod profiles;
pub mod sharpening;
pub mod source_grade;
pub mod styles;
pub mod tonal_zones;
pub mod tone_curve;
pub mod transform;

pub use adjustments::*;
pub use alter_ego::*;
pub use applied_by::*;
pub use auto_stamp::*;
pub use calibration::*;
pub use colorist::*;
pub use colour_mode::*;
pub use crs_point_color::*;
pub use dcp::*;
pub use decision_plan::*;
pub use develop_record::*;
pub use effects::*;
pub use fidelity::*;
pub use film_negative::*;
pub use hdr::*;
pub use hsl_perceptual::*;
pub use lens::*;
pub use masking::*;
pub use metadata::*;
pub use mood::*;
pub use native_point_color::*;
pub use prediction::*;
pub use profile_bridge::*;
pub use profiles::*;
pub use sharpening::*;
pub use source_grade::*;
pub use styles::*;
pub use tonal_zones::*;
pub use tone_curve::*;
pub use transform::*;

// `ClarityMode` is declared in both `adjustments` (clarity routing:
// UnsharpBands/LocalLaplacian) and `effects` (the `ClaritySettings` mode). The
// crate-level name is the `adjustments` one; this explicit re-export shadows
// the two globs (`ambiguous_glob_reexports`). The `effects` enum stays
// reachable through its module path.
pub use adjustments::ClarityMode;

pub use crate::errors::{PhotoStyleError, Result};
