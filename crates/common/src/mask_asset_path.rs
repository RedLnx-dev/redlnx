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

//! File name of a click selection's weight raster inside a collateral mask
//! directory.
//!
//! The name IS the content address, so the writer and every reader have to
//! spell it the same way. It sits here rather than beside either of them
//! because the writer (`redlnx-engine`) and the collateral resolver
//! (`redlnx-catalog`) do not see each other's crate.

use std::path::{Path, PathBuf};

pub const MASK_ASSET_EXT: &str = "png";

/// The PNG form is the legacy, quantized click-selection asset. Semantic
/// rasters are produced on the 16-bit grid and saved as 16-bit PNG, a
/// fraction of their f32 size; one off that grid keeps its f32 bits, so a
/// saved raster always reopens exactly as the preview used it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MaskAssetEncoding {
    #[default]
    #[serde(rename = "png8")]
    Png8,
    #[serde(rename = "f32le")]
    F32Le,
    #[serde(rename = "png16")]
    Png16,
}

impl MaskAssetEncoding {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png8 => MASK_ASSET_EXT,
            Self::F32Le => "f32",
            Self::Png16 => "16.png",
        }
    }
}

pub fn valid_mask_asset_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn mask_asset_path_for(dir: &Path, key: &str, encoding: MaskAssetEncoding) -> PathBuf {
    dir.join(format!("{key}.{}", encoding.extension()))
}

/// Where the asset for `key` lives inside a collateral mask directory.
pub fn mask_asset_path(dir: &Path, key: &str) -> PathBuf {
    mask_asset_path_for(dir, key, MaskAssetEncoding::Png8)
}
