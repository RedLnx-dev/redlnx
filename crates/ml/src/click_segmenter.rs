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

//! The click-select model the producer runs: ZIM when installed, else the
//! EfficientSAM the System Check offers where ZIM-B does not fit.

use crate::efficient_sam::{ClickSelectionMap, EfficientSamSegmenter, SamPrompt};
use crate::zim::ZimSegmenter;
use redlnx_common::Result;
use std::path::Path;

/// Content key of the encoded image: a click on the same preview base reuses
/// its embedding, any other base re-encodes.
pub(crate) fn image_key(rgb: &[u8], width: u32, height: u32) -> u64 {
    let mut hash = (u64::from(width) << 32) ^ u64::from(height) ^ 0x9e37_79b9_7f4a_7c15;
    let (chunks, remainder) = rgb.as_chunks::<8>();
    for chunk in chunks {
        let value = u64::from_le_bytes(*chunk);
        hash = (hash.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    for byte in remainder {
        hash = (hash.rotate_left(5) ^ u64::from(*byte)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    hash
}

/// The resolver decides which one, never the hardware.
pub enum ClickSegmenter {
    Zim(Box<ZimSegmenter>),
    EfficientSam(Box<EfficientSamSegmenter>),
}

impl ClickSegmenter {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Zim(_) => "ZIM-B",
            Self::EfficientSam(_) => "EfficientSAM",
        }
    }

    pub fn model_path(&self) -> &Path {
        match self {
            Self::Zim(model) => model.model_path(),
            Self::EfficientSam(model) => model.model_path(),
        }
    }

    pub fn execution_provider(&self) -> String {
        match self {
            Self::Zim(model) => model.execution_provider(),
            Self::EfficientSam(model) => model.execution_provider(),
        }
    }

    pub fn select(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
    ) -> Result<ClickSelectionMap> {
        match self {
            Self::Zim(model) => model.select(rgb, width, height, prompt),
            Self::EfficientSam(model) => model.select(rgb, width, height, prompt),
        }
    }

    /// The selection without ZIM's edge tiles; EfficientSAM has one pass.
    pub fn select_coarse(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        prompt: &SamPrompt,
    ) -> Result<ClickSelectionMap> {
        match self {
            Self::Zim(model) => model.select_coarse(rgb, width, height, prompt),
            Self::EfficientSam(model) => model.select(rgb, width, height, prompt),
        }
    }
}
