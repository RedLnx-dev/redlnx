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

//! Output sharpening for export, per medium (screen, print).

use serde::{Deserialize, Serialize};

/// Output sharpening settings for export.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OutputSharpening {
    /// Enable output sharpening.
    pub enabled: bool,
    /// Target output medium.
    pub target: SharpeningTarget,
    /// Sharpening amount (0-100, where 0 is off).
    pub amount: SharpeningAmount,
    /// Output resolution in PPI (pixels per inch).
    pub output_ppi: f32,
    /// Viewing distance in inches (affects sharpening radius).
    pub viewing_distance: f32,
    /// Additional fine detail emphasis (0-100).
    pub detail_boost: f32,
    /// Edge masking threshold (0-100).
    pub edge_masking: f32,
}

impl Default for OutputSharpening {
    // `amount: Off`: sidecars rarely serialize this sub-panel, so the parser
    // returns these defaults and any other default would add an unasked
    // sharpening pass (halos). An explicit Medium stays distinguishable.
    fn default() -> Self {
        Self {
            enabled: true,
            target: SharpeningTarget::Screen,
            amount: SharpeningAmount::Off,
            output_ppi: 300.0,
            viewing_distance: 12.0,
            detail_boost: 0.0,
            edge_masking: 0.0,
        }
    }
}

/// Target output medium for sharpening optimization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SharpeningTarget {
    /// Optimized for screen/display viewing.
    #[default]
    Screen,
    /// Optimized for matte paper printing.
    Matte,
    /// Optimized for glossy paper printing.
    Glossy,
    /// Optimized for high-gloss metallic paper.
    HighGloss,
    /// Optimized for canvas printing.
    Canvas,
    /// Optimized for newsprint.
    Newsprint,
}

/// Sharpening amount/preset level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SharpeningAmount {
    /// No sharpening applied.
    Off,
    /// Low sharpening (subtle).
    Low,
    /// Standard sharpening amount.
    #[default]
    Standard,
    /// Medium sharpening.
    Medium,
    /// High sharpening.
    High,
    /// Maximum sharpening.
    Maximum,
    /// Custom amount (use numeric value).
    Custom(u8),
}

impl SharpeningAmount {
    /// Convert the sharpening amount to a numeric value (0-150).
    pub fn to_value(&self) -> u8 {
        match self {
            SharpeningAmount::Off => 0,
            SharpeningAmount::Low => 25,
            SharpeningAmount::Standard => 50,
            SharpeningAmount::Medium => 75,
            SharpeningAmount::High => 100,
            SharpeningAmount::Maximum => 150,
            SharpeningAmount::Custom(val) => *val,
        }
    }

    /// Create a sharpening amount from a numeric value.
    pub fn from_value(value: u8) -> Self {
        match value {
            0 => SharpeningAmount::Off,
            1..=37 => SharpeningAmount::Low,
            38..=62 => SharpeningAmount::Standard,
            63..=87 => SharpeningAmount::Medium,
            88..=125 => SharpeningAmount::High,
            126..=255 => SharpeningAmount::High,
        }
    }
}

/// Sharpening radius settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SharpeningRadius {
    /// Base radius in pixels (0.5-3.0).
    pub base_radius: f32,
    /// Radius for fine details (0.3-2.0).
    pub fine_radius: f32,
    /// Radius for coarse details (1.0-5.0).
    pub coarse_radius: f32,
    /// Adaptive radius scaling based on image content.
    pub adaptive: bool,
}

impl Default for SharpeningRadius {
    fn default() -> Self {
        Self {
            base_radius: 1.0,
            fine_radius: 0.5,
            coarse_radius: 2.0,
            adaptive: true,
        }
    }
}

/// Print-specific sharpening parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrintSharpeningParams {
    /// Paper absorption factor (affects bleed).
    pub paper_absorption: f32,
    /// Ink spread compensation (0-100).
    pub ink_spread: f32,
    /// Dither pattern consideration.
    pub dither_aware: bool,
    /// Half-tone screen frequency in LPI.
    pub halftone_lpi: f32,
}

impl Default for PrintSharpeningParams {
    fn default() -> Self {
        Self {
            paper_absorption: 50.0,
            ink_spread: 25.0,
            dither_aware: true,
            halftone_lpi: 150.0,
        }
    }
}
