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

//! Develop attribute-pair encoding (extended adjustments, white balance, metadata).

use super::{camera::*, crop::*, format::*};
use redlnx_common::DevelopSettings;

pub(crate) fn encode_white_balance_attrs(adj: &DevelopSettings) -> String {
    let mut attrs = String::new();

    // Non-raw photos carry relative WB (`crs:IncrementalTemperature`/`Tint`,
    // signed ~-100..+100) instead of Kelvin. When either incremental field is
    // present, emit the incremental attrs and never the Kelvin ones (a
    // different quantity). Raw photos have both fields `None` and take the
    // Kelvin path below.
    let has_incremental = adj.incremental_temperature.is_some() || adj.incremental_tint.is_some();

    if has_incremental {
        attrs.push_str("crs:WhiteBalance=\"Custom\"\n    ");
        if let Some(temp) = adj.incremental_temperature {
            attrs.push_str(&format!(
                "crs:IncrementalTemperature=\"{}\"\n    ",
                signed_int(temp.round() as i32)
            ));
        }
        if let Some(tint) = adj.incremental_tint {
            attrs.push_str(&format!(
                "crs:IncrementalTint=\"{}\"\n    ",
                signed_int(tint.round() as i32)
            ));
        }
        return attrs.trim_end().to_string();
    }

    if adj.temperature > 0 || adj.tint != 0 {
        attrs.push_str("crs:WhiteBalance=\"Custom\"\n    ");
    } else {
        attrs.push_str("crs:WhiteBalance=\"As Shot\"\n    ");
    }

    if adj.temperature > 0 {
        attrs.push_str(&format!("crs:Temperature=\"{}\"\n    ", adj.temperature));
    }
    // Custom always names its tint: a Custom pair without Tint reads as
    // invalid and falls back to Daylight, dropping the Kelvin too.
    if adj.temperature > 0 || adj.tint != 0 {
        attrs.push_str(&format!("crs:Tint=\"{}\"\n    ", signed_int(adj.tint)));
    }

    attrs.trim_end().to_string()
}

pub(crate) fn encode_extended_adjustment_attrs(adj: &DevelopSettings) -> String {
    encode_extended_attr_pairs(adj)
        .into_iter()
        .map(|(key, value)| format!("    {key}=\"{}\"", escape_xml_attr(&value)))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn encode_extended_attr_pairs(adj: &DevelopSettings) -> Vec<(&'static str, String)> {
    let mut pairs = vec![
        (
            "crs:ParametricShadows",
            format!("{:.2}", adj.tone_curve_settings.parametric.shadows),
        ),
        (
            "crs:ParametricDarks",
            format!("{:.2}", adj.tone_curve_settings.parametric.darks),
        ),
        (
            "crs:ParametricLights",
            format!("{:.2}", adj.tone_curve_settings.parametric.lights),
        ),
        (
            "crs:ParametricHighlights",
            format!("{:.2}", adj.tone_curve_settings.parametric.highlights),
        ),
        (
            "crs:ParametricShadowSplit",
            adj.tone_curve_settings.parametric.shadow_split.to_string(),
        ),
        (
            "crs:ParametricMidtoneSplit",
            adj.tone_curve_settings.parametric.midtone_split.to_string(),
        ),
        (
            "crs:ParametricHighlightSplit",
            adj.tone_curve_settings
                .parametric
                .highlight_split
                .to_string(),
        ),
        ("crs:HueAdjustmentRed", adj.hsl.red.hue.to_string()),
        ("crs:HueAdjustmentOrange", adj.hsl.orange.hue.to_string()),
        ("crs:HueAdjustmentYellow", adj.hsl.yellow.hue.to_string()),
        ("crs:HueAdjustmentGreen", adj.hsl.green.hue.to_string()),
        ("crs:HueAdjustmentAqua", adj.hsl.aqua.hue.to_string()),
        ("crs:HueAdjustmentBlue", adj.hsl.blue.hue.to_string()),
        ("crs:HueAdjustmentPurple", adj.hsl.purple.hue.to_string()),
        ("crs:HueAdjustmentMagenta", adj.hsl.magenta.hue.to_string()),
        (
            "crs:SaturationAdjustmentRed",
            adj.hsl.red.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentOrange",
            adj.hsl.orange.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentYellow",
            adj.hsl.yellow.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentGreen",
            adj.hsl.green.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentAqua",
            adj.hsl.aqua.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentBlue",
            adj.hsl.blue.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentPurple",
            adj.hsl.purple.saturation.to_string(),
        ),
        (
            "crs:SaturationAdjustmentMagenta",
            adj.hsl.magenta.saturation.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentRed",
            adj.hsl.red.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentOrange",
            adj.hsl.orange.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentYellow",
            adj.hsl.yellow.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentGreen",
            adj.hsl.green.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentAqua",
            adj.hsl.aqua.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentBlue",
            adj.hsl.blue.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentPurple",
            adj.hsl.purple.luminance.to_string(),
        ),
        (
            "crs:LuminanceAdjustmentMagenta",
            adj.hsl.magenta.luminance.to_string(),
        ),
        ("crs:SplitToningShadowHue", adj.shadows_tint.hue.to_string()),
        (
            "crs:SplitToningShadowSaturation",
            adj.shadows_tint.saturation.to_string(),
        ),
        (
            "crs:SplitToningHighlightHue",
            adj.highlights_tint.hue.to_string(),
        ),
        (
            "crs:SplitToningHighlightSaturation",
            adj.highlights_tint.saturation.to_string(),
        ),
        (
            "crs:SplitToningBalance",
            adj.split_toning_balance.to_string(),
        ),
        (
            "crs:ColorGradeShadowLum",
            adj.shadows_tint.luminance.to_string(),
        ),
        (
            "crs:ColorGradeHighlightLum",
            adj.highlights_tint.luminance.to_string(),
        ),
        (
            "crs:ColorGradeMidtoneHue",
            adj.midtones_tint.hue.to_string(),
        ),
        (
            "crs:ColorGradeMidtoneSat",
            adj.midtones_tint.saturation.to_string(),
        ),
        (
            "crs:ColorGradeMidtoneLum",
            adj.midtones_tint.luminance.to_string(),
        ),
        ("crs:ColorGradeGlobalHue", adj.global_tint.hue.to_string()),
        (
            "crs:ColorGradeGlobalSat",
            adj.global_tint.saturation.to_string(),
        ),
        (
            "crs:ColorGradeGlobalLum",
            adj.global_tint.luminance.to_string(),
        ),
        (
            "crs:ColorGradeBlending",
            adj.color_grading_blending.to_string(),
        ),
        (
            "crs:LuminanceNoiseReductionDetail",
            adj.noise_reduction.luminance_detail.to_string(),
        ),
        (
            "crs:LuminanceNoiseReductionContrast",
            adj.noise_reduction.luminance_contrast.to_string(),
        ),
        (
            "crs:LuminanceNoiseReductionSmoothness",
            adj.noise_reduction.smoothness.to_string(),
        ),
        (
            "crs:ColorNoiseReductionDetail",
            adj.color_noise_reduction.detail.to_string(),
        ),
        (
            "crs:ColorNoiseReductionSmoothness",
            adj.color_noise_reduction.smoothness.to_string(),
        ),
        (
            "crs:LensProfileEnable",
            bool_to_xmp(adj.lens_corrections.enable_profile_corrections),
        ),
        (
            "crs:LensProfileSetup",
            if adj.lens_corrections.enable_profile_corrections {
                "LensDefaults".to_string()
            } else {
                "Disabled".to_string()
            },
        ),
        (
            "crs:LensProfileName",
            if adj.lens_corrections.enable_profile_corrections {
                "Camera Settings".to_string()
            } else {
                String::new()
            },
        ),
        (
            "crs:LensProfileIsEmbedded",
            bool_to_xmp_word(adj.lens_corrections.enable_profile_corrections),
        ),
        (
            "crs:AutoLateralCA",
            bool_to_xmp(
                adj.lens_corrections
                    .chromatic_aberration
                    .remove_chromatic_aberration,
            ),
        ),
        (
            "crs:LensProfileDistortionScale",
            format!("{:.2}", adj.lens_corrections.distortion_amount),
        ),
        (
            "crs:LensProfileVignettingScale",
            format!("{:.2}", adj.lens_corrections.vignetting_amount),
        ),
        (
            "crs:LensProfileChromaticAberrationScale",
            format!("{:.2}", adj.lens_corrections.profile_ca_scale),
        ),
        (
            "crs:LensManualDistortionAmount",
            format!("{:.2}", adj.lens_corrections.manual.distortion),
        ),
        (
            "crs:LensManualDistortionMidpoint",
            format!("{:.2}", adj.lens_corrections.manual.distortion_midpoint),
        ),
        (
            "crs:LensManualVignettingAmount",
            format!("{:.2}", adj.lens_corrections.manual.vignette_amount),
        ),
        (
            "crs:DefringePurpleAmount",
            format!(
                "{:.2}",
                adj.lens_corrections.defringe.purple_amount / redlnx_common::CRS_DEFRINGE_SCALE
            ),
        ),
        (
            "crs:DefringePurpleHueLo",
            format!("{:.2}", adj.lens_corrections.defringe.purple_hue_low),
        ),
        (
            "crs:DefringePurpleHueHi",
            format!("{:.2}", adj.lens_corrections.defringe.purple_hue_high),
        ),
        (
            "crs:DefringeGreenAmount",
            format!(
                "{:.2}",
                adj.lens_corrections.defringe.green_amount / redlnx_common::CRS_DEFRINGE_SCALE
            ),
        ),
        (
            "crs:DefringeGreenHueLo",
            format!("{:.2}", adj.lens_corrections.defringe.green_hue_low),
        ),
        (
            "crs:DefringeGreenHueHi",
            format!("{:.2}", adj.lens_corrections.defringe.green_hue_high),
        ),
        (
            "crs:DefringeRadius",
            format!(
                "{:.2}",
                adj.lens_corrections.chromatic_aberration.defringe_radius
            ),
        ),
        (
            "crs:DefringeThreshold",
            format!(
                "{:.2}",
                adj.lens_corrections.chromatic_aberration.fringe_threshold
            ),
        ),
        (
            "crs:PerspectiveVertical",
            format!("{:.2}", adj.transform.perspective.vertical),
        ),
        (
            "crs:PerspectiveHorizontal",
            format!("{:.2}", adj.transform.perspective.horizontal),
        ),
        (
            "crs:PerspectiveRotate",
            format!("{:.2}", adj.transform.perspective.rotate),
        ),
        (
            "crs:PerspectiveScale",
            format!("{:.2}", adj.transform.perspective.scale),
        ),
        (
            "crs:PerspectiveAspect",
            format!("{:.2}", adj.transform.perspective.aspect),
        ),
        (
            "crs:PerspectiveX",
            format!("{:.2}", adj.transform.perspective.offset_x),
        ),
        (
            "crs:PerspectiveY",
            format!("{:.2}", adj.transform.perspective.offset_y),
        ),
        (
            "crs:StraightenAngle",
            format!("{:.2}", adj.transform.rotation),
        ),
        (
            "crs:CropConstrainToWarp",
            bool_to_xmp(adj.transform.crop.constrain_to_image),
        ),
        (
            "crs:FlipHorizontal",
            bool_to_xmp(adj.transform.flip_horizontal),
        ),
        ("crs:FlipVertical", bool_to_xmp(adj.transform.flip_vertical)),
        (
            "crs:PostCropVignetteAmount",
            format!(
                "{:.2}",
                if adj.post_crop_vignette.enabled {
                    adj.post_crop_vignette.amount
                } else {
                    0.0
                }
            ),
        ),
        (
            "crs:VignetteAmount",
            format!("{:.2}", adj.lens_corrections.manual.vignette_amount),
        ),
        (
            "crs:VignetteMidpoint",
            format!("{:.2}", adj.lens_corrections.manual.vignette_midpoint),
        ),
        (
            "crs:PostCropVignetteMidpoint",
            format!("{:.2}", adj.post_crop_vignette.midpoint),
        ),
        (
            "crs:PostCropVignetteRoundness",
            format!("{:.2}", adj.post_crop_vignette.roundness),
        ),
        (
            "crs:PostCropVignetteFeather",
            format!("{:.2}", adj.post_crop_vignette.feather),
        ),
        (
            "crs:PostCropVignetteStyle",
            encode_post_crop_vignette_style(&adj.post_crop_vignette.style).to_string(),
        ),
        (
            "crs:PostCropVignetteHighlightContrast",
            format!("{:.2}", adj.post_crop_vignette.highlight_contrast),
        ),
        (
            "crs:GrainAmount",
            format!(
                "{:.2}",
                if adj.grain.enabled {
                    adj.grain.amount
                } else {
                    0.0
                }
            ),
        ),
        ("crs:GrainSize", format!("{:.2}", adj.grain.size)),
        ("crs:GrainFrequency", format!("{:.2}", adj.grain.roughness)),
        (
            "crs:HDREditMode",
            if adj.hdr.enabled { "1" } else { "0" }.to_string(),
        ),
        ("crs:CurveRefineSaturation", "100".to_string()),
        (
            "crs:ConvertToGrayscale",
            bool_to_xmp_word(is_monochrome_adjustments(adj)),
        ),
        ("crs:OverrideLookVignette", "False".to_string()),
        (
            "crs:ShadowTint",
            format!("{:.2}", adj.calibration.shadows.tint),
        ),
        ("crs:RedHue", format!("{:.2}", adj.calibration.red_hue)),
        (
            "crs:RedSaturation",
            format!("{:.2}", adj.calibration.red_saturation),
        ),
        ("crs:GreenHue", format!("{:.2}", adj.calibration.green_hue)),
        (
            "crs:GreenSaturation",
            format!("{:.2}", adj.calibration.green_saturation),
        ),
        ("crs:BlueHue", format!("{:.2}", adj.calibration.blue_hue)),
        (
            "crs:BlueSaturation",
            format!("{:.2}", adj.calibration.blue_saturation),
        ),
    ];

    // FilmSimulationStrength: emitted on any Fuji-intent sidecar (even at its
    // default) and whenever a learned value diverges from default on a
    // non-Fuji sidecar. It rides the crs: namespace as an attribute other
    // readers ignore, so the write→parse round-trip is lossless.
    if fuji_intent(adj) || adj.film_simulation_strength != 0 {
        pairs.push((
            "crs:FilmSimulationStrength",
            adj.film_simulation_strength.to_string(),
        ));
    }

    // The remaining Fuji-only film attributes: emit only when the sidecar is
    // plausibly Fuji, never on Canon/Sony/Nikon output where they are noise.
    if fuji_intent(adj) {
        pairs.push(("crs:HighlightTone", adj.highlight_tone.to_string()));
        pairs.push(("crs:ShadowTone", adj.shadow_tone.to_string()));
        pairs.push(("crs:FilmColor", adj.film_color.to_string()));
        pairs.push(("crs:FilmSharpness", adj.film_sharpness.to_string()));
        pairs.push((
            "crs:FilmNoiseReduction",
            adj.film_noise_reduction.to_string(),
        ));
    }

    // DR100 is a Fuji-specific default, so emit DynamicRange only on Fuji-intent
    // sidecars or when the user explicitly picked a non-default value.
    if fuji_intent(adj) || !matches!(adj.dynamic_range, redlnx_common::DynamicRange::DR100) {
        pairs.push((
            "crs:DynamicRange",
            match adj.dynamic_range {
                redlnx_common::DynamicRange::DR100 => "DR100".to_string(),
                redlnx_common::DynamicRange::DR200 => "DR200".to_string(),
                redlnx_common::DynamicRange::DR400 => "DR400".to_string(),
                redlnx_common::DynamicRange::Auto => "Auto".to_string(),
            },
        ));
    }

    pairs.extend(crop_attr_pairs(adj));

    pairs
}

pub(crate) fn encode_metadata_attrs(adj: &DevelopSettings) -> String {
    let mut attrs = Vec::new();
    if let Some(rating) = adj.rating {
        attrs.push(format!("\n    xmp:Rating=\"{}\"", rating.clamp(-1, 5)));
    }
    if let Some(label) = adj.label.as_deref() {
        attrs.push(format!("\n    xmp:Label=\"{}\"", escape_xml_attr(label)));
    }
    attrs.join("")
}

pub(crate) fn encode_post_crop_vignette_style(
    style: &redlnx_common::VignetteStyle,
) -> &'static str {
    match style {
        redlnx_common::VignetteStyle::HighlightPriority => "1",
        redlnx_common::VignetteStyle::ColorPriority => "2",
        redlnx_common::VignetteStyle::PaintOverlay => "3",
        redlnx_common::VignetteStyle::PostCrop => "post_crop",
        redlnx_common::VignetteStyle::Soft => "soft",
        redlnx_common::VignetteStyle::Hard => "hard",
    }
}
