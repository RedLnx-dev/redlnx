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

//! Shared contract for the subject/matting model family. Every BiRefNet
//! flavor (general/lite subject, portrait/fine matting refinement) turns an
//! RGB8 preview into a soft foreground weight map the same way, so the
//! mask-producer callers (`redlnx-engine::mask_producer::produce_subject_background`)
//! stay generic over the loaded model.

use crate::birefnet::{
    BirefnetSegmenter, ForegroundMap, INPUT_SIZE, PreparedBirefnetInput, prepare_birefnet_input,
};
use crate::matting::MattingSegmenter;
use crate::modnet::ModnetMattingSegmenter;
use crate::rvm::RvmMattingSegmenter;
use redlnx_common::Result;

pub trait ForegroundSegmenter {
    fn predict_prepared(&self, prepared: &PreparedBirefnetInput) -> Result<ForegroundMap>;
    fn predict_foreground(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        let prepared = prepare_birefnet_input(rgb, width, height)?;
        self.predict_prepared(&prepared)
    }
    /// The square side its graph takes; a prepared input fits it only at this
    /// side.
    fn input_size(&self) -> usize {
        INPUT_SIZE
    }
    /// The provider this session initialized on ("CUDA" / "CPU" /
    /// ...); callers surface it so a CPU fallback is never silent.
    fn execution_provider(&self) -> String;
}

impl ForegroundSegmenter for BirefnetSegmenter {
    fn predict_prepared(&self, prepared: &PreparedBirefnetInput) -> Result<ForegroundMap> {
        BirefnetSegmenter::predict_prepared(self, prepared)
    }

    /// At the side the loaded graph declares, not the shared 1024 default.
    fn predict_foreground(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        BirefnetSegmenter::predict_foreground(self, rgb, width, height)
    }

    fn input_size(&self) -> usize {
        BirefnetSegmenter::input_size(self)
    }

    fn execution_provider(&self) -> String {
        BirefnetSegmenter::execution_provider(self)
    }
}

impl ForegroundSegmenter for MattingSegmenter {
    fn predict_prepared(&self, prepared: &PreparedBirefnetInput) -> Result<ForegroundMap> {
        MattingSegmenter::predict_prepared(self, prepared)
    }

    fn execution_provider(&self) -> String {
        MattingSegmenter::execution_provider(self)
    }
}

/// LIGHT matting family (RVM, MODNet). Unlike [`ForegroundSegmenter`] there
/// is no shared prepared input: each model owns its preprocessing geometry,
/// so the contract is raw RGB8 in, a soft alpha out at the model's inference
/// resolution.
pub trait LightMattingSegmenter {
    fn predict_alpha(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap>;
    /// The provider this session initialized on ("CUDA" / "CPU" /
    /// ...); callers surface it so a CPU fallback is never silent.
    fn execution_provider(&self) -> String;
}

impl LightMattingSegmenter for RvmMattingSegmenter {
    fn predict_alpha(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        RvmMattingSegmenter::predict_alpha(self, rgb, width, height)
    }

    fn execution_provider(&self) -> String {
        RvmMattingSegmenter::execution_provider(self)
    }
}

impl LightMattingSegmenter for ModnetMattingSegmenter {
    fn predict_alpha(&self, rgb: &[u8], width: u32, height: u32) -> Result<ForegroundMap> {
        ModnetMattingSegmenter::predict_alpha(self, rgb, width, height)
    }

    fn execution_provider(&self) -> String {
        ModnetMattingSegmenter::execution_provider(self)
    }
}
