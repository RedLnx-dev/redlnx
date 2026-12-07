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

use redlnx_common::{DevelopSettings, StyleAdjustmentPreview};

pub fn build_adjustment_preview(sample_adjustments: &DevelopSettings) -> StyleAdjustmentPreview {
    StyleAdjustmentPreview {
        exposure: sample_adjustments.exposure,
        contrast: sample_adjustments.contrast,
        highlights: sample_adjustments.highlights,
        shadows: sample_adjustments.shadows,
        whites: sample_adjustments.whites,
        blacks: sample_adjustments.blacks,
        texture: sample_adjustments.texture,
        clarity: sample_adjustments.clarity,
        dehaze: sample_adjustments.dehaze,
        vibrance: sample_adjustments.vibrance,
        saturation: sample_adjustments.saturation,
        temperature: sample_adjustments.temperature,
        tint: sample_adjustments.tint,
        sharpness: sample_adjustments.sharpening.amount,
        luminance_noise_reduction: sample_adjustments.noise_reduction.luminance,
        color_noise_reduction: sample_adjustments.color_noise_reduction.amount,
    }
}

#[allow(clippy::ptr_arg)] // signature kept (&Vec) intentionally
pub fn median_u32(values: &mut Vec<u32>) -> Option<u32> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

#[allow(clippy::ptr_arg)] // signature kept (&Vec) intentionally
pub fn median_f32(values: &mut Vec<f32>) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = values[values.len() / 2];
    Some((median * 10.0).round() / 10.0)
}

pub fn round1(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

pub fn format_shutter_speed(seconds: Option<f32>) -> String {
    let Some(seconds) = seconds.filter(|value| *value > 0.0) else {
        return "n/a".to_string();
    };
    if seconds >= 1.0 {
        format!("{:.1}s", seconds)
    } else {
        format!("1/{:.0}s", (1.0 / seconds).round())
    }
}
