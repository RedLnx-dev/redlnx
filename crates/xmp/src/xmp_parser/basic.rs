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

//! Basic tone/presence parsing and tone-curve settings.

use super::doc::*;
use redlnx_common::DevelopSettings;

pub(crate) fn apply_tone_curve_settings(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(red) = extract_tone_curve_for_tag(content, "ToneCurvePV2012Red") {
        adjustments.tone_curve_settings.rgb_curves.red = normalize_curve_points(&red);
        adjustments.tone_curve_settings.rgb_curves.link_channels = false;
    }
    if let Some(green) = extract_tone_curve_for_tag(content, "ToneCurvePV2012Green") {
        adjustments.tone_curve_settings.rgb_curves.green = normalize_curve_points(&green);
        adjustments.tone_curve_settings.rgb_curves.link_channels = false;
    }
    if let Some(blue) = extract_tone_curve_for_tag(content, "ToneCurvePV2012Blue") {
        adjustments.tone_curve_settings.rgb_curves.blue = normalize_curve_points(&blue);
        adjustments.tone_curve_settings.rgb_curves.link_channels = false;
    }

    if !adjustments.tone_curve.is_empty() {
        adjustments.tone_curve_settings.point_curve.points =
            normalize_curve_points(&adjustments.tone_curve);
        adjustments.tone_curve_settings.use_point_curve = true;
    }

    if let Some(v) = extract_float_value(content, "crs:ParametricShadows") {
        adjustments.tone_curve_settings.parametric.shadows = v;
    }
    if let Some(v) = extract_float_value(content, "crs:ParametricDarks") {
        adjustments.tone_curve_settings.parametric.darks = v;
    }
    if let Some(v) = extract_float_value(content, "crs:ParametricLights") {
        adjustments.tone_curve_settings.parametric.lights = v;
    }
    if let Some(v) = extract_float_value(content, "crs:ParametricHighlights") {
        adjustments.tone_curve_settings.parametric.highlights = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ParametricShadowSplit") {
        adjustments.tone_curve_settings.parametric.shadow_split = v.clamp(0, 100) as u8;
    }
    if let Some(v) = extract_int_value(content, "crs:ParametricMidtoneSplit") {
        adjustments.tone_curve_settings.parametric.midtone_split = v.clamp(0, 100) as u8;
    }
    if let Some(v) = extract_int_value(content, "crs:ParametricHighlightSplit") {
        adjustments.tone_curve_settings.parametric.highlight_split = v.clamp(0, 100) as u8;
    }

    if let Some(name) = extract_string_value(content, "crs:ToneCurveName2012")
        && !name.eq_ignore_ascii_case("Linear")
    {
        adjustments.tone_curve_settings.use_point_curve = true;
    }
}

/// The axis is chosen per curve: a `crs:` coordinate of 1 is one 8-bit step.
pub(crate) fn normalize_curve_points(points: &[(f32, f32)]) -> Vec<redlnx_common::ToneCurvePoint> {
    let scale = if points.iter().any(|(x, y)| *x > 1.0 || *y > 1.0) {
        255.0
    } else {
        1.0
    };
    let coord = |value: f32| {
        if value.is_finite() {
            (value / scale).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    points
        .iter()
        .map(|(x, y)| redlnx_common::ToneCurvePoint::new(coord(*x), coord(*y)))
        .collect()
}

/// Apply basic tone/presence/white-balance attributes (Exposure…Tint).
pub(crate) fn apply_basic_adjustments(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(val) = extract_float_value(content, "crs:Exposure2012")
        .or_else(|| extract_float_value(content, "crs:Exposure"))
    {
        adjustments.exposure = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Contrast2012")
        .or_else(|| extract_int_value(content, "crs:Contrast"))
    {
        adjustments.contrast = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Highlights2012") {
        adjustments.highlights = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Shadows2012") {
        adjustments.shadows = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Whites2012") {
        adjustments.whites = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Blacks2012") {
        adjustments.blacks = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Clarity2012")
        .or_else(|| extract_int_value(content, "crs:Clarity"))
    {
        if val < 0 {
            // RedLnx clarity is 0..100; a negative `crs:Clarity` becomes
            // Bloom + Soften at import, one way.
            translate_negative_clarity(val, adjustments);
        } else {
            adjustments.clarity = val;
        }
    }
    if let Some(val) = extract_int_value(content, "crs:Texture") {
        adjustments.texture = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Dehaze") {
        adjustments.dehaze = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Vibrance") {
        adjustments.vibrance = val;
    }
    if let Some(val) = extract_int_value(content, "crs:Saturation") {
        adjustments.saturation = val;
    }
    // Under "As Shot" the sidecar's Temperature/Tint is a readout of the camera
    // white, not an edit. RedLnx reads the capture white itself, so only the
    // other modes carry Temperature/Tint to the render.
    let as_shot = extract_string_value(content, "crs:WhiteBalance")
        .is_some_and(|mode| mode.eq_ignore_ascii_case("As Shot"));
    if !as_shot {
        if let Some(val) = extract_int_value(content, "crs:Temperature") {
            adjustments.temperature = val;
        }
        if let Some(val) = extract_int_value(content, "crs:Tint") {
            adjustments.tint = val;
        }
    }
    // Non-raw WB is relative `crs:IncrementalTemperature`/`Tint` (signed,
    // ~-100..+100), not Kelvin: kept as-is, never converted (see the field
    // docs on `DevelopSettings`).
    if let Some(val) = extract_float_value(content, "crs:IncrementalTemperature") {
        adjustments.incremental_temperature = Some(val);
    }
    if let Some(val) = extract_float_value(content, "crs:IncrementalTint") {
        adjustments.incremental_tint = Some(val);
    }
}

/// Translate a negative `crs:Clarity` (`clarity_lr < 0`), which RedLnx does
/// not model, into Bloom + Soften/Orton. One way at import: positives stay 1:1
/// and the negative is not written back to `crs:Clarity`.
///
/// Linear in `|clarity_lr|`, an unmeasured starting point:
/// - `|clarity_lr| = 100` → `soften.mix ≈ 40`, `bloom.strength ≈ 25`
/// - proportional, e.g. `-30` → `soften.mix ≈ 12`, `bloom.strength ≈ 7.5`
///
/// Only `enabled` and the magnitude knob are set; the rest keep the struct
/// defaults.
pub fn translate_negative_clarity(clarity_lr: i32, adj: &mut DevelopSettings) {
    let magnitude = (-clarity_lr).clamp(0, 100) as f32; // |clarity_lr|, 0..100

    // Do not apply the negative as clarity — RedLnx clarity is 0..100.
    adj.clarity = 0;

    adj.soften.enabled = true;
    adj.soften.mix = magnitude * 0.40;

    adj.bloom.enabled = true;
    adj.bloom.strength = magnitude * 0.25;

    // Keep the original `crs:` negative clarity the translation came from.
    adj.clarity_lr_translated = Some(clarity_lr);
}
