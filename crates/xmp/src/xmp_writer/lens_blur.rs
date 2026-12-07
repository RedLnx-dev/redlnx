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

//! Lens-blur attribute/block encoding and upsert.

use super::{document::*, format::*};
use redlnx_common::{DevelopSettings, LensBlurSettings};

pub(crate) fn build_lens_blur_attrs(blur: &LensBlurSettings) -> Vec<(&'static str, String)> {
    vec![
        ("xmlns:redlnx", "https://redlnx.dev/ns/1.0/".to_string()),
        ("redlnx:DepthFocusWidth", blur.depth_focus_width.to_string()),
        (
            "redlnx:DepthFocus",
            blur.depth_focus
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ),
        ("crs:Version", "1".to_string()),
        ("crs:Active", bool_to_xmp_word(blur.enabled)),
        (
            "crs:FocalRange",
            blur.focal_range
                .clone()
                .unwrap_or_else(|| "0 0 0 0".to_string()),
        ),
        (
            "crs:FocalRangeSource",
            blur.focal_range_source
                .clone()
                .unwrap_or_else(|| "0".to_string()),
        ),
        (
            "crs:SubjectRange",
            blur.subject_range
                .clone()
                .unwrap_or_else(|| "0 0".to_string()),
        ),
        (
            "crs:SampledRange",
            blur.sampled_range
                .clone()
                .unwrap_or_else(|| "0 0".to_string()),
        ),
        (
            "crs:SampledArea",
            blur.sampled_area
                .clone()
                .unwrap_or_else(|| "0 0 0 0".to_string()),
        ),
        ("crs:BlurAmount", format!("{:.2}", blur.blur_amount)),
        ("crs:BokehShape", blur.bokeh_shape.to_string()),
        (
            "crs:BokehShapeDetail",
            format!("{:.2}", blur.bokeh_shape_detail),
        ),
        (
            "crs:HighlightsThreshold",
            format!("{:.2}", blur.highlights_threshold),
        ),
        (
            "crs:HighlightsBoost",
            format!("{:.2}", blur.highlights_boost),
        ),
        ("crs:CatEyeAmount", format!("{:.2}", blur.cat_eye_amount)),
        ("crs:CatEyeScale", format!("{:.2}", blur.cat_eye_scale)),
        ("crs:BokehAspect", format!("{:.2}", blur.bokeh_aspect)),
        ("crs:BokehRotation", format!("{:.2}", blur.bokeh_rotation)),
        (
            "crs:SphericalAberration",
            format!("{:.2}", blur.spherical_aberration),
        ),
    ]
}

pub(crate) fn build_depth_map_attrs(blur: &LensBlurSettings) -> Vec<(&'static str, String)> {
    vec![(
        "crs:DepthSource",
        blur.depth_source.clone().unwrap_or_else(|| "0".to_string()),
    )]
}

pub(crate) fn encode_lens_blur_blocks(adj: &DevelopSettings) -> String {
    let Some(blur) = &adj.lens_blur else {
        return String::new();
    };
    if !blur.enabled {
        return String::new();
    }

    let lens_blur_tag = build_self_closing_tag("crs:LensBlur", &build_lens_blur_attrs(blur));
    let depth_map_tag = build_self_closing_tag("crs:DepthMapInfo", &build_depth_map_attrs(blur));
    format!("{lens_blur_tag}\n      {depth_map_tag}")
}

pub(crate) fn upsert_lens_blur_blocks(content: &str, adj: &DevelopSettings) -> String {
    let Some(blur) = &adj.lens_blur else {
        return content.to_string();
    };

    let mut out = upsert_self_closing_tag(content, "crs:LensBlur", &build_lens_blur_attrs(blur));
    out = upsert_self_closing_tag(&out, "crs:DepthMapInfo", &build_depth_map_attrs(blur));
    out
}
