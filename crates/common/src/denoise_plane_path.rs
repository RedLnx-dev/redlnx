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

//! File name of a photo's AI-denoised plane inside a collateral denoise
//! directory.
//!
//! One plane per photo, named after the photo — not content-addressed like the
//! mask rasters. Two photos never share a denoised plane, so addressing by
//! content would only buy a second generation on disk every time the key moves;
//! naming by photo makes regeneration an overwrite.
//!
//! It sits here rather than beside either side because the producer
//! (`redlnx-render`) and the collateral resolver (`redlnx-catalog`) do not see
//! each other's crate.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const DENOISE_PLANE_EXT: &str = "rnrp";

/// Where the denoised plane of the photo named `photo_file_name` lives inside a
/// collateral denoise directory. The photo's FULL name, extension included, so
/// `DSC_001.NEF` and `DSC_001.JPG` in one folder cannot collide.
pub fn denoise_plane_path(dir: &Path, photo_file_name: &OsStr) -> PathBuf {
    let mut name = photo_file_name.to_os_string();
    name.push(".");
    name.push(DENOISE_PLANE_EXT);
    dir.join(name)
}
