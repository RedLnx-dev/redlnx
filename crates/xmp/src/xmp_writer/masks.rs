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

//! Mask encoders and the merge of RedLnx's flat `<crs:Mask>` block.

use super::{document::*, format::*, mask_groups::gesture_block};
use redlnx_common::{
    BackgroundMask, BrushMask, ColorRange, CombinedMask, DepthRangeMask, DevelopSettings,
    LinearMask, RadialMask, RangeMask, SkyMask, SubjectMask, SubjectSelection,
    mask_codec::{CRS_BACKGROUND_CATEGORY, mask_id},
    masking::{
        BrushStroke, LEGACY_SKY_RASTER_SHORT_SIDE, LEGACY_SUBJECT_RASTER_SHORT_SIDE, Mask,
        MaskAdjustments, MaskCombinationMode, RangeMaskMapInfo,
    },
};

pub(crate) fn has_local_masks(adj: &DevelopSettings) -> bool {
    adj.sky_mask.is_some()
        || !adj.subject_masks.is_empty()
        || adj.background_mask.is_some()
        || !adj.masks.is_empty()
}

pub(crate) fn has_native_point_colors(adj: &DevelopSettings) -> bool {
    fn native(adjustments: &MaskAdjustments) -> bool {
        !adjustments.native_point_colors.is_empty()
            || adjustments.skin_match.is_some()
            || adjustments.retouch
    }
    fn mask_has_samples(mask: &Mask) -> bool {
        let adjustments = match mask {
            Mask::Sky(mask) => &mask.adjustments,
            Mask::Subject(mask) => &mask.adjustments,
            Mask::Background(mask) => &mask.adjustments,
            Mask::Radial(mask) => &mask.adjustments,
            Mask::Linear(mask) => &mask.adjustments,
            Mask::Brush(mask) => &mask.adjustments,
            Mask::Range(mask) => &mask.adjustments,
            Mask::DepthRange(mask) => &mask.adjustments,
            Mask::Combined(mask) => &mask.adjustments,
        };
        native(adjustments)
            || matches!(mask, Mask::Combined(mask) if mask.components.iter().any(mask_has_samples))
    }
    !adj.native_point_colors.is_empty()
        || adj
            .sky_mask
            .as_ref()
            .is_some_and(|mask| native(&mask.adjustments))
        || adj
            .subject_masks
            .iter()
            .any(|mask| native(&mask.adjustments))
        || adj
            .background_mask
            .as_ref()
            .is_some_and(|mask| native(&mask.adjustments))
        || adj.masks.iter().any(mask_has_samples)
}

/// Every top-level mask of the payload in RedLnx order: the legacy typed
/// slots, then the stack.
pub(crate) fn payload_masks(adj: &DevelopSettings) -> Vec<Mask> {
    adj.sky_mask
        .iter()
        .cloned()
        .map(Mask::Sky)
        .chain(adj.subject_masks.iter().cloned().map(Mask::Subject))
        .chain(adj.background_mask.iter().cloned().map(Mask::Background))
        .chain(adj.masks.iter().cloned())
        .collect()
}

/// A mask read from the sidecar as the app holds it after a load and hands
/// it back for a write: moved onto the oriented canvas and back. The two
/// remaps are not exact inverses in floating point, so an unedited mask only
/// compares equal to its on-disk text through the same round trip.
pub(crate) fn as_loaded(mask: Mask, orientation: Option<u16>) -> Mask {
    let Some(orientation @ 2..=8) = orientation else {
        return mask;
    };
    let mut frame = DevelopSettings {
        masks: vec![mask],
        ..DevelopSettings::default()
    };
    redlnx_common::sensor_geometry::orient_sensor_geometry(&mut frame, orientation);
    redlnx_common::sensor_geometry::sensor_frame_geometry(&mut frame, orientation);
    frame.masks.pop().expect("one mask in, one out")
}

pub(crate) fn is_high_fidelity_mask(mask: &Mask) -> bool {
    matches!(
        mask,
        Mask::Sky(_) | Mask::Subject(_) | Mask::Background(_) | Mask::Radial(_) | Mask::Linear(_)
    )
}

pub(crate) fn mask_item_with_id(mask: &Mask) -> (Option<String>, String) {
    match mask {
        Mask::Sky(mask) => (Some(mask.id.clone()), encode_sky_mask(mask)),
        Mask::Subject(mask) => (Some(mask.id.clone()), encode_subject_mask(mask)),
        Mask::Background(mask) => (Some(mask.id.clone()), encode_background_mask(mask)),
        Mask::Radial(mask) => (Some(mask.id.clone()), encode_radial_mask(mask)),
        Mask::Linear(mask) => (Some(mask.id.clone()), encode_linear_mask(mask)),
        Mask::Brush(mask) => (Some(mask.id.clone()), encode_brush_mask(mask)),
        Mask::Range(mask) => (Some(mask.id.clone()), encode_range_mask(mask)),
        Mask::DepthRange(mask) => (Some(mask.id.clone()), encode_depth_range_mask(mask)),
        Mask::Combined(mask) => (Some(mask.id.clone()), encode_combined_mask(mask)),
    }
}

pub(crate) fn extract_mask_items(content: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut search_from = 0usize;

    while let Some(block_start_rel) = content[search_from..].find("<crs:Mask>") {
        let block_start = search_from + block_start_rel;
        let inner_start = block_start + "<crs:Mask>".len();
        let Some(block_end_rel) = content[inner_start..].find("</crs:Mask>") else {
            break;
        };
        let block = &content[inner_start..inner_start + block_end_rel];
        search_from = inner_start + block_end_rel + "</crs:Mask>".len();

        let mut cursor = 0usize;
        while let Some(li_start_rel) = block[cursor..].find("<rdf:li>") {
            let li_start = cursor + li_start_rel;
            let Some(li_end) = find_matching_wrapped_rdf_li_end(block, li_start) else {
                break;
            };
            let li_end_with_close = li_end + "</rdf:li>".len();
            items.push(block[li_start..li_end_with_close].trim().to_string());
            cursor = li_end_with_close;
        }
    }

    items
}

pub(crate) fn find_matching_wrapped_rdf_li_end(block: &str, outer_start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut cursor = outer_start;

    while cursor < block.len() {
        let remainder = &block[cursor..];
        if remainder.starts_with("<rdf:li>") {
            depth += 1;
            cursor += "<rdf:li>".len();
            continue;
        }
        if remainder.starts_with("</rdf:li>") {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(cursor);
            }
            cursor += "</rdf:li>".len();
            continue;
        }
        cursor += remainder.chars().next()?.len_utf8();
    }

    None
}

pub(crate) fn strip_mask_blocks(content: &str) -> String {
    let mut out = content.to_string();
    while let Some(start) = out.find("<crs:Mask>") {
        let Some(end_rel) = out[start..].find("</crs:Mask>") else {
            break;
        };
        let end = start + end_rel + "</crs:Mask>".len();
        out.replace_range(start..end, "");
    }
    out
}

/// An attribute of an on-disk item, unescaped as the parser reads it.
pub(crate) fn extract_attr_from_fragment(fragment: &str, key: &str) -> Option<String> {
    crate::xmp_parser::masks::text_value(fragment, key)
}

fn flat_mask_block(items: &[String]) -> String {
    format!(
        "<crs:Mask>\n     <rdf:Seq>\n{}\n     </rdf:Seq>\n    </crs:Mask>",
        items.join("\n")
    )
}

/// The masks of a new sidecar: those `MaskGroupBasedCorrections` can hold,
/// then RedLnx's flat `<crs:Mask>` block for the rest.
pub(crate) fn encode_mask_blocks(adj: &DevelopSettings) -> String {
    if !has_local_masks(adj) {
        return String::new();
    }
    let mut corrections = Vec::new();
    let mut flat = Vec::new();
    for mask in payload_masks(adj) {
        match super::mask_groups::encode_group_correction(&mask) {
            Some(correction) => corrections.push(correction),
            None => flat.push(mask_item_with_id(&mask).1),
        }
    }
    let mut blocks = Vec::new();
    if !corrections.is_empty() {
        blocks.push(super::mask_groups::group_block(&corrections));
    }
    if !flat.is_empty() {
        blocks.push(flat_mask_block(&flat));
    }
    blocks.join("\n      ")
}

pub(crate) fn encode_mask_item(
    attrs: Vec<(&'static str, String)>,
    child_blocks: Vec<String>,
) -> String {
    let joined = attrs
        .into_iter()
        .map(|(key, value)| format!(r#"{key}="{}""#, escape_xml_attr(&value)))
        .collect::<Vec<_>>()
        .join(" ");
    if child_blocks.is_empty() {
        format!("      <rdf:li><rdf:Description {joined} /></rdf:li>")
    } else {
        format!(
            "      <rdf:li><rdf:Description {joined}>\n{}\n       </rdf:Description></rdf:li>",
            child_blocks.join("\n")
        )
    }
}

/// Encode the scalar sliders as `crs:Local*` (scaled) via the shared codec
/// table (`redlnx_common::mask_codec`).
pub(crate) fn encode_mask_adjustment_attrs(
    adjustments: &MaskAdjustments,
) -> Vec<(&'static str, String)> {
    let mut attrs = redlnx_common::mask_codec::encode_mask_adjustment_values(adjustments);
    if adjustments
        .point_colors
        .as_ref()
        .is_some_and(|payload| payload.translated)
    {
        attrs.push(("redlnx:LocalPointColorsTranslated", "True".to_string()));
    }
    attrs
}

pub(crate) fn encode_mask_adjustment_blocks(adjustments: &MaskAdjustments) -> Vec<String> {
    let mut blocks = Vec::new();
    if let Some(payload) = &adjustments.point_colors {
        if !payload.entries.is_empty() {
            blocks.push(build_sequence_block(
                "LocalPointColors",
                &super::tone_curve::crs_point_color_entries(&payload.entries),
            ));
        }
        if !payload.variances.is_empty() {
            let variance_values = payload
                .variances
                .iter()
                .map(|value| format!("{:.6}", value))
                .collect::<Vec<_>>();
            blocks.push(build_sequence_block("LocalColorVariance", &variance_values));
        }
    }
    if let Some(curves) = &adjustments.curves {
        if !curves.main.is_empty() {
            blocks.push(build_sequence_block("MainCurve", &curves.main));
        }
        if !curves.red.is_empty() {
            blocks.push(build_sequence_block("RedCurve", &curves.red));
        }
        if !curves.green.is_empty() {
            blocks.push(build_sequence_block("GreenCurve", &curves.green));
        }
        if !curves.blue.is_empty() {
            blocks.push(build_sequence_block("BlueCurve", &curves.blue));
        }
    }
    let native_samples = adjustments
        .native_point_colors
        .iter()
        .filter_map(|sample| serde_json::to_string(sample).ok())
        .collect::<Vec<_>>();
    if !native_samples.is_empty() {
        blocks.push(build_prefixed_sequence_block(
            "redlnx:NativePointColors",
            &native_samples,
        ));
    }
    if let Some(skin_match) = adjustments
        .skin_match
        .as_ref()
        .and_then(|skin_match| serde_json::to_string(skin_match).ok())
    {
        blocks.push(build_prefixed_sequence_block(
            "redlnx:SkinMatch",
            &[skin_match],
        ));
    }
    if adjustments.retouch {
        blocks.push(build_prefixed_sequence_block(
            "redlnx:Retouch",
            &["True".to_string()],
        ));
    }
    blocks
}

/// `crs:Feather` keeps the legacy unit (a radius on the model raster) that the
/// parser folds back into the selection feather.
pub(crate) fn legacy_feather(adjustments: &MaskAdjustments, raster_short_side: f32) -> String {
    format!(
        "{:.2}",
        adjustments
            .selection_refinement
            .legacy_feather_px(raster_short_side)
    )
}

pub(crate) fn encode_sky_mask(mask: &SkyMask) -> String {
    // The `crs:` AI-mask shape (see `classify_crs_image_mask`): Select Sky, or
    // the Landscape category of the region.
    let mut attrs = vec![
        ("crs:What", "Mask/Image".to_string()),
        (
            "crs:MaskSubType",
            if mask.region.is_sky() { "2" } else { "0" }.to_string(),
        ),
    ];
    if !mask.region.is_sky() {
        attrs.push((
            "crs:MaskSubCategoryID",
            mask.region.crs_category().to_string(),
        ));
    }
    attrs.extend([
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskActive", mask.enabled.to_string()),
        ("crs:MaskInverted", mask.invert.to_string()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        (
            "crs:Feather",
            legacy_feather(&mask.adjustments, LEGACY_SKY_RASTER_SHORT_SIDE),
        ),
        ("crs:MaskFlow", format!("{:.2}", mask.density)),
        ("crs:IncludeHorizon", bool_to_xmp(mask.include_horizon)),
        ("crs:HorizonBlend", format!("{:.2}", mask.horizon_blend)),
        ("crs:Invert", bool_to_xmp(mask.invert)),
    ]);
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, encode_mask_adjustment_blocks(&mask.adjustments))
}

pub(crate) fn encode_subject_mask(mask: &SubjectMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Subject".to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        (
            "crs:Feather",
            legacy_feather(&mask.adjustments, LEGACY_SUBJECT_RASTER_SHORT_SIDE),
        ),
        ("crs:MaskFlow", format!("{:.2}", mask.density)),
        ("crs:Invert", bool_to_xmp(mask.invert)),
        ("crs:AllPeople", bool_to_xmp(mask.people_options.all_people)),
        ("crs:Face", bool_to_xmp(mask.people_options.face)),
        ("crs:Eyes", bool_to_xmp(mask.people_options.eyes)),
        ("crs:EyeBrows", bool_to_xmp(mask.people_options.eyebrows)),
        ("crs:Nose", bool_to_xmp(mask.people_options.nose)),
        ("crs:Mouth", bool_to_xmp(mask.people_options.mouth)),
        ("crs:Hair", bool_to_xmp(mask.people_options.hair)),
        ("crs:Skin", bool_to_xmp(mask.people_options.skin)),
        ("crs:Clothing", bool_to_xmp(mask.people_options.clothing)),
    ];
    if mask.people_options.person_index.is_some() || mask.people_options.confidence_threshold != 0.7
    {
        // The item-local declaration also works when a merged sidecar uses
        // the legacy lens URI for the outer redlnx prefix.
        attrs.push(("xmlns:redlnx", super::REDLNX_NATIVE_NS.to_string()));
        if let Some(index) = mask.people_options.person_index {
            attrs.push(("redlnx:PersonIndex", index.to_string()));
        }
        if mask.people_options.confidence_threshold != 0.7 {
            attrs.push((
                "redlnx:ConfidenceThreshold",
                mask.people_options.confidence_threshold.to_string(),
            ));
        }
    }
    // What the selection is of: without it the item reads as the main subject.
    if let Some(reference) = &mask.people_options.reference {
        if let Some(point) = reference.point {
            attrs.push(("crs:ReferencePoint", format!("{} {}", point[0], point[1])));
        }
        if let Some([left, top, right, bottom]) = reference.bounds {
            attrs.push(("xmlns:redlnx", super::REDLNX_NATIVE_NS.to_string()));
            attrs.push((
                "redlnx:ReferenceBounds",
                format!("{left} {top} {right} {bottom}"),
            ));
        }
    }
    let mut blocks = encode_mask_adjustment_blocks(&mask.adjustments);
    match &mask.selection {
        SubjectSelection::Subject => {}
        SubjectSelection::People => {
            attrs.push(("xmlns:redlnx", super::REDLNX_NATIVE_NS.to_string()));
            attrs.push(("redlnx:Selection", "People".to_string()));
        }
        SubjectSelection::Object(prompt) => blocks.push(gesture_block(prompt)),
    }
    // One namespace declaration an item, however many of the above asked.
    let mut declared = false;
    attrs.retain(|(key, _)| {
        let again = *key == "xmlns:redlnx" && declared;
        declared |= *key == "xmlns:redlnx";
        !again
    });
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, blocks)
}

pub(crate) fn encode_background_mask(mask: &BackgroundMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Mask/Image".to_string()),
        ("crs:MaskSubType", "0".to_string()),
        ("crs:MaskSubCategoryID", CRS_BACKGROUND_CATEGORY.to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskActive", mask.enabled.to_string()),
        ("crs:MaskInverted", mask.invert.to_string()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        (
            "crs:Feather",
            legacy_feather(&mask.adjustments, LEGACY_SUBJECT_RASTER_SHORT_SIDE),
        ),
        ("crs:MaskFlow", format!("{:.2}", mask.density)),
    ];
    if let Some(linked) = &mask.linked_subject_id {
        attrs.push(("crs:LinkedSubjectMaskID", linked.clone()));
    }
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, encode_mask_adjustment_blocks(&mask.adjustments))
}

pub(crate) fn encode_radial_mask(mask: &RadialMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Radial".to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        ("crs:RadialCenterX", format!("{:.4}", mask.center_x)),
        ("crs:RadialCenterY", format!("{:.4}", mask.center_y)),
        ("crs:RadialRadius", format!("{:.4}", mask.radius)),
        ("crs:RadialFeather", format!("{:.4}", mask.feather)),
        ("crs:RadialAngle", format!("{:.2}", mask.angle)),
        ("crs:RadialAspect", format!("{:.4}", mask.aspect_ratio)),
        ("crs:Invert", bool_to_xmp(mask.invert)),
    ];
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, encode_mask_adjustment_blocks(&mask.adjustments))
}

pub(crate) fn encode_linear_mask(mask: &LinearMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Linear Gradient".to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        ("crs:GradientStartX", format!("{:.4}", mask.start_x)),
        ("crs:GradientStartY", format!("{:.4}", mask.start_y)),
        ("crs:GradientEndX", format!("{:.4}", mask.end_x)),
        ("crs:GradientEndY", format!("{:.4}", mask.end_y)),
        ("crs:GradientWidth", format!("{:.4}", mask.width)),
        ("crs:GradientAngle", format!("{:.2}", mask.angle)),
        ("crs:Invert", bool_to_xmp(mask.invert)),
    ];
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, encode_mask_adjustment_blocks(&mask.adjustments))
}

pub(crate) fn encode_brush_mask(mask: &BrushMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Brush".to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        ("crs:MaskFlow", format!("{:.2}", mask.density)),
        ("crs:AutoMask", bool_to_xmp(mask.auto_mask)),
    ];
    if mask.density != 100.0 {
        attrs.push(("xmlns:redlnx", super::REDLNX_NATIVE_NS.to_string()));
        attrs.push(("redlnx:MaskFlow", format!("{:.2}", mask.density)));
    }
    if !mask.strokes.is_empty() && mask.strokes.iter().all(|stroke| stroke.eraser) {
        attrs.push(("crs:MaskBlendMode", "1".to_string()));
    }
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    let mut blocks = encode_mask_adjustment_blocks(&mask.adjustments);
    if let Some(strokes) = encode_brush_strokes_block(&mask.strokes) {
        blocks.push(strokes);
    }
    encode_mask_item(attrs, blocks)
}

/// Brush strokes as the `<crs:Masks>` paint sequence `parse_brush_mask` reads
/// back: one `Mask/Paint` item per stroke — `crs:Radius` = size, `crs:Flow` =
/// flow/100, `crs:CenterWeight` = feather/100 — with the polyline as `M/d x y`
/// dab commands. Pressure and timestamp have no dab representation in this
/// grammar and re-parse at their defaults (1.0 / dab index).
fn encode_brush_strokes_block(strokes: &[BrushStroke]) -> Option<String> {
    if strokes.is_empty() {
        return None;
    }
    let items = strokes
        .iter()
        .map(|stroke| {
            let dabs = stroke
                .points
                .iter()
                .enumerate()
                .map(|(index, point)| {
                    let command = if index == 0 { "M" } else { "d" };
                    format!(
                        "           <rdf:li>{command} {:.6} {:.6}</rdf:li>",
                        point.x, point.y
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "        <rdf:li><rdf:Description crs:What=\"Mask/Paint\" crs:MaskBlendMode=\"{}\" crs:Radius=\"{:.6}\" crs:Flow=\"{:.6}\" crs:CenterWeight=\"{:.6}\">\n         <crs:Dabs>\n          <rdf:Seq>\n{dabs}\n          </rdf:Seq>\n         </crs:Dabs>\n        </rdf:Description></rdf:li>",
                i32::from(stroke.eraser),
                stroke.size,
                stroke.flow / 100.0,
                stroke.feather / 100.0,
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "<crs:Masks>\n       <rdf:Seq>\n{items}\n       </rdf:Seq>\n      </crs:Masks>"
    ))
}

pub(crate) fn encode_depth_range_mask(mask: &DepthRangeMask) -> String {
    let mut attrs = vec![
        ("crs:What", "Luminance Range".to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
        ("crs:Type", "2".to_string()),
        (
            "crs:LuminanceRangeMin",
            format!("{:.4}", mask.near.clamp(0.0, 1.0) * 100.0),
        ),
        (
            "crs:LuminanceRangeMax",
            format!("{:.4}", mask.far.clamp(0.0, 1.0) * 100.0),
        ),
        (
            "crs:LuminanceRangeFeather",
            format!("{:.4}", mask.feather.clamp(0.0, 1.0) * 100.0),
        ),
        ("crs:LuminanceDepthSampleInfo", mask.depth_ref.clone()),
    ];
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    encode_mask_item(attrs, encode_mask_adjustment_blocks(&mask.adjustments))
}

/// What a range mask selects that `crs:` has no field for, where it differs
/// from what the parser assumes without it.
pub(crate) fn redlnx_range_attrs(mask: &RangeMask) -> Vec<(&'static str, String)> {
    let mut attrs = Vec::new();
    let (color, assumed) = (&mask.color_range, ColorRange::default());
    if color.enabled {
        let [r, g, b] = color.sampled_color;
        if color.sampled_color != assumed.sampled_color {
            attrs.push(("redlnx:SampledColor", format!("{r} {g} {b}")));
        }
        for (key, value, default) in [
            ("redlnx:HueCenter", color.hue_center, assumed.hue_center),
            ("redlnx:HueWidth", color.hue_width, assumed.hue_width),
            ("redlnx:HueFeather", color.hue_feather, assumed.hue_feather),
            ("redlnx:SatMin", color.sat_min, assumed.sat_min),
            ("redlnx:SatMax", color.sat_max, assumed.sat_max),
            ("redlnx:SatFeather", color.sat_feather, assumed.sat_feather),
        ] {
            if value != default {
                attrs.push((key, value.to_string()));
            }
        }
    }
    let assumed = RangeMask::default();
    for (key, value, default) in [
        ("redlnx:Smoothness", mask.smoothness, assumed.smoothness),
        ("redlnx:Refinement", mask.refinement, assumed.refinement),
    ] {
        if value != default {
            attrs.push((key, value.to_string()));
        }
    }
    if !attrs.is_empty() {
        attrs.insert(0, ("xmlns:redlnx", super::REDLNX_NATIVE_NS.to_string()));
    }
    attrs
}

pub(crate) fn encode_range_mask(mask: &RangeMask) -> String {
    let color = &mask.color_range;
    let luma = &mask.luminance_range;
    let what = if luma.enabled {
        "Luminance Range"
    } else if color.enabled {
        "Color Range"
    } else {
        "Range"
    };
    let mut attrs = vec![
        ("crs:What", what.to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
    ];
    // `crs:` type id: the preserved raw payload wins; in-app masks derive
    // it (1 = color, 2 = luminance) so `parse_range_mask` re-enables the same
    // sub-range.
    let type_id = mask.raw.type_id.or(if color.enabled {
        Some(1)
    } else if luma.enabled {
        Some(2)
    } else {
        None
    });
    if let Some(type_id) = type_id {
        attrs.push(("crs:Type", type_id.to_string()));
    }
    if let Some(version) = mask.raw.version {
        attrs.push(("crs:Version", version.to_string()));
    }
    if let Some(sample_type) = luma.sample_type.or(color.sample_type) {
        attrs.push(("crs:SampleType", sample_type.to_string()));
    }
    // One inversion flag in the grammar (`crs:Invert`), assigned to both
    // sub-ranges on parse.
    if (luma.enabled && luma.invert) || (color.enabled && color.invert) {
        attrs.push(("crs:Invert", bool_to_xmp(true)));
    }
    if color.enabled {
        attrs.push(("crs:ColorAmount", format!("{:.6}", color.color_amount)));
    }
    if luma.enabled {
        attrs.push(("crs:LuminanceRangeMin", format!("{:.2}", luma.min)));
        attrs.push(("crs:LuminanceRangeMax", format!("{:.2}", luma.max)));
        attrs.push(("crs:LuminanceRangeFeather", format!("{:.2}", luma.feather)));
        // The raw quad wins on parse (`crs:LumRange` beats the flat trio), so
        // it is kept verbatim.
        if let Some(raw) = &luma.raw_range {
            attrs.push(("crs:LumRange", raw.clone()));
        }
        if let Some(depth) = &luma.depth_sample_info {
            attrs.push(("crs:LuminanceDepthSampleInfo", depth.clone()));
        }
    }
    attrs.extend(redlnx_range_attrs(mask));
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    let mut blocks = encode_mask_adjustment_blocks(&mask.adjustments);
    if color.enabled && !color.point_models.is_empty() {
        blocks.push(build_sequence_block("PointModels", &color.point_models));
    }
    if let Some(map_info) = &mask.raw.map_info {
        blocks.push(encode_range_mask_map_info_block(map_info));
    }
    encode_mask_item(attrs, blocks)
}

/// The global `crs:RangeMaskMapInfo` payload in the shape
/// `parse_range_mask_map_info` reads back (attribute quads on an inner
/// `rdf:Description`, `crs:LumEq` as a sequence).
fn encode_range_mask_map_info_block(info: &RangeMaskMapInfo) -> String {
    let mut attrs = Vec::new();
    for (key, value) in [
        ("crs:RGBMin", &info.rgb_min),
        ("crs:RGBMax", &info.rgb_max),
        ("crs:LabMin", &info.lab_min),
        ("crs:LabMax", &info.lab_max),
    ] {
        if let Some(value) = value {
            attrs.push(format!(r#"{key}="{}""#, escape_xml_attr(value)));
        }
    }
    let lum_eq = if info.lum_eq.is_empty() {
        String::new()
    } else {
        format!("\n  {}", build_sequence_block("LumEq", &info.lum_eq))
    };
    format!(
        "<crs:RangeMaskMapInfo>\n <rdf:Description {}>{lum_eq}\n </rdf:Description>\n</crs:RangeMaskMapInfo>",
        attrs.join(" ")
    )
}

pub(crate) fn encode_combined_mask(mask: &CombinedMask) -> String {
    let what = match mask.mode {
        MaskCombinationMode::Intersect => "Combined Intersect",
        MaskCombinationMode::Add => "Combined Add",
        MaskCombinationMode::Subtract => "Combined Subtract",
        MaskCombinationMode::Overlap => "Combined Overlap",
    };
    let mut attrs = vec![
        ("crs:What", what.to_string()),
        ("crs:MaskID", mask.id.clone()),
        ("crs:MaskName", mask.name.clone()),
        ("crs:MaskValue", bool_to_xmp(mask.enabled)),
    ];
    attrs.extend(encode_mask_adjustment_attrs(&mask.adjustments));
    let mut blocks = encode_mask_adjustment_blocks(&mask.adjustments);
    let components = mask
        .components
        .iter()
        .map(|component| mask_item_with_id(component).1)
        .collect::<Vec<_>>()
        .join("\n");
    blocks.push(format!(
        "<crs:Masks>\n       <rdf:Seq>\n{components}\n       </rdf:Seq>\n      </crs:Masks>"
    ));
    encode_mask_item(attrs, blocks)
}

/// The `crs:Mask` items on disk, keyed by `crs:MaskID`. Only these are
/// rewritable: an id living solely in `MaskGroupBasedCorrections` — a block the
/// merge never rewrites — would be duplicated, not replaced, by emitting a
/// second copy of the mask into the flat block.
fn disk_mask_items_by_id(content: &str) -> std::collections::HashMap<String, String> {
    let mut items = std::collections::HashMap::new();
    for item in extract_mask_items(content) {
        let Some(id) = extract_attr_from_fragment(&item, "crs:MaskID") else {
            continue;
        };
        items.entry(id).or_insert(item);
    }
    items
}

/// Read one on-disk mask item back the way the app received it at load: the
/// `<rdf:li>` wrapper off (the parser's own item shape) and the document-level
/// `RangeMaskMapInfo` folded in, which `parse_xmp_content` applies after
/// parsing. Skipping that second step would make an untouched range mask
/// compare unequal to itself.
fn parse_disk_mask_item(content: &str, item: &str) -> Option<Mask> {
    let inner = item.strip_prefix("<rdf:li>")?.strip_suffix("</rdf:li>")?;
    let mut parsed = [crate::xmp_parser::masks::parse_single_mask(inner)?];
    crate::xmp_parser::masks::apply_range_mask_map_info(content, &mut parsed);
    let [mask] = parsed;
    Some(mask)
}

/// The flat `<crs:Mask>` block after a merge: `flat` holds the payload masks
/// corrections cannot carry; `moved` the ids that live elsewhere (a
/// correction, or a correction an older writer had copied here).
///
/// For mask types the merge otherwise preserves verbatim (outside
/// [`is_high_fidelity_mask`]), the payload owns an on-disk id only when the
/// in-app mask differs from what that item parses back to: equal means no
/// in-app edit, and the text stays byte-for-byte. Presence in the payload
/// cannot decide, since masks parsed from the sidecar sit there too. An item
/// that does not parse back is never claimed; a mask whose id has no item
/// here is appended.
pub(crate) fn upsert_flat_block(
    content: &str,
    flat: &[Mask],
    moved: &std::collections::HashSet<String>,
    orientation: Option<u16>,
) -> String {
    let disk_items = extract_mask_items(content);
    let disk_by_id = disk_mask_items_by_id(content);
    let mut owned = Vec::new();
    let mut appended = Vec::new();
    for mask in flat {
        let encoded = mask_item_with_id(mask).1;
        let id = mask_id(mask);
        match disk_by_id.get(id) {
            _ if is_high_fidelity_mask(mask) => owned.push((id, encoded)),
            Some(on_disk) => {
                // Unedited is what this writer would write the same.
                let unedited = parse_disk_mask_item(content, on_disk).is_none_or(|parsed| {
                    mask_item_with_id(&as_loaded(parsed, orientation)).1 == encoded
                });
                if !unedited {
                    owned.push((id, encoded));
                }
            }
            None => appended.push(encoded),
        }
    }

    let mut items = disk_items
        .iter()
        .filter(|item| {
            extract_attr_from_fragment(item, "crs:MaskID").is_none_or(|id| {
                !moved.contains(&id) && owned.iter().all(|(owned, _)| *owned != id)
            })
        })
        .cloned()
        .collect::<Vec<_>>();
    items.extend(owned.into_iter().map(|(_, item)| item));
    items.extend(appended);
    if items == disk_items {
        return content.to_string();
    }

    let mut out = strip_mask_blocks(content);
    if items.is_empty() {
        return out;
    }
    if let Some(insert_pos) = description_close_tag_position(&out) {
        out.insert_str(insert_pos, &format!("\n    {}\n", flat_mask_block(&items)));
    }
    out
}
