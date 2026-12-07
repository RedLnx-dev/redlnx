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

//! Detail panel parsing: sharpening and noise reduction.

use super::doc::*;
use redlnx_common::DevelopSettings;

/// Apply Detail-panel attributes (sharpening + luminance/colour noise reduction).
pub(crate) fn apply_detail_adjustments(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(val) = extract_int_value(content, "crs:Sharpness") {
        adjustments.sharpening.amount = val;
    }
    if let Some(val) = extract_float_value(content, "crs:SharpenRadius") {
        adjustments.sharpening.radius = val;
    }
    if let Some(val) = extract_int_value(content, "crs:SharpenDetail") {
        adjustments.sharpening.detail = val;
    }
    if let Some(val) = extract_int_value(content, "crs:SharpenEdgeMasking") {
        adjustments.sharpening.masking = val;
    }
    if let Some(val) = extract_int_value(content, "crs:LuminanceSmoothing") {
        adjustments.noise_reduction.luminance = val;
    }
    if let Some(val) = extract_int_value(content, "crs:LuminanceNoiseReductionDetail") {
        adjustments.noise_reduction.luminance_detail = val;
    }
    if let Some(val) = extract_int_value(content, "crs:LuminanceNoiseReductionContrast") {
        adjustments.noise_reduction.luminance_contrast = val;
    }
    if let Some(val) = extract_int_value(content, "crs:LuminanceNoiseReductionSmoothness") {
        adjustments.noise_reduction.smoothness = val;
    }
    let color_amount = extract_int_value(content, "crs:ColorNoiseReduction");
    let color_detail = extract_int_value(content, "crs:ColorNoiseReductionDetail");
    let color_smoothness = extract_int_value(content, "crs:ColorNoiseReductionSmoothness");
    if let Some(val) = color_amount {
        adjustments.color_noise_reduction.amount = val;
        // Writers omit companion attributes when they sit at their defaults;
        // once Amount is present, omission means 50 rather than disabled 0.
        if color_detail.is_none() {
            adjustments.color_noise_reduction.detail = 50;
        }
        if color_smoothness.is_none() {
            adjustments.color_noise_reduction.smoothness = 50;
        }
    }
    if let Some(val) = color_detail {
        adjustments.color_noise_reduction.detail = val;
    }
    if let Some(val) = color_smoothness {
        adjustments.color_noise_reduction.smoothness = val;
    }
}
