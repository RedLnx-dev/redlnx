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

//! `parse_adjustments`: turn a develop-settings blob into `DevelopSettings`.
//!
//! Tries the XMP parser directly, then a CRS-attribute wrapper, then parses
//! the Lua table DIRECTLY into the model: the top-level assignments become an
//! attribute map fed to `xmp_parser::parse_develop_attrs` (the same
//! field-application pipeline as sidecar XMP — one source for the develop
//! param names, no synthesized XML, no hand-rolled escaping). Catalog-specific
//! point colours, mask groups and range-mask map info are layered after.

use redlnx_common::{DevelopSettings, ToneCurvePoint};
use redlnx_xmp::xmp_parser;

use crate::lrcat::blob_parse::{extract_named_table_block, lua_settings_to_attrs};
use crate::lrcat::masks::{
    LOCAL_CORRECTION_TABLES, apply_local_corrections, apply_point_colors_from_lrcat,
    apply_range_mask_map_info_from_lrcat,
};

/// Panel switches observed off in real catalogs, with the settings they gate.
const DISABLED_PANEL_PREFIXES: [(&str, &[&str]); 2] = [
    (
        "crs:EnableSplitToning",
        &["crs:SplitToning", "crs:ColorGrade"],
    ),
    (
        "crs:EnableColorAdjustments",
        &[
            "crs:HueAdjustment",
            "crs:SaturationAdjustment",
            "crs:LuminanceAdjustment",
        ],
    ),
];

pub fn parse_adjustments(settings_blob: &str) -> Result<DevelopSettings, String> {
    let trimmed = settings_blob.trim();
    if trimmed.is_empty() {
        return Err("Empty develop settings blob".to_string());
    }

    if let Ok(adjustments) = xmp_parser::parse_xmp_content(trimmed) {
        // A bare `crs:` attribute blob parses to defaults (the tokenized
        // parser needs a document) and falls through to the wrap branch.
        let looks_like_xml = trimmed.contains("<x:xmpmeta") || trimmed.contains("<rdf:RDF");
        if looks_like_xml || !is_default_adjustments(&adjustments) {
            return Ok(adjustments);
        }
    }

    if trimmed.contains("crs:") {
        let wrapped = wrap_attribute_blob(trimmed);
        if let Ok(adjustments) = xmp_parser::parse_xmp_content(&wrapped) {
            return Ok(adjustments);
        }
    }

    let mut attrs = lua_settings_to_attrs(trimmed);
    let mut adjustments = if attrs.is_empty() {
        // No top-level scalar settings: still meaningful when the blob
        // carries catalog-specific block payloads layered below.
        let has_block_payload = LOCAL_CORRECTION_TABLES
            .iter()
            .chain(&["PointColors", "RangeMaskMapInfo"])
            .any(|block| extract_named_table_block(trimmed, block).is_some());
        if has_block_payload {
            DevelopSettings::default()
        } else {
            return Err(
                "No recognizable Lightroom develop settings found in catalog blob".to_string(),
            );
        }
    } else {
        // Catalog PV2012 coordinates are always on the 0..255 axis. The XMP
        // parser accepts both 0..1 and 0..255, so a catalog coordinate of 1
        // otherwise becomes the far edge rather than one 8-bit step.
        let curves = [
            "ToneCurvePV2012",
            "ToneCurvePV2012Red",
            "ToneCurvePV2012Green",
            "ToneCurvePV2012Blue",
        ]
        .map(|key| {
            attrs
                .get(&format!("crs:{key}"))
                .and_then(|value| parse_catalog_curve_points(value))
        });
        // A panel switched off keeps its sliders but renders none.
        for (switch, prefixes) in DISABLED_PANEL_PREFIXES {
            if attrs.get(switch).map(String::as_str) == Some("false") {
                attrs.retain(|key, _| !prefixes.iter().any(|prefix| key.starts_with(prefix)));
            }
        }
        carry_black_and_white_mix(&mut attrs);
        let mut adjustments = xmp_parser::parse_develop_attrs(attrs)
            .map_err(|e| format!("Failed parsing Lightroom settings blob: {}", e))?;
        if let Some(master) = curves[0].clone() {
            adjustments.tone_curve_settings.point_curve.points = master;
            adjustments.tone_curve_settings.use_point_curve = true;
        }
        for (channel, curve) in [
            (
                &mut adjustments.tone_curve_settings.rgb_curves.red,
                &curves[1],
            ),
            (
                &mut adjustments.tone_curve_settings.rgb_curves.green,
                &curves[2],
            ),
            (
                &mut adjustments.tone_curve_settings.rgb_curves.blue,
                &curves[3],
            ),
        ] {
            if let Some(points) = curve {
                *channel = points.clone();
                adjustments.tone_curve_settings.rgb_curves.link_channels = false;
            }
        }
        adjustments
    };
    apply_point_colors_from_lrcat(trimmed, &mut adjustments);
    apply_local_corrections(trimmed, &mut adjustments);
    apply_range_mask_map_info_from_lrcat(trimmed, &mut adjustments);
    Ok(adjustments)
}

/// In black and white the catalog's B&W mix applies and the colour HSL left
/// from an earlier colour edit does not. RedLnx converts after HSL, so the mix
/// lands in the per-colour HSL luminance and the leftover hue and saturation
/// go. Catalog-only: a sidecar RedLnx rewrote may carry a stale mix next to
/// the photographer's edits.
fn carry_black_and_white_mix(attrs: &mut std::collections::HashMap<String, String>) {
    const COLOURS: [&str; 8] = [
        "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
    ];
    let grayscale = attrs.get("crs:ConvertToGrayscale").map(String::as_str) == Some("true");
    if !grayscale || !attrs.keys().any(|key| key.starts_with("crs:GrayMixer")) {
        return;
    }
    for colour in COLOURS {
        attrs.remove(&format!("crs:HueAdjustment{colour}"));
        attrs.remove(&format!("crs:SaturationAdjustment{colour}"));
        let luminance = format!("crs:LuminanceAdjustment{colour}");
        match attrs.get(&format!("crs:GrayMixer{colour}")).cloned() {
            Some(mix) => attrs.insert(luminance, mix),
            None => attrs.remove(&luminance),
        };
    }
}

fn parse_catalog_curve_points(value: &str) -> Option<Vec<ToneCurvePoint>> {
    let coords = value
        .split(|ch: char| ch == ',' || ch.is_ascii_whitespace())
        .filter(|coord| !coord.is_empty())
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if coords.is_empty() || !coords.len().is_multiple_of(2) {
        return None;
    }
    Some(
        coords
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| ToneCurvePoint::new(pair[0] / 255.0, pair[1] / 255.0))
            .collect(),
    )
}

fn is_default_adjustments(adjustments: &DevelopSettings) -> bool {
    adjustments == &DevelopSettings::default()
}

pub(crate) fn wrap_attribute_blob(attributes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" {attrs} />
 </rdf:RDF>
</x:xmpmeta>"#,
        attrs = attributes,
    )
}
