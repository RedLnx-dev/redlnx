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

//! Masks written as `crs:MaskGroupBasedCorrections` corrections and their
//! merge into an existing sidecar.
//!
//! One top-level mask is one correction: `CorrectionSyncID` is the mask id,
//! the correction carries the sliders, and its `CorrectionMasks` items use the
//! vocabulary the parser reads (`Mask/Image`, `Mask/CircularGradient`,
//! `Mask/Gradient`, `Mask/Paint`, `Mask/RangeMask`). A mask that vocabulary
//! cannot express stays in the flat `<crs:Mask>` block.

use super::{
    REDLNX_NATIVE_NS,
    document::*,
    format::*,
    masks::{
        as_loaded, encode_mask_adjustment_attrs, encode_mask_adjustment_blocks, encode_mask_item,
        legacy_feather, payload_masks, redlnx_range_attrs, upsert_flat_block,
    },
};
use crate::xmp_parser::masks::{
    apply_range_mask_map_info, correction_spans, parse_correction, shadowed_flat_ids,
};
use redlnx_common::{
    DevelopSettings,
    mask_codec::{
        CRS_BACKGROUND_CATEGORY, MASK_ADJUSTMENT_FIELDS, crs_people_parts, mask_adjustments,
        mask_id, same_person_parts,
    },
    masking::{
        CombinedMask, LEGACY_SKY_FEATHER_PX, LEGACY_SKY_RASTER_SHORT_SIDE,
        LEGACY_SUBJECT_FEATHER_PX, LEGACY_SUBJECT_RASTER_SHORT_SIDE, Mask, MaskAdjustments,
        MaskCombinationMode, MaskSelectionRefinement, ObjectPrompt, PeopleMaskOptions,
        SubjectSelection,
    },
};
use std::{collections::HashSet, ops::Range};

const GROUP_BLOCK: &str = "crs:MaskGroupBasedCorrections";

pub(crate) fn group_block(corrections: &[String]) -> String {
    format!(
        "<{GROUP_BLOCK}>\n    <rdf:Seq>\n{}\n    </rdf:Seq>\n   </{GROUP_BLOCK}>",
        corrections.join("\n")
    )
}

/// How an item joins the items before it, and its own switch.
#[derive(Clone, Copy)]
struct Join {
    subtract: bool,
    active: bool,
}

/// How closely a mask must fit the `crs:` vocabulary.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    /// A mask without a correction on disk: only what reads back as it.
    New,
    /// A mask its correction already holds: written back the way it was
    /// read, even where the parser's reading of its values is lossy.
    OnDisk,
}

fn item_attrs(
    what: &str,
    name: &str,
    join: Join,
    inverted: bool,
    id: &str,
) -> Vec<(&'static str, String)> {
    vec![
        ("crs:What", what.to_string()),
        ("crs:MaskActive", join.active.to_string()),
        ("crs:MaskName", name.to_string()),
        ("crs:MaskBlendMode", u8::from(join.subtract).to_string()),
        ("crs:MaskInverted", inverted.to_string()),
        ("crs:MaskSyncID", id.to_string()),
        ("crs:MaskValue", "1".to_string()),
        ("crs:MaskVersion", "1".to_string()),
    ]
}

/// What only RedLnx reads on an AI item, where it differs from what the
/// parser assumes without it.
fn redlnx_item_extras(
    adjustments: &MaskAdjustments,
    density: f32,
    assumed_feather_px: f32,
    raster_short_side: f32,
) -> Vec<(&'static str, String)> {
    let mut extras = Vec::new();
    let assumed = MaskSelectionRefinement::default()
        .with_legacy_feather(assumed_feather_px, raster_short_side);
    if adjustments.selection_refinement != assumed {
        extras.push((
            "redlnx:Feather",
            legacy_feather(adjustments, raster_short_side),
        ));
    }
    if density != 100.0 {
        extras.push(("redlnx:MaskFlow", format!("{density:.2}")));
    }
    extras
}

fn point_attr([x, y]: [f32; 2]) -> String {
    format!("{x} {y}")
}

/// The one person a RedLnx People item names: `InstanceIDs` index
/// `InstanceBounds`.
fn person_instance_blocks([left, top, right, bottom]: [f32; 4]) -> Vec<String> {
    vec![
        "<crs:InstanceIDs>\n         <rdf:Seq>\n          <rdf:li crs:InstanceID=\"0\"/>\n         </rdf:Seq>\n        </crs:InstanceIDs>".to_string(),
        format!(
            "<crs:InstanceBounds>\n         <rdf:Seq>\n          <rdf:li crs:Top=\"{top}\" crs:Left=\"{left}\" crs:Bottom=\"{bottom}\" crs:Right=\"{right}\"/>\n         </rdf:Seq>\n        </crs:InstanceBounds>"
        ),
    ]
}

/// An Objects item's brush gesture: its radius, then its dab centres.
pub(crate) fn gesture_block(prompt: &ObjectPrompt) -> String {
    let dabs = std::iter::once(format!("r {}", prompt.radius))
        .chain(prompt.points.iter().map(|[x, y]| format!("d {x} {y}")))
        .map(|dab| format!("              <rdf:li>{dab}</rdf:li>"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "<crs:Gesture>\n          <rdf:Seq>\n           <rdf:li>\n            <rdf:Description crs:What=\"Mask/Paint\" crs:MaskActive=\"true\" crs:MaskBlendMode=\"0\" crs:MaskInverted=\"false\" crs:MaskValue=\"1\" crs:Radius=\"0\" crs:Flow=\"1\" crs:CenterWeight=\"0\" crs:BrushGestureInterpretation=\"0\">\n             <crs:Dabs>\n              <rdf:Seq>\n{dabs}\n              </rdf:Seq>\n             </crs:Dabs>\n            </rdf:Description>\n           </rdf:li>\n          </rdf:Seq>\n         </crs:Gesture>"
    )
}

fn dabs_block(points: impl Iterator<Item = [f32; 2]>) -> String {
    let dabs = points
        .map(|[x, y]| format!("          <rdf:li>d {x} {y}</rdf:li>"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("<crs:Dabs>\n         <rdf:Seq>\n{dabs}\n         </rdf:Seq>\n        </crs:Dabs>")
}

/// The `CorrectionMasks` items of one mask that is not a fold, or `None` when
/// the `crs:` vocabulary cannot express it.
fn leaf_items(mask: &Mask, join: Join, fit: Fit, out: &mut Vec<String>) -> Option<()> {
    match mask {
        Mask::Sky(sky) => {
            let mut attrs = item_attrs("Mask/Image", &sky.name, join, sky.invert, &sky.id);
            if sky.region.is_sky() {
                attrs.push(("crs:MaskSubType", "2".to_string()));
            } else {
                attrs.push(("crs:MaskSubType", "0".to_string()));
                attrs.push((
                    "crs:MaskSubCategoryID",
                    sky.region.crs_category().to_string(),
                ));
            }
            attrs.extend(redlnx_item_extras(
                &sky.adjustments,
                sky.density,
                LEGACY_SKY_FEATHER_PX,
                LEGACY_SKY_RASTER_SHORT_SIDE,
            ));
            if !sky.include_horizon {
                attrs.push(("redlnx:IncludeHorizon", bool_to_xmp(false)));
            }
            if sky.horizon_blend != 50.0 {
                attrs.push(("redlnx:HorizonBlend", format!("{:.2}", sky.horizon_blend)));
            }
            out.push(encode_mask_item(attrs, Vec::new()));
        }
        Mask::Background(background) => {
            let mut attrs = item_attrs(
                "Mask/Image",
                &background.name,
                join,
                background.invert,
                &background.id,
            );
            attrs.push(("crs:MaskSubType", "0".to_string()));
            attrs.push(("crs:MaskSubCategoryID", CRS_BACKGROUND_CATEGORY.to_string()));
            attrs.extend(redlnx_item_extras(
                &background.adjustments,
                background.density,
                LEGACY_SUBJECT_FEATHER_PX,
                LEGACY_SUBJECT_RASTER_SHORT_SIDE,
            ));
            if let Some(linked) = &background.linked_subject_id {
                attrs.push(("redlnx:LinkedSubjectMaskID", linked.clone()));
            }
            out.push(encode_mask_item(attrs, Vec::new()));
        }
        Mask::Subject(subject) => {
            let extras = redlnx_item_extras(
                &subject.adjustments,
                subject.density,
                LEGACY_SUBJECT_FEATHER_PX,
                LEGACY_SUBJECT_RASTER_SHORT_SIDE,
            );
            let options = &subject.people_options;
            let reference = options.reference.as_ref();
            // Which person a whole person or a part is, for RedLnx's own
            // reading; other readers find them by the reference point.
            let item = |subtype: i32, id: &str| {
                let mut attrs = item_attrs("Mask/Image", &subject.name, join, subject.invert, id);
                attrs.push(("crs:MaskSubType", subtype.to_string()));
                if subtype != 1
                    && let Some(index) = options.person_index
                {
                    attrs.push(("redlnx:PersonIndex", index.to_string()));
                }
                attrs
            };
            match &subject.selection {
                SubjectSelection::Subject => {
                    // A click selection or legacy face parts draw from their own
                    // raster, and a `crs:` subject item reads no options.
                    let plain = PeopleMaskOptions {
                        reference: options.reference.clone(),
                        ..PeopleMaskOptions::default()
                    };
                    if subject.owns_raster()
                        || *options != plain
                        || reference.is_some_and(|reference| reference.bounds.is_some())
                    {
                        return None;
                    }
                    let mut attrs = item(1, &subject.id);
                    if let Some(point) = reference.and_then(|reference| reference.point) {
                        attrs.push(("crs:ReferencePoint", point_attr(point)));
                    }
                    attrs.extend(extras);
                    out.push(encode_mask_item(attrs, Vec::new()));
                }
                SubjectSelection::People => {
                    let reference = reference?;
                    let point = reference.point.or_else(|| {
                        reference.bounds.map(|[left, top, right, bottom]| {
                            [(left + right) / 2.0, (top + bottom) / 2.0]
                        })
                    })?;
                    let parts = crs_people_parts(options);
                    // The inverse of a union is not the union of the inverses.
                    if parts.is_empty() || (subject.invert && parts.len() > 1) {
                        return None;
                    }
                    let instances = reference
                        .bounds
                        .map(person_instance_blocks)
                        .unwrap_or_default();
                    for (index, (subtype, category)) in parts.into_iter().enumerate() {
                        let id = if index == 0 {
                            subject.id.clone()
                        } else {
                            format!("{}/{index}", subject.id)
                        };
                        let mut attrs = item(subtype, &id);
                        attrs.push(("crs:MaskSubCategoryID", category.to_string()));
                        attrs.push(("crs:ReferencePoint", point_attr(point)));
                        attrs.extend(extras.iter().cloned());
                        out.push(encode_mask_item(attrs, instances.clone()));
                    }
                }
                SubjectSelection::Object(prompt) => {
                    let point = reference
                        .and_then(|reference| reference.point)
                        .or_else(|| prompt.points.first().copied())?;
                    let mut attrs = item(0, &subject.id);
                    attrs.push(("crs:ReferencePoint", point_attr(point)));
                    attrs.extend(extras);
                    out.push(encode_mask_item(attrs, vec![gesture_block(prompt)]));
                }
            }
        }
        Mask::Radial(radial) => {
            // A feather this small reads back as a fraction, not a percentage.
            if fit == Fit::New && radial.feather > 0.0 && radial.feather * 100.0 <= 1.0 {
                return None;
            }
            let aspect = if radial.aspect_ratio > f32::EPSILON {
                radial.aspect_ratio
            } else {
                1.0
            };
            let (rx, ry) = if aspect >= 1.0 {
                (radial.radius, radial.radius / aspect)
            } else {
                (radial.radius * aspect, radial.radius)
            };
            let mut attrs = item_attrs(
                "Mask/CircularGradient",
                &radial.name,
                join,
                false,
                &radial.id,
            );
            attrs.extend([
                ("crs:Top", format!("{:.6}", radial.center_y - ry)),
                ("crs:Left", format!("{:.6}", radial.center_x - rx)),
                ("crs:Bottom", format!("{:.6}", radial.center_y + ry)),
                ("crs:Right", format!("{:.6}", radial.center_x + rx)),
                ("crs:Angle", radial.angle.to_string()),
                ("crs:Feather", (radial.feather * 100.0).to_string()),
                ("crs:Flipped", radial.invert.to_string()),
            ]);
            out.push(encode_mask_item(attrs, Vec::new()));
        }
        Mask::Linear(linear) => {
            // The parser reads the transition as the Full-to-Zero distance,
            // `Full` being `start`.
            if fit == Fit::New && !(linear.width > 0.0 && linear.width <= 1.0) {
                return None;
            }
            let (dx, dy) = (linear.end_x - linear.start_x, linear.end_y - linear.start_y);
            let length = dx.hypot(dy);
            let (ux, uy) = if length > f32::EPSILON {
                (dx / length, dy / length)
            } else {
                (0.0, 1.0)
            };
            let mut attrs = item_attrs(
                "Mask/Gradient",
                &linear.name,
                join,
                linear.invert,
                &linear.id,
            );
            attrs.extend([
                (
                    "crs:ZeroX",
                    (linear.start_x + ux * linear.width).to_string(),
                ),
                (
                    "crs:ZeroY",
                    (linear.start_y + uy * linear.width).to_string(),
                ),
                ("crs:FullX", linear.start_x.to_string()),
                ("crs:FullY", linear.start_y.to_string()),
            ]);
            out.push(encode_mask_item(attrs, Vec::new()));
        }
        Mask::Brush(brush) => {
            // A run of paint items with one blend mode is one brush; an eraser
            // stroke paints nothing (`MaskValue` 0).
            if brush.strokes.is_empty()
                || brush.strokes.iter().any(|stroke| stroke.points.is_empty())
            {
                return None;
            }
            for (index, stroke) in brush.strokes.iter().enumerate() {
                let id = if index == 0 {
                    brush.id.clone()
                } else {
                    format!("{}/{index}", brush.id)
                };
                let mut attrs = item_attrs("Mask/Paint", &brush.name, join, false, &id);
                if stroke.eraser {
                    attrs.retain(|(key, _)| *key != "crs:MaskValue");
                    attrs.push(("crs:MaskValue", "0".to_string()));
                }
                attrs.extend([
                    ("crs:Radius", stroke.size.to_string()),
                    ("crs:Flow", (stroke.flow / 100.0).to_string()),
                    ("crs:CenterWeight", (stroke.feather / 100.0).to_string()),
                ]);
                if index == 0 {
                    if brush.density != 100.0 {
                        attrs.push(("redlnx:MaskFlow", format!("{:.2}", brush.density)));
                    }
                    if brush.auto_mask {
                        attrs.push(("redlnx:AutoMask", bool_to_xmp(true)));
                    }
                }
                let points = stroke.points.iter().map(|point| [point.x, point.y]);
                out.push(encode_mask_item(attrs, vec![dabs_block(points)]));
            }
        }
        Mask::Range(range) => {
            let (color, luma) = (&range.color_range, &range.luminance_range);
            // A `crs:` range is its `Type` and, for luminance, its quad.
            if luma.enabled && luma.raw_range.is_none() {
                return None;
            }
            let mut range_attrs = Vec::new();
            if let Some(version) = range.raw.version {
                range_attrs.push(("crs:Version", version.to_string()));
            }
            range_attrs.push(("crs:Type", range.raw.type_id?.to_string()));
            if let Some(sample_type) = luma.sample_type.or(color.sample_type) {
                range_attrs.push(("crs:SampleType", sample_type.to_string()));
            }
            if color.invert || luma.invert {
                range_attrs.push(("crs:Invert", "true".to_string()));
            }
            range_attrs.push(("crs:ColorAmount", color.color_amount.to_string()));
            if luma.enabled {
                if let Some(raw) = &luma.raw_range {
                    range_attrs.push(("crs:LumRange", raw.clone()));
                }
                if let Some(depth) = &luma.depth_sample_info {
                    range_attrs.push(("crs:LuminanceDepthSampleInfo", depth.clone()));
                }
            }
            let mut range_block = format!(
                "<crs:CorrectionRangeMask>\n         <rdf:Description {}>",
                range_attrs
                    .iter()
                    .map(|(key, value)| format!(r#"{key}="{}""#, escape_xml_attr(value)))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            if !color.point_models.is_empty() {
                range_block.push_str(&format!(
                    "\n         {}",
                    build_sequence_block("PointModels", &color.point_models)
                ));
            }
            range_block
                .push_str("\n         </rdf:Description>\n        </crs:CorrectionRangeMask>");
            let mut attrs = item_attrs("Mask/RangeMask", &range.name, join, false, &range.id);
            attrs.extend(redlnx_range_attrs(range));
            out.push(encode_mask_item(attrs, vec![range_block]));
        }
        Mask::DepthRange(_) | Mask::Combined(_) => return None,
    }
    Some(())
}

/// The leaves of a left fold of Add and Subtract nodes, each with whether it
/// subtracts; `None` for any other tree.
fn fold_leaves(node: &CombinedMask, root: bool) -> Option<Vec<(&Mask, bool)>> {
    let subtract = match node.mode {
        MaskCombinationMode::Add => false,
        MaskCombinationMode::Subtract => true,
        MaskCombinationMode::Intersect | MaskCombinationMode::Overlap => return None,
    };
    // An inner node is no correction of its own: it has no switch or sliders.
    if node.components.len() < 2 || (!root && (!node.enabled || has_sliders(&node.adjustments))) {
        return None;
    }
    let (first, rest) = node.components.split_first()?;
    let mut leaves = match first {
        Mask::Combined(inner) => fold_leaves(inner, false)?,
        leaf => vec![(leaf, false)],
    };
    for leaf in rest {
        if matches!(leaf, Mask::Combined(_)) {
            return None;
        }
        leaves.push((leaf, subtract));
    }
    Some(leaves)
}

fn mask_switch(mask: &Mask) -> (&str, bool) {
    match mask {
        Mask::Subject(m) => (&m.name, m.enabled),
        Mask::Sky(m) => (&m.name, m.enabled),
        Mask::Background(m) => (&m.name, m.enabled),
        Mask::Radial(m) => (&m.name, m.enabled),
        Mask::Linear(m) => (&m.name, m.enabled),
        Mask::Brush(m) => (&m.name, m.enabled),
        Mask::Range(m) => (&m.name, m.enabled),
        Mask::DepthRange(m) => (&m.name, m.enabled),
        Mask::Combined(m) => (&m.name, m.enabled),
    }
}

/// Sliders or payloads an item cannot carry: only a correction has them. The
/// selection edge is no slider (AI items write theirs).
fn has_sliders(adjustments: &MaskAdjustments) -> bool {
    *adjustments
        != (MaskAdjustments {
            selection_refinement: adjustments.selection_refinement,
            ..MaskAdjustments::default()
        })
}

fn fold_items(root: &CombinedMask, fit: Fit, out: &mut Vec<String>) -> Option<()> {
    let leaves = fold_leaves(root, true)?;
    for (index, &(leaf, subtract)) in leaves.iter().enumerate() {
        if has_sliders(mask_adjustments(leaf)) {
            return None;
        }
        if index > 0 {
            let (previous, previous_subtracts) = leaves[index - 1];
            let previous_subtracts = index > 1 && previous_subtracts;
            // Added parts of one person after one another read back as one
            // mask, and paint items with one blend mode in a row as one brush.
            let merges = (!subtract && !previous_subtracts && same_person_parts(previous, leaf))
                || (matches!((previous, leaf), (Mask::Brush(_), Mask::Brush(_)))
                    && subtract == previous_subtracts);
            if merges {
                return None;
            }
        }
        let active = mask_switch(leaf).1;
        leaf_items(leaf, Join { subtract, active }, fit, out)?;
    }
    Some(())
}

/// What a rewrite of an on-disk correction's head keeps: the attributes and
/// child elements this writer does not produce.
#[derive(Default)]
struct Kept {
    attrs: Vec<String>,
    children: Vec<String>,
}

/// The children of a correction this writer produces.
const WRITTEN_CHILDREN: [&str; 8] = [
    "crs:CorrectionMasks",
    "crs:LocalPointColors",
    "crs:LocalColorVariance",
    "crs:MainCurve",
    "crs:RedCurve",
    "crs:GreenCurve",
    "crs:BlueCurve",
    "redlnx:NativePointColors",
];

fn written_attr(key: &str) -> bool {
    matches!(
        key,
        "crs:What"
            | "crs:CorrectionAmount"
            | "crs:CorrectionActive"
            | "crs:CorrectionName"
            | "crs:CorrectionSyncID"
            | "xmlns:redlnx"
            | "redlnx:LocalPointColorsTranslated"
    ) || MASK_ADJUSTMENT_FIELDS
        .iter()
        .any(|spec| spec.canonical_tag == key)
}

/// The `key="value"` pairs of an open tag, values still escaped.
fn tag_attrs(tag: &str) -> Vec<(&str, &str)> {
    let mut attrs = Vec::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].rsplit(char::is_whitespace).next().unwrap_or("");
        let start = eq + 2;
        let Some(end) = rest[start..].find('"') else {
            break;
        };
        attrs.push((key, &rest[start..start + end]));
        rest = &rest[start + end + 1..];
    }
    attrs
}

/// The child elements of an element body, by name.
fn child_elements(body: &str) -> Vec<(&str, &str)> {
    let mut children = Vec::new();
    let mut rest = body.trim_start();
    while rest.starts_with('<') && !rest.starts_with("</") {
        let Some(name_end) = rest[1..]
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .map(|end| end + 1)
        else {
            break;
        };
        let name = &rest[1..name_end];
        let Some(open_end) = rest.find('>') else {
            break;
        };
        let end = if rest[..open_end].ends_with('/') {
            open_end + 1
        } else {
            let close = format!("</{name}>");
            let Some(close_at) = rest.find(&close) else {
                break;
            };
            close_at + close.len()
        };
        children.push((name, &rest[..end]));
        rest = rest[end..].trim_start();
    }
    children
}

/// The attributes and children of an on-disk correction that this writer
/// does not produce.
fn kept_parts(correction: &str) -> Option<Kept> {
    let start = correction.find("<rdf:Description")?;
    let head_end = start + correction[start..].find('>')?;
    let body_end = correction.rfind("</rdf:Description>")?;
    let head = &correction[start + "<rdf:Description".len()..head_end];
    Some(Kept {
        attrs: tag_attrs(head)
            .into_iter()
            .filter(|(key, _)| !written_attr(key))
            .map(|(key, value)| format!("{key}=\"{value}\""))
            .collect(),
        children: child_elements(correction.get(head_end + 1..body_end)?)
            .into_iter()
            .filter(|(name, _)| !WRITTEN_CHILDREN.contains(name))
            .map(|(_, text)| text.to_string())
            .collect(),
    })
}

/// The correction's `<rdf:li>` element and the inner text the parser reads.
fn correction_text(mask: &Mask, masks_block: &str, kept: &Kept) -> (String, String) {
    let (name, enabled) = mask_switch(mask);
    let adjustments = mask_adjustments(mask);
    let mut attrs = vec![
        ("crs:What", "Correction".to_string()),
        ("crs:CorrectionAmount", "1".to_string()),
        ("crs:CorrectionActive", enabled.to_string()),
        ("crs:CorrectionName", name.to_string()),
        ("crs:CorrectionSyncID", mask_id(mask).to_string()),
    ];
    attrs.extend(encode_mask_adjustment_attrs(adjustments));
    let mut children = vec![masks_block.to_string()];
    children.extend(encode_mask_adjustment_blocks(adjustments));
    children.extend(kept.children.iter().cloned());
    let body = children.join("\n      ");
    if body.contains("redlnx:")
        || attrs.iter().any(|(key, _)| key.starts_with("redlnx:"))
        || kept.attrs.iter().any(|attr| attr.starts_with("redlnx:"))
    {
        attrs.insert(0, ("xmlns:redlnx", REDLNX_NATIVE_NS.to_string()));
    }
    let head = attrs
        .iter()
        .map(|(key, value)| format!("\n       {key}=\"{}\"", escape_xml_attr(value)))
        .chain(kept.attrs.iter().map(|attr| format!("\n       {attr}")))
        .collect::<String>();
    let inner =
        format!("\n      <rdf:Description{head}>\n      {body}\n      </rdf:Description>\n     ");
    (format!("     <rdf:li>{inner}</rdf:li>"), inner)
}

fn masks_block(items: &[String]) -> String {
    format!(
        "<crs:CorrectionMasks>\n       <rdf:Seq>\n{}\n       </rdf:Seq>\n      </crs:CorrectionMasks>",
        items.join("\n")
    )
}

fn correction_items(mask: &Mask, fit: Fit) -> Option<Vec<String>> {
    let mut items = Vec::new();
    match mask {
        Mask::Combined(root) => fold_items(root, fit, &mut items)?,
        leaf => leaf_items(
            leaf,
            Join {
                subtract: false,
                active: true,
            },
            fit,
            &mut items,
        )?,
    }
    Some(items)
}

/// The correction this writer makes of a mask: two masks with the same one
/// differ in nothing the sidecar holds.
fn persisted(mask: &Mask, fit: Fit) -> Option<String> {
    let items = correction_items(mask, fit)?;
    Some(correction_text(mask, &masks_block(&items), &Kept::default()).0)
}

fn encode_checked(mask: &Mask, fit: Fit) -> Option<String> {
    let items = correction_items(mask, fit)?;
    let (text, inner) = correction_text(mask, &masks_block(&items), &Kept::default());
    let read = parse_correction(&inner)?;
    (mask_id(&read) == mask_id(mask)).then_some(text)
}

/// The mask as a new correction, or `None` when the `crs:` vocabulary cannot
/// hold it.
pub(crate) fn encode_group_correction(mask: &Mask) -> Option<String> {
    encode_checked(mask, Fit::New)
}

/// The correction rewritten around its own items, byte for byte (their
/// digests included) and the foreign head data, when that reads back as the
/// payload's correction.
fn with_items_kept(
    content: &str,
    correction: &str,
    payload: &str,
    mask: &Mask,
    orientation: Option<u16>,
) -> Option<String> {
    let close = "</crs:CorrectionMasks>";
    let start = correction.find("<crs:CorrectionMasks>")?;
    let end = start + correction[start..].find(close)? + close.len();
    let (text, inner) = correction_text(mask, &correction[start..end], &kept_parts(correction)?);
    let mut read = [parse_correction(&inner)?];
    apply_range_mask_map_info(content, &mut read);
    let [read] = read;
    (persisted(&as_loaded(read, orientation), Fit::OnDisk).as_deref() == Some(payload))
        .then_some(text)
}

/// The range of an element removed with the indentation before it.
fn removal_range(content: &str, outer: Range<usize>) -> Range<usize> {
    let line_start = content[..outer.start].rfind('\n').unwrap_or(outer.start);
    if content[line_start..outer.start].trim().is_empty() {
        line_start..outer.end
    } else {
        outer
    }
}

/// Non-overlapping `(range, replacement)` edits, applied last first.
fn apply_edits(content: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(range, _)| std::cmp::Reverse((range.start, range.end)));
    let mut out = content.to_string();
    for (range, replacement) in edits {
        out.replace_range(range, &replacement);
    }
    out
}

pub(crate) fn strip_empty_correction_blocks(mut content: String) -> String {
    for tag in crate::xmp_parser::masks::CORRECTION_BLOCKS {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut cursor = 0;
        while let Some(start_rel) = content[cursor..].find(&open) {
            let start = cursor + start_rel;
            let inner_start = start + open.len();
            let Some(end_rel) = content[inner_start..].find(&close) else {
                break;
            };
            let end = inner_start + end_rel + close.len();
            if content[inner_start..inner_start + end_rel].contains("<rdf:li") {
                cursor = end;
            } else {
                let range = removal_range(&content, start..end);
                cursor = range.start;
                content.replace_range(range, "");
            }
        }
    }
    content
}

/// Remove the corrections that read back as one of `ids`; one the parser
/// cannot represent is never touched.
pub(crate) fn remove_corrections(content: &str, ids: &HashSet<String>) -> String {
    let edits = correction_spans(content)
        .into_iter()
        .filter(|span| {
            parse_correction(&content[span.inner.clone()])
                .is_some_and(|mask| ids.contains(mask_id(&mask)))
        })
        .map(|span| (removal_range(content, span.outer), String::new()))
        .collect::<Vec<_>>();
    if edits.is_empty() {
        return content.to_string();
    }
    strip_empty_correction_blocks(apply_edits(content, edits))
}

/// Merge the payload masks into an existing sidecar.
///
/// A correction on disk whose mask this writer would write as it writes the
/// payload mask is kept byte for byte; if only its correction-level fields
/// changed, its items and foreign head data are kept and the rest
/// rewritten; otherwise it is rewritten whole, or moved to the flat block
/// when the `crs:` vocabulary cannot hold the mask any more. Payload
/// masks take the places of the corrections they replace in RedLnx order,
/// new ones follow; a correction no payload mask names, or that the parser
/// cannot represent, stays as it is. A mask id lives in one place: the flat
/// block drops what now lives in a correction.
pub(crate) fn upsert_masks(
    content: &str,
    adj: &DevelopSettings,
    orientation: Option<u16>,
) -> String {
    let spans = correction_spans(content);
    let on_disk = spans
        .iter()
        .map(|span| {
            let mut read = [parse_correction(&content[span.inner.clone()])?];
            apply_range_mask_map_info(content, &mut read);
            let [read] = read;
            Some(as_loaded(read, orientation))
        })
        .collect::<Vec<_>>();

    let mut claimed: Vec<Option<Option<String>>> = vec![None; spans.len()];
    let mut ordered = Vec::new();
    let mut flat = Vec::new();
    let mut moved = HashSet::new();
    for mask in payload_masks(adj) {
        let id = mask_id(&mask);
        let matched = (0..spans.len()).find(|&index| {
            claimed[index].is_none()
                && on_disk[index]
                    .as_ref()
                    .is_some_and(|read| mask_id(read) == id)
        });
        // Unchanged, or changed only in its correction, is decided on what the
        // sidecar holds: a field no writer persists changes nothing on disk.
        let text = match matched {
            Some(index) => persisted(&mask, Fit::OnDisk).and_then(|payload| {
                let read = on_disk[index].as_ref()?;
                if persisted(read, Fit::OnDisk).as_deref() == Some(payload.as_str()) {
                    return Some(content[spans[index].outer.clone()].to_string());
                }
                let correction = &content[spans[index].inner.clone()];
                with_items_kept(content, correction, &payload, &mask, orientation)
                    .or_else(|| encode_checked(&mask, Fit::OnDisk))
            }),
            None => encode_group_correction(&mask),
        };
        let Some(text) = text else {
            if let Some(index) = matched {
                claimed[index] = Some(None);
            }
            flat.push(mask);
            continue;
        };
        moved.insert(id.to_string());
        match matched {
            // The legacy per-tool tables keep their corrections where they are.
            Some(index) if spans[index].block != GROUP_BLOCK => claimed[index] = Some(Some(text)),
            Some(index) => {
                claimed[index] = Some(None);
                ordered.push(text);
            }
            None => ordered.push(text),
        }
    }

    let mut ordered = ordered.into_iter();
    let mut edits = Vec::new();
    let mut last_group_end = None;
    for (span, claim) in spans.iter().zip(claimed) {
        if span.block == GROUP_BLOCK {
            last_group_end = Some(span.outer.end);
        }
        let replacement = match claim {
            None => continue,
            Some(_) if span.block == GROUP_BLOCK => ordered.next(),
            Some(text) => text,
        };
        match replacement {
            Some(text) if text == content[span.outer.clone()] => {}
            Some(text) => edits.push((span.outer.clone(), text.trim_start().to_string())),
            None => edits.push((removal_range(content, span.outer.clone()), String::new())),
        }
    }
    let removed = edits.iter().any(|(_, text)| text.is_empty());
    let appended = ordered.collect::<Vec<_>>();
    if !appended.is_empty() {
        let in_block = last_group_end.or_else(|| {
            let close = content.rfind(&format!("</{GROUP_BLOCK}>"))?;
            let seq_close = content[..close].rfind("</rdf:Seq>")?;
            Some(content[..seq_close].trim_end().len())
        });
        match in_block {
            Some(at) => edits.push((at..at, format!("\n{}", appended.join("\n")))),
            None => {
                if let Some(at) = description_close_tag_position(content) {
                    edits.push((at..at, format!("\n   {}\n", group_block(&appended))));
                }
            }
        }
    }

    let mut out = apply_edits(content, edits);
    if removed {
        out = strip_empty_correction_blocks(out);
    }
    moved.extend(shadowed_flat_ids(content));
    upsert_flat_block(&out, &flat, &moved, orientation)
}
