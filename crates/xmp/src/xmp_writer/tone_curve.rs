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

//! Tone-curve resolution/encoding and point-colour blocks.

use super::document::*;
use redlnx_common::DevelopSettings;

pub(crate) fn encode_tone_curve_blocks(adj: &DevelopSettings) -> String {
    let (primary_curve, red_curve, green_curve, blue_curve) = resolve_tone_curves(adj);

    [
        build_tone_curve_block("ToneCurvePV2012", &primary_curve),
        build_tone_curve_block("ToneCurvePV2012Red", &red_curve),
        build_tone_curve_block("ToneCurvePV2012Green", &green_curve),
        build_tone_curve_block("ToneCurvePV2012Blue", &blue_curve),
    ]
    .join("\n")
}

pub(crate) fn has_custom_tone_curve(adj: &DevelopSettings) -> bool {
    if !adj.tone_curve.is_empty() {
        return true;
    }

    if adj.tone_curve_settings.use_point_curve {
        return true;
    }

    !is_identity_curve_points(&adj.tone_curve_settings.point_curve.points)
}

// Four channel curve point-lists (RGB + luma); a type alias wouldn't add clarity.
#[allow(clippy::type_complexity)]
pub(crate) fn resolve_tone_curves(
    adj: &DevelopSettings,
) -> (
    Vec<(f32, f32)>,
    Vec<(f32, f32)>,
    Vec<(f32, f32)>,
    Vec<(f32, f32)>,
) {
    let identity_curve = vec![(0.0, 0.0), (255.0, 255.0)];

    let primary_curve = resolve_primary_curve(adj, &identity_curve);

    let red_curve = denormalize_curve_points(&adj.tone_curve_settings.rgb_curves.red)
        .filter(|curve| !curve.is_empty())
        .unwrap_or_else(|| identity_curve.clone());
    let green_curve = denormalize_curve_points(&adj.tone_curve_settings.rgb_curves.green)
        .filter(|curve| !curve.is_empty())
        .unwrap_or_else(|| identity_curve.clone());
    let blue_curve = denormalize_curve_points(&adj.tone_curve_settings.rgb_curves.blue)
        .filter(|curve| !curve.is_empty())
        .unwrap_or_else(|| identity_curve.clone());

    (primary_curve, red_curve, green_curve, blue_curve)
}

/// Resolve the master/primary tone curve emitted to XMP.
///
/// With `tone_curve_settings.use_point_curve` set, the structured point curve
/// wins over the flat `tone_curve`; otherwise the flat list wins. Either falls
/// back to the other, then to the identity curve.
fn resolve_primary_curve(adj: &DevelopSettings, identity_curve: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let point_curve = || {
        denormalize_curve_points(&adj.tone_curve_settings.point_curve.points)
            .filter(|curve| !curve.is_empty())
    };
    let legacy_curve = || (!adj.tone_curve.is_empty()).then(|| adj.tone_curve.clone());

    let resolved = if adj.tone_curve_settings.use_point_curve {
        point_curve().or_else(legacy_curve)
    } else {
        legacy_curve().or_else(point_curve)
    };

    resolved.unwrap_or_else(|| identity_curve.to_vec())
}

pub(crate) fn denormalize_curve_points(
    points: &[redlnx_common::ToneCurvePoint],
) -> Option<Vec<(f32, f32)>> {
    if points.is_empty() {
        return None;
    }

    Some(
        points
            .iter()
            .map(|p| {
                (
                    denormalize_curve_coord(p.input),
                    denormalize_curve_coord(p.output),
                )
            })
            .collect(),
    )
}

pub(crate) fn denormalize_curve_coord(value: f32) -> f32 {
    if value <= 1.0 {
        (value * 255.0).clamp(0.0, 255.0)
    } else {
        value.clamp(0.0, 255.0)
    }
}

pub(crate) fn is_identity_curve_points(points: &[redlnx_common::ToneCurvePoint]) -> bool {
    if points.len() < 2 {
        return true;
    }
    points
        .iter()
        .all(|point| (point.input - point.output).abs() < 0.001)
}

pub(crate) fn encode_point_color_blocks(adj: &DevelopSettings) -> String {
    let mut blocks = Vec::new();
    if let Some(payload) = adj
        .point_colors
        .as_ref()
        .filter(|payload| !payload.entries.is_empty())
    {
        blocks.push(build_sequence_block(
            "PointColors",
            &crs_point_color_entries(&payload.entries),
        ));
        if !payload.variances.is_empty() {
            let variance_values = payload
                .variances
                .iter()
                .map(|value| format!("{:.6}", value))
                .collect::<Vec<_>>();
            blocks.push(build_sequence_block("ColorVariance", &variance_values));
        }
    }
    let native = global_native_point_colors(adj);
    if !native.is_empty() {
        blocks.push(build_prefixed_sequence_block(
            GLOBAL_NATIVE_POINT_COLORS,
            &native,
        ));
    }
    blocks.join(
        "
      ",
    )
}

/// XMP Point Colors are read only as 19 numbers; an entry the catalog handed
/// over as a named table is written back in that form.
pub(crate) fn crs_point_color_entries(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            if entry.contains('=') {
                redlnx_common::CrsPointColor::parse(entry)
                    .map_or_else(|| entry.clone(), |point| point.to_xmp())
            } else {
                entry.clone()
            }
        })
        .collect()
}

/// RedLnx's frame-wide samples, kept apart from the per-mask
/// `redlnx:NativePointColors` so neither reader can take the other's.
pub(crate) const GLOBAL_NATIVE_POINT_COLORS: &str = "redlnx:GlobalNativePointColors";

pub(crate) fn global_native_point_colors(adj: &DevelopSettings) -> Vec<String> {
    adj.native_point_colors
        .iter()
        .filter_map(|sample| serde_json::to_string(sample).ok())
        .collect()
}

pub(crate) fn build_tone_curve_block(tag_name: &str, curve: &[(f32, f32)]) -> String {
    let points = curve
        .iter()
        .map(|(x, y)| format!("      <rdf:li>{:.0}, {:.0}</rdf:li>", x, y))
        .collect::<Vec<_>>()
        .join("\n");

    format!("<crs:{tag_name}>\n     <rdf:Seq>\n{points}\n     </rdf:Seq>\n    </crs:{tag_name}>")
}

pub(crate) fn upsert_tone_curve_block(
    content: &str,
    tag_name: &str,
    curve: &[(f32, f32)],
) -> String {
    let open_tag = format!("<crs:{tag_name}>");
    let close_tag = format!("</crs:{tag_name}>");
    let replacement = build_tone_curve_block(tag_name, curve);

    if let Some(start) = content.find(&open_tag)
        && let Some(end_rel) = content[start..].find(&close_tag)
    {
        let end = start + end_rel + close_tag.len();
        let mut out = content.to_string();
        out.replace_range(start..end, &replacement);
        return out;
    }

    if let Some(insert_pos) = description_close_tag_position(content) {
        let mut out = content.to_string();
        out.insert_str(insert_pos, &format!("\n    {}\n", replacement));
        return out;
    }

    content.to_string()
}
