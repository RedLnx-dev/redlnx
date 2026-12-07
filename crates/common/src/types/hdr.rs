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

//! HDR editing types: tone mapping and HDR strength controls.

use serde::{Deserialize, Serialize};

/// HDR editing settings for tone mapping and dynamic range control.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HDREditing {
    /// Enable HDR editing mode.
    pub enabled: bool,
    /// Tone mapping algorithm to use.
    pub tone_mapping_mode: ToneMappingMode,
    /// HDR strength settings.
    pub strength: HDRStrength,
    /// Exposure fusion amount (0-100).
    pub exposure_fusion: f32,
    /// Dynamic range compression (0-100).
    pub dynamic_range: f32,
    /// Highlight recovery amount (0-100).
    pub highlight_recovery: f32,
    /// Shadow recovery amount (0-100).
    pub shadow_recovery: f32,
    /// Ghost removal strength for HDR merges (0-100).
    pub deghost: f32,
    /// Align images before merging.
    pub align_images: bool,
    /// Auto-exposure bracketing settings.
    pub bracketing: BracketingSettings,
}

impl Default for HDREditing {
    fn default() -> Self {
        Self {
            enabled: false,
            tone_mapping_mode: ToneMappingMode::Natural,
            strength: HDRStrength::default(),
            exposure_fusion: 50.0,
            dynamic_range: 50.0,
            highlight_recovery: 50.0,
            shadow_recovery: 50.0,
            deghost: 50.0,
            align_images: true,
            bracketing: BracketingSettings::default(),
        }
    }
}

/// Tone mapping mode/algorithm selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ToneMappingMode {
    /// Natural tone mapping (preserves local contrast).
    #[default]
    Natural,
    /// Photorealistic tone mapping.
    Photorealistic,
    /// Artistic/exaggerated tone mapping.
    Artistic,
    /// Reinhard global tone mapping.
    Reinhard,
    /// Reinhard local tone mapping.
    ReinhardLocal,
    /// Durand tone mapping (bilateral filter).
    Durand,
    /// Fattal tone mapping.
    Fattal,
    /// Mantiuk tone mapping.
    Mantiuk,
    /// Drago tone mapping.
    Drago,
    /// Exposure fusion (no tone mapping).
    ExposureFusion,
    /// AI-powered tone mapping.
    AIEnhanced,
    /// Custom curve-based tone mapping.
    Custom,
}

/// HDR strength and compression settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HDRStrength {
    /// Overall HDR strength (0-100).
    pub amount: f32,
    /// Detail enhancement (0-100).
    pub detail: f32,
    /// Smoothness of tone mapping (0-100).
    pub smoothness: f32,
    /// Gamma correction for tone mapping (0.5-2.0).
    pub gamma: f32,
    /// Saturation preservation/enhancement (-50 to +50).
    pub saturation: f32,
    /// Contrast adjustment (-50 to +50).
    pub contrast: f32,
    /// Micro-contrast enhancement (0-100).
    pub micro_contrast: f32,
}

impl Default for HDRStrength {
    fn default() -> Self {
        Self {
            amount: 50.0,
            detail: 50.0,
            smoothness: 50.0,
            gamma: 1.0,
            saturation: 0.0,
            contrast: 0.0,
            micro_contrast: 50.0,
        }
    }
}

/// Auto-exposure bracketing settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BracketingSettings {
    /// Number of exposures to capture.
    pub num_exposures: u8,
    /// EV spacing between exposures (e.g., 1.0, 2.0).
    pub ev_spacing: f32,
    /// Start EV from base exposure (-3 to +3).
    pub start_ev: f32,
    /// Order of exposures (0/-1/+1 vs -1/0/+1).
    pub sequence: BracketingSequence,
}

impl Default for BracketingSettings {
    fn default() -> Self {
        Self {
            num_exposures: 3,
            ev_spacing: 2.0,
            start_ev: -2.0,
            sequence: BracketingSequence::Standard,
        }
    }
}

/// Bracketing sequence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BracketingSequence {
    /// 0, -1, +1 (metered first).
    MeteredFirst,
    /// Standard -1, 0, +1.
    #[default]
    Standard,
    /// All negatives first.
    NegativeFirst,
    /// All positives first.
    PositiveFirst,
}
