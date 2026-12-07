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

//! Colour parsing: HSL, split-toning / colour-grade, and calibration.

use super::doc::*;
use redlnx_common::{DevelopSettings, PointColorPayload, ProcessVersion};

pub(crate) fn apply_hsl_adjustments(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    apply_hsl_channel(content, "Red", &mut adjustments.hsl.red);
    apply_hsl_channel(content, "Orange", &mut adjustments.hsl.orange);
    apply_hsl_channel(content, "Yellow", &mut adjustments.hsl.yellow);
    apply_hsl_channel(content, "Green", &mut adjustments.hsl.green);
    apply_hsl_channel(content, "Aqua", &mut adjustments.hsl.aqua);
    apply_hsl_channel(content, "Blue", &mut adjustments.hsl.blue);
    apply_hsl_channel(content, "Purple", &mut adjustments.hsl.purple);
    apply_hsl_channel(content, "Magenta", &mut adjustments.hsl.magenta);
}

pub(crate) fn apply_hsl_channel(
    content: &XmpDoc<'_>,
    suffix: &str,
    channel: &mut redlnx_common::HSLChannel,
) {
    let hue_key = format!("crs:HueAdjustment{}", suffix);
    let sat_key = format!("crs:SaturationAdjustment{}", suffix);
    let lum_key = format!("crs:LuminanceAdjustment{}", suffix);

    if let Some(v) = extract_int_value(content, &hue_key) {
        channel.hue = v;
    }
    if let Some(v) = extract_int_value(content, &sat_key) {
        channel.saturation = v;
    }
    if let Some(v) = extract_int_value(content, &lum_key) {
        channel.luminance = v;
    }
}

pub(crate) fn apply_split_toning(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(v) = extract_int_value(content, "crs:SplitToningShadowHue") {
        adjustments.shadows_tint.hue = v;
    }
    if let Some(v) = extract_int_value(content, "crs:SplitToningShadowSaturation") {
        adjustments.shadows_tint.saturation = v;
    }
    if let Some(v) = extract_int_value(content, "crs:SplitToningHighlightHue") {
        adjustments.highlights_tint.hue = v;
    }
    if let Some(v) = extract_int_value(content, "crs:SplitToningHighlightSaturation") {
        adjustments.highlights_tint.saturation = v;
    }
    if let Some(v) = extract_int_value(content, "crs:SplitToningBalance") {
        adjustments.split_toning_balance = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeShadowLum") {
        adjustments.shadows_tint.luminance = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeHighlightLum") {
        adjustments.highlights_tint.luminance = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeMidtoneHue") {
        adjustments.midtones_tint.hue = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeMidtoneSat") {
        adjustments.midtones_tint.saturation = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeMidtoneLum") {
        adjustments.midtones_tint.luminance = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeGlobalHue") {
        adjustments.global_tint.hue = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeGlobalSat") {
        adjustments.global_tint.saturation = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ColorGradeGlobalLum") {
        adjustments.global_tint.luminance = v;
    }
    match extract_int_value(content, "crs:ColorGradeBlending") {
        Some(v) => adjustments.color_grading_blending = v,
        // A develop from before Color Grading has no Blending: its split
        // toning opens at Blending 100. Without toning the value moves no
        // pixel, so an untoned develop keeps the default.
        None if adjustments.shadows_tint.saturation > 0
            || adjustments.highlights_tint.saturation > 0 =>
        {
            adjustments.color_grading_blending = 100;
        }
        None => {}
    }
}

pub(crate) fn apply_point_colors(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    adjustments.native_point_colors =
        extract_xml_sequence_values(content, "redlnx:GlobalNativePointColors")
            .into_iter()
            .filter_map(|value| serde_json::from_str(&unescape_xml_attr(&value)).ok())
            .collect();
    let entries = extract_xml_sequence_values(content, "crs:PointColors");
    if entries.is_empty() {
        return;
    }

    let variances = extract_xml_sequence_values(content, "crs:ColorVariance")
        .into_iter()
        .filter_map(|value| value.parse::<f32>().ok())
        .collect::<Vec<_>>();

    adjustments.point_colors = Some(PointColorPayload {
        entries,
        variances,
        translated: extract_bool_value(content, POINT_COLORS_TRANSLATED).unwrap_or(false),
    });
}

/// Marks `crs:` Point Colors RedLnx has already turned into its own samples.
pub(crate) const POINT_COLORS_TRANSLATED: &str = "redlnx:PointColorsTranslated";

pub(crate) fn apply_calibration(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(v) = extract_float_value(content, "crs:ShadowTint") {
        adjustments.calibration.shadows.tint = v;
    }

    if let Some(v) = extract_float_value(content, "crs:RedHue") {
        adjustments.calibration.red_hue = v;
        adjustments.calibration.primaries.red_hue = v;
    }
    if let Some(v) = extract_float_value(content, "crs:RedSaturation") {
        adjustments.calibration.red_saturation = v;
        adjustments.calibration.primaries.red_saturation = v;
    }
    if let Some(v) = extract_float_value(content, "crs:GreenHue") {
        adjustments.calibration.green_hue = v;
        adjustments.calibration.primaries.green_hue = v;
    }
    if let Some(v) = extract_float_value(content, "crs:GreenSaturation") {
        adjustments.calibration.green_saturation = v;
        adjustments.calibration.primaries.green_saturation = v;
    }
    if let Some(v) = extract_float_value(content, "crs:BlueHue") {
        adjustments.calibration.blue_hue = v;
        adjustments.calibration.primaries.blue_hue = v;
    }
    if let Some(v) = extract_float_value(content, "crs:BlueSaturation") {
        adjustments.calibration.blue_saturation = v;
        adjustments.calibration.primaries.blue_saturation = v;
    }

    if let Some(process) = extract_string_value(content, "crs:ProcessVersion") {
        adjustments.calibration.process_version = parse_process_version(&process);
    }
}

/// `crs:ProcessVersion` holds the engine number: `5.7` is PV2010, `6.7`
/// PV2012, `10.0` the 2017 Version 4. Named forms stay accepted.
pub(crate) fn parse_process_version(value: &str) -> ProcessVersion {
    let normalized = value.trim().to_lowercase();
    match normalized
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
    {
        Some(5) => return ProcessVersion::V2010,
        Some(6) => return ProcessVersion::V2012,
        Some(10) => return ProcessVersion::V2017,
        _ => {}
    }
    if normalized.contains("2010") {
        ProcessVersion::V2010
    } else if normalized.contains("2012") {
        ProcessVersion::V2012
    } else if normalized.contains("2017") {
        ProcessVersion::V2017
    } else if normalized.starts_with('7') {
        ProcessVersion::V7
    } else {
        ProcessVersion::V6
    }
}
