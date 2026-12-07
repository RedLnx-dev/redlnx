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

//! Creative effects parsing: vignette, grain, lens-blur and dynamic range.

use super::doc::*;
use redlnx_common::{DevelopSettings, LensBlurSettings};

pub(crate) fn apply_effects(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(v) = extract_float_value(content, "crs:PostCropVignetteAmount") {
        adjustments.post_crop_vignette.amount = v;
        adjustments.post_crop_vignette.enabled = v.abs() > 0.01;
    }
    if let Some(v) = extract_float_value(content, "crs:PostCropVignetteMidpoint") {
        adjustments.post_crop_vignette.midpoint = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PostCropVignetteRoundness") {
        adjustments.post_crop_vignette.roundness = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PostCropVignetteFeather") {
        adjustments.post_crop_vignette.feather = v;
    }
    if let Some(style) = extract_string_value(content, "crs:PostCropVignetteStyle") {
        adjustments.post_crop_vignette.style = parse_post_crop_vignette_style(&style);
    }
    if let Some(v) = extract_float_value(content, "crs:PostCropVignetteHighlightContrast") {
        adjustments.post_crop_vignette.highlight_contrast = v;
    }

    if let Some(v) = extract_float_value(content, "crs:GrainAmount") {
        adjustments.grain.amount = v;
        adjustments.grain.enabled = v > 0.0;
    }
    if let Some(v) = extract_float_value(content, "crs:GrainSize") {
        adjustments.grain.size = v;
    }
    if let Some(v) = extract_float_value(content, "crs:GrainFrequency") {
        adjustments.grain.roughness = v;
    }
}

pub(crate) fn parse_post_crop_vignette_style(value: &str) -> redlnx_common::VignetteStyle {
    let normalized = value.trim().to_lowercase();
    match normalized.as_str() {
        "0" | "1" | "highlightpriority" | "highlight_priority" => {
            redlnx_common::VignetteStyle::HighlightPriority
        }
        "2" | "colorpriority" | "color_priority" => redlnx_common::VignetteStyle::ColorPriority,
        "3" | "paintoverlay" | "paint_overlay" => redlnx_common::VignetteStyle::PaintOverlay,
        "soft" => redlnx_common::VignetteStyle::Soft,
        "hard" => redlnx_common::VignetteStyle::Hard,
        "postcrop" | "post_crop" => redlnx_common::VignetteStyle::PostCrop,
        _ => redlnx_common::VignetteStyle::HighlightPriority,
    }
}

pub(crate) fn apply_lens_blur(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if !content.raw.contains("<crs:LensBlur") {
        return;
    }

    let enabled = extract_bool_value(content, "crs:Active").unwrap_or(true);
    let blur = LensBlurSettings {
        depth_focus: extract_float_value(content, "redlnx:DepthFocus"),
        depth_focus_width: extract_float_value(content, "redlnx:DepthFocusWidth").unwrap_or(0.0),
        enabled,
        blur_amount: extract_float_value(content, "crs:BlurAmount").unwrap_or(0.0),
        bokeh_shape: extract_int_value(content, "crs:BokehShape").unwrap_or(0),
        bokeh_shape_detail: extract_float_value(content, "crs:BokehShapeDetail").unwrap_or(0.0),
        highlights_threshold: extract_float_value(content, "crs:HighlightsThreshold")
            .unwrap_or(0.0),
        highlights_boost: extract_float_value(content, "crs:HighlightsBoost").unwrap_or(0.0),
        cat_eye_amount: extract_float_value(content, "crs:CatEyeAmount").unwrap_or(0.0),
        cat_eye_scale: extract_float_value(content, "crs:CatEyeScale").unwrap_or(100.0),
        bokeh_aspect: extract_float_value(content, "crs:BokehAspect").unwrap_or(0.0),
        bokeh_rotation: extract_float_value(content, "crs:BokehRotation").unwrap_or(0.0),
        spherical_aberration: extract_float_value(content, "crs:SphericalAberration")
            .unwrap_or(0.0),
        focal_range: extract_string_value(content, "crs:FocalRange"),
        focal_range_source: extract_string_value(content, "crs:FocalRangeSource"),
        subject_range: extract_string_value(content, "crs:SubjectRange"),
        sampled_range: extract_string_value(content, "crs:SampledRange"),
        sampled_area: extract_string_value(content, "crs:SampledArea"),
        depth_source: extract_string_value(content, "crs:DepthSource"),
    };

    adjustments.lens_blur = Some(blur);
}

pub(crate) fn parse_dynamic_range(content: &XmpDoc<'_>) -> Option<redlnx_common::DynamicRange> {
    let raw = extract_string_value(content, "crs:DynamicRange")?;
    let normalized = raw.trim().to_uppercase();

    Some(match normalized.as_str() {
        "DR200" | "200" => redlnx_common::DynamicRange::DR200,
        "DR400" | "400" => redlnx_common::DynamicRange::DR400,
        "AUTO" => redlnx_common::DynamicRange::Auto,
        _ => redlnx_common::DynamicRange::DR100,
    })
}
