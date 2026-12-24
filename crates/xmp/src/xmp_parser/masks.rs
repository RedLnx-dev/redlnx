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

//! Mask-family parsing: semantic, geometric, brush, range and group-based masks.

use super::extract::*;
use redlnx_common::{
    PointColorPayload,
    mask_codec::{
        CorrectionHead, CorrectionItem, CrsImageMask, MaskTagSource, classify_crs_image_mask,
        crs_object_options, crs_people_part, decode_luminance_range_quad, decode_mask_adjustments,
        fold_correction, mask_fields_mut, mask_id, scale_mask_adjustments_by_amount,
    },
    masking::{
        BackgroundMask, BrushMask, BrushPoint, BrushStroke, ColorRange, CombinedMask,
        DepthRangeMask, LEGACY_SKY_FEATHER_PX, LEGACY_SKY_RASTER_SHORT_SIDE,
        LEGACY_SUBJECT_FEATHER_PX, LEGACY_SUBJECT_RASTER_SHORT_SIDE, LandscapeRegion, LinearMask,
        LocalCurvePayload, LuminanceRange, Mask, MaskAdjustments, MaskCombinationMode,
        ObjectPrompt, PeopleMaskOptions, PersonReference, RadialMask, RangeMask, RangeMaskMapInfo,
        SkyMask, SubjectMask, SubjectSelection,
    },
    utils::normalize_mask_unit_interval,
};

use std::collections::HashSet;

const MAX_COMBINED_MASK_DEPTH: usize = 32;

/// Parse all masks from XMP content: RedLnx's flat `<crs:Mask>` blocks, then
/// the `crs:` corrections, one mask each. A flat item that only repeats a
/// correction is left out (see [`shadowed_flat_ids`]).
pub(crate) fn parse_masks(content: &str) -> Vec<Mask> {
    let flat = parse_flat_masks(content);
    let corrections = parse_mask_group_based_corrections(content);
    let shadowed = shadowed_ids(content, &flat, &corrections);
    flat.into_iter()
        .filter(|mask| !shadowed.contains(mask_id(mask)))
        .chain(corrections)
        .collect()
}

fn parse_flat_masks(content: &str) -> Vec<Mask> {
    let mut masks = Vec::new();

    let block_open = "<crs:Mask>";
    let block_close = "</crs:Mask>";
    let mut search_from = 0usize;

    while let Some(block_start) = content[search_from..].find(block_open) {
        let inner_start = search_from + block_start + block_open.len();
        let Some(block_end_rel) = content[inner_start..].find(block_close) else {
            break;
        };
        let block = &content[inner_start..inner_start + block_end_rel];
        search_from = inner_start + block_end_rel + block_close.len();

        masks.extend(parse_mask_block(block));
    }

    masks
}

/// The flat items that only repeat a correction, which stays the one copy: an
/// item under a correction's id, or under an id `generate_mask_id` made. Older
/// RedLnx sidecars copied corrections into the flat block under such ids; no
/// other flat item has one.
pub(crate) fn shadowed_flat_ids(content: &str) -> HashSet<String> {
    shadowed_ids(
        content,
        &parse_flat_masks(content),
        &parse_mask_group_based_corrections(content),
    )
}

fn shadowed_ids(content: &str, flat: &[Mask], corrections: &[Mask]) -> HashSet<String> {
    let spans = correction_spans(content);
    if spans.is_empty() {
        return HashSet::new();
    }
    let mut correction_ids = corrections
        .iter()
        .map(|mask| mask_id(mask).to_string())
        .collect::<HashSet<_>>();
    for span in &spans {
        let head = mask_item_attributes(&content[span.inner.clone()]);
        correction_ids.extend(text_value(head, "crs:CorrectionSyncID"));
        correction_ids.extend(text_value(head, "crs:CorrectionID"));
    }
    let generated = |id: &str| {
        id.strip_prefix("mask-")
            .is_some_and(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
    };
    flat.iter()
        .map(mask_id)
        .filter(|id| correction_ids.contains(*id) || generated(id))
        .map(str::to_string)
        .collect()
}

/// Parse individual masks from a `<crs:Mask>` block.
pub(crate) fn parse_mask_block(block: &str) -> Vec<Mask> {
    let mut masks = Vec::new();
    for li_content in extract_wrapped_rdf_li_items(block) {
        if let Some(mask) = parse_single_mask(&li_content) {
            masks.push(mask);
        }
    }

    masks
}

/// Parse a single mask from an `<rdf:Description>` block.
pub(crate) fn parse_single_mask(desc: &str) -> Option<Mask> {
    parse_single_mask_at_depth(desc, 1)
}

/// One `CorrectionMasks` item; the correction carries the adjustments.
pub(crate) fn parse_mask_item(desc: &str, adj: MaskAdjustments) -> Option<Mask> {
    parse_mask_item_at_depth(desc, adj, 1, true)
}

fn parse_single_mask_at_depth(desc: &str, depth: usize) -> Option<Mask> {
    parse_mask_item_at_depth(
        desc,
        parse_mask_adjustments(mask_item_adjustment_scope(desc)),
        depth,
        false,
    )
}

/// An attribute holding text, unescaped: the writer escapes it again.
pub(crate) fn text_value(attrs: &str, key: &str) -> Option<String> {
    extract_string_value(attrs, key).map(|value| unescape_xml_attr(&value))
}

/// `crs:MaskID`, else `crs:MaskSyncID`.
pub(crate) fn mask_item_id(attrs: &str) -> Option<String> {
    text_value(attrs, "crs:MaskID").or_else(|| text_value(attrs, "crs:MaskSyncID"))
}

/// A correction item's two inversions: a radial's `Flipped` and the item's
/// own `MaskInverted`.
pub(crate) fn correction_item_inverted(attrs: &str) -> bool {
    extract_bool_value(attrs, "crs:Flipped").unwrap_or(false)
        ^ extract_bool_value(attrs, "crs:MaskInverted").unwrap_or(false)
}

/// A value only RedLnx reads: `redlnx:` on a correction item, `crs:` on our
/// flat `<crs:Mask>` items.
fn redlnx_value(attrs: &str, desc: &str, name: &str) -> Option<String> {
    text_value(attrs, &format!("redlnx:{name}"))
        .or_else(|| text_value(desc, &format!("crs:{name}")))
}

fn redlnx_float(attrs: &str, desc: &str, name: &str) -> Option<f32> {
    redlnx_value(attrs, desc, name)?.parse().ok()
}

fn redlnx_bool(attrs: &str, desc: &str, name: &str) -> Option<bool> {
    redlnx_common::utils::parse_bool_str(&redlnx_value(attrs, desc, name)?)
}

/// `"left top right bottom"`.
fn parse_bounds(value: &str) -> Option<[f32; 4]> {
    let mut edges = value.split_whitespace().map(str::parse::<f32>);
    Some([
        edges.next()?.ok()?,
        edges.next()?.ok()?,
        edges.next()?.ok()?,
        edges.next()?.ok()?,
    ])
}

/// `crs:ReferencePoint="x y"`.
fn reference_point(attrs: &str) -> Option<[f32; 2]> {
    let raw = extract_string_value(attrs, "crs:ReferencePoint")?;
    let mut values = raw.split_whitespace().map(str::parse::<f32>);
    Some([values.next()?.ok()?, values.next()?.ok()?])
}

/// The persons a People item names (`InstanceIDs`) and the bounds of every
/// person the item records (`InstanceBounds`, as `[left, top, right, bottom]`).
fn person_instances(desc: &str) -> Option<(Vec<i32>, Vec<[f32; 4]>)> {
    let items = |tag: &str| {
        extract_tag_inner(desc, tag)
            .map(|block| extract_top_level_rdf_li_items(&block))
            .unwrap_or_default()
    };
    let ids = items("crs:InstanceIDs")
        .iter()
        .map(|item| extract_int_value(item, "crs:InstanceID"))
        .collect::<Option<Vec<_>>>()?;
    let bounds = items("crs:InstanceBounds")
        .iter()
        .map(|item| {
            Some([
                extract_float_value(item, "crs:Left")?,
                extract_float_value(item, "crs:Top")?,
                extract_float_value(item, "crs:Right")?,
                extract_float_value(item, "crs:Bottom")?,
            ])
        })
        .collect::<Option<Vec<_>>>()?;
    Some((ids, bounds))
}

/// Dab positions, each with its index among the dabs.
type IndexedDabs = Vec<(usize, [f32; 2])>;

/// The dab positions of a paint gesture, with their index among the dabs,
/// and the radius its first `r` dab sets.
fn parse_dabs(dabs: &[String]) -> Option<(IndexedDabs, Option<f32>)> {
    let mut points = Vec::new();
    let mut radius = None;
    for (index, dab) in dabs.iter().enumerate() {
        let command = dab.trim();
        if let Some(value) = command.strip_prefix("r ") {
            let value = value.trim().parse::<f32>().ok()?;
            radius.get_or_insert(value);
            continue;
        }
        let Some(payload) = ["M ", "d ", "m ", "D "]
            .iter()
            .find_map(|prefix| command.strip_prefix(prefix))
        else {
            continue;
        };
        let mut parts = payload.split_whitespace();
        let x = parts.next()?.parse::<f32>().ok()?;
        let y = parts.next()?.parse::<f32>().ok()?;
        points.push((index, [x, y]));
    }
    Some((points, radius))
}

/// The brush gesture a `crs:` Objects item was found from.
fn object_prompt(desc: &str) -> Option<ObjectPrompt> {
    let gesture = extract_matching_tag_inner(desc, "crs:Gesture")?;
    let mut points = Vec::new();
    let mut radius = None;
    for stroke in extract_top_level_rdf_li_items_checked(&gesture)? {
        let (dabs, dab_radius) = parse_dabs(&extract_xml_sequence_values(&stroke, "crs:Dabs"))?;
        points.extend(dabs.into_iter().map(|(_, point)| point));
        radius = radius
            .or(dab_radius)
            .or_else(|| extract_float_value(&stroke, "crs:Radius"));
    }
    (!points.is_empty()).then(|| ObjectPrompt {
        points,
        radius: radius.unwrap_or(0.0),
    })
}

fn parse_mask_item_at_depth(
    desc: &str,
    adj: MaskAdjustments,
    depth: usize,
    in_correction: bool,
) -> Option<Mask> {
    if depth > MAX_COMBINED_MASK_DEPTH {
        return None;
    }

    let attrs = mask_item_attributes(desc);
    let what = extract_string_value(attrs, "crs:What")?;
    let what_lower = what.to_lowercase();
    let name = text_value(attrs, "crs:MaskName").unwrap_or_default();
    let subtype = extract_int_value(attrs, "crs:MaskSubType");
    let enabled = extract_bool_value(attrs, "crs:MaskActive")
        .or_else(|| extract_bool_value(attrs, "crs:MaskValue"))
        .unwrap_or(true);
    let inverted = if in_correction {
        correction_item_inverted(attrs)
    } else {
        extract_bool_value(attrs, "crs:Flipped")
            .or_else(|| extract_bool_value(attrs, "crs:MaskInverted"))
            .or_else(|| extract_bool_value(attrs, "crs:Invert"))
            .unwrap_or(false)
    };
    let id = || mask_item_id(attrs).unwrap_or_else(generate_mask_id);
    let density = redlnx_float(attrs, desc, "MaskFlow").unwrap_or(100.0);
    let subject_adjustments = |adj: MaskAdjustments| {
        adj.with_legacy_feather(
            redlnx_float(attrs, desc, "Feather").unwrap_or(LEGACY_SUBJECT_FEATHER_PX),
            LEGACY_SUBJECT_RASTER_SHORT_SIDE,
        )
    };

    let image_mask = if what_lower == "mask/image" {
        let category = extract_int_value(attrs, "crs:MaskSubCategoryID");
        let kind = classify_crs_image_mask(subtype, category, desc.contains("<crs:Gesture>"))?;
        let selection = match kind {
            CrsImageMask::People => {
                let (ids, bounds) = person_instances(desc)?;
                let options =
                    crs_people_part(subtype?, category, reference_point(attrs), &ids, &bounds)?;
                Some((SubjectSelection::People, options, "People"))
            }
            CrsImageMask::Object => Some((
                SubjectSelection::Object(object_prompt(desc)?),
                crs_object_options(reference_point(attrs)),
                "Object",
            )),
            _ => None,
        };
        if let Some((selection, people_options, default_name)) = selection {
            let people_options = PeopleMaskOptions {
                person_index: redlnx_value(attrs, desc, "PersonIndex")
                    .and_then(|value| value.parse::<usize>().ok()),
                ..people_options
            };
            return Some(Mask::Subject(SubjectMask {
                id: id(),
                name: if name.trim().is_empty() {
                    default_name.to_string()
                } else {
                    name
                },
                enabled,
                density,
                invert: inverted,
                people_options,
                selection,
                adjustments: subject_adjustments(adj),
            }));
        }
        Some(kind)
    } else {
        None
    };
    // Our own sidecars older than the `Mask/Image` shape name the type in `crs:What`.
    let legacy_subtype = subtype.filter(|_| image_mask.is_none());
    let region = match image_mask {
        Some(CrsImageMask::Landscape(region)) => Some(region),
        Some(CrsImageMask::Sky) => Some(LandscapeRegion::Sky),
        _ => (what_lower.contains("sky") || legacy_subtype == Some(2))
            .then_some(LandscapeRegion::Sky),
    };
    if let Some(region) = region {
        Some(Mask::Sky(SkyMask {
            id: id(),
            name: if !name.trim().is_empty() {
                name.clone()
            } else if region.is_sky() {
                "Sky".to_string()
            } else {
                format!("{region:?}")
            },
            enabled,
            density,
            include_horizon: redlnx_bool(attrs, desc, "IncludeHorizon").unwrap_or(true),
            horizon_blend: redlnx_float(attrs, desc, "HorizonBlend").unwrap_or(50.0),
            invert: inverted,
            region,
            adjustments: adj.with_legacy_feather(
                redlnx_float(attrs, desc, "Feather").unwrap_or(LEGACY_SKY_FEATHER_PX),
                LEGACY_SKY_RASTER_SHORT_SIDE,
            ),
        }))
    } else if image_mask == Some(CrsImageMask::Subject)
        || what_lower.contains("subject")
        || what_lower.contains("people")
        || legacy_subtype == Some(1)
    {
        let point = reference_point(attrs);
        let bounds = extract_string_value(attrs, "redlnx:ReferenceBounds")
            .and_then(|value| parse_bounds(&value));
        let reference =
            (point.is_some() || bounds.is_some()).then_some(PersonReference { point, bounds });
        let selection =
            if extract_string_value(attrs, "redlnx:Selection").as_deref() == Some("People") {
                SubjectSelection::People
            } else {
                object_prompt(desc).map_or_else(Default::default, SubjectSelection::Object)
            };
        Some(Mask::Subject(SubjectMask {
            id: id(),
            name: if name.trim().is_empty() {
                "Subject".to_string()
            } else {
                name.clone()
            },
            enabled,
            density,
            invert: inverted,
            people_options: PeopleMaskOptions {
                all_people: extract_bool_value(desc, "crs:AllPeople").unwrap_or(true),
                face: extract_bool_value(desc, "crs:Face").unwrap_or(true),
                eyes: extract_bool_value(desc, "crs:Eyes").unwrap_or(false),
                eyebrows: extract_bool_value(desc, "crs:EyeBrows").unwrap_or(false),
                nose: extract_bool_value(desc, "crs:Nose").unwrap_or(false),
                mouth: extract_bool_value(desc, "crs:Mouth").unwrap_or(false),
                hair: extract_bool_value(desc, "crs:Hair").unwrap_or(false),
                skin: extract_bool_value(desc, "crs:Skin").unwrap_or(false),
                clothing: extract_bool_value(desc, "crs:Clothing").unwrap_or(false),
                person_index: extract_string_value(attrs, "redlnx:PersonIndex")
                    .and_then(|value| value.parse::<usize>().ok()),
                reference,
                confidence_threshold: extract_float_value(attrs, "redlnx:ConfidenceThreshold")
                    .unwrap_or(0.7),
                ..PeopleMaskOptions::default()
            },
            selection,
            adjustments: subject_adjustments(adj),
        }))
    } else if image_mask == Some(CrsImageMask::Background)
        || what_lower.contains("background")
        || legacy_subtype == Some(0)
    {
        Some(Mask::Background(BackgroundMask {
            id: id(),
            name: if name.trim().is_empty() {
                "Background".to_string()
            } else {
                name.clone()
            },
            enabled,
            density,
            linked_subject_id: redlnx_value(attrs, desc, "LinkedSubjectMaskID"),
            invert: inverted,
            adjustments: subject_adjustments(adj),
        }))
    } else if what_lower.contains("circulargradient") || what_lower.contains("radial") {
        let left = extract_float_value(desc, "crs:Left");
        let top = extract_float_value(desc, "crs:Top");
        let right = extract_float_value(desc, "crs:Right");
        let bottom = extract_float_value(desc, "crs:Bottom");
        let width = right.zip(left).map(|(r, l)| (r - l).abs()).unwrap_or(0.6);
        let height = bottom.zip(top).map(|(b, t)| (b - t).abs()).unwrap_or(width);
        Some(Mask::Radial(RadialMask {
            id: id(),
            name: if name.trim().is_empty() {
                "Radial Gradient".to_string()
            } else {
                name.clone()
            },
            enabled,
            center_x: extract_float_value(desc, "crs:RadialCenterX")
                .or_else(|| left.zip(right).map(|(l, r)| (l + r) * 0.5))
                .unwrap_or(0.5),
            center_y: extract_float_value(desc, "crs:RadialCenterY")
                .or_else(|| top.zip(bottom).map(|(t, b)| (t + b) * 0.5))
                .unwrap_or(0.5),
            radius: extract_float_value(desc, "crs:RadialRadius")
                .unwrap_or_else(|| width.max(height) * 0.5),
            feather: normalize_mask_unit_interval(
                extract_float_value(desc, "crs:RadialFeather")
                    .or_else(|| extract_float_value(desc, "crs:Feather"))
                    .unwrap_or(50.0),
            ),
            angle: extract_float_value(desc, "crs:RadialAngle")
                .or_else(|| extract_float_value(desc, "crs:Angle"))
                .unwrap_or(0.0),
            aspect_ratio: extract_float_value(desc, "crs:RadialAspect").unwrap_or_else(|| {
                if height.abs() > f32::EPSILON {
                    width / height
                } else {
                    1.0
                }
            }),
            invert: inverted,
            adjustments: adj,
        }))
    } else if what_lower.contains("linear") || what_lower.contains("gradient") {
        // `Full` is where the gradient selects fully, `Zero` where it selects
        // nothing: the full end is RedLnx's `start`.
        let start_x = extract_float_value(desc, "crs:GradientStartX")
            .or_else(|| extract_float_value(desc, "crs:FullX"))
            .unwrap_or(0.0);
        let start_y = extract_float_value(desc, "crs:GradientStartY")
            .or_else(|| extract_float_value(desc, "crs:FullY"))
            .unwrap_or(0.0);
        let end_x = extract_float_value(desc, "crs:GradientEndX")
            .or_else(|| extract_float_value(desc, "crs:ZeroX"))
            .unwrap_or(0.0);
        let end_y = extract_float_value(desc, "crs:GradientEndY")
            .or_else(|| extract_float_value(desc, "crs:ZeroY"))
            .unwrap_or(1.0);
        let derived_width = ((end_x - start_x).powi(2) + (end_y - start_y).powi(2)).sqrt();
        Some(Mask::Linear(LinearMask {
            id: id(),
            name: if name.trim().is_empty() {
                "Linear Gradient".to_string()
            } else {
                name.clone()
            },
            enabled,
            start_x,
            start_y,
            end_x,
            end_y,
            width: normalize_mask_unit_interval(
                extract_float_value(desc, "crs:GradientWidth").unwrap_or(derived_width),
            ),
            angle: extract_float_value(desc, "crs:GradientAngle")
                .unwrap_or_else(|| (end_y - start_y).atan2(end_x - start_x).to_degrees()),
            invert: inverted,
            adjustments: adj,
        }))
    } else if what_lower.contains("aggregate")
        || what_lower.contains("paint")
        || what_lower.contains("brush")
    {
        Some(parse_brush_mask(desc, name, enabled, adj))
    } else if what_lower.contains("color")
        || what_lower.contains("luminance")
        || what_lower.contains("rangemask")
        || what_lower.contains("range")
    {
        Some(parse_range_mask(desc, name, enabled, adj))
    } else if what_lower.contains("combined") || what_lower.contains("intersect") {
        Some(Mask::Combined(CombinedMask {
            id: id(),
            name: if name.trim().is_empty() {
                "Combined".to_string()
            } else {
                name
            },
            enabled,
            components: parse_combined_components(desc, depth)?,
            mode: if what_lower.contains("subtract") {
                MaskCombinationMode::Subtract
            } else if what_lower.contains("overlap") {
                MaskCombinationMode::Overlap
            } else if what_lower.contains("add") {
                MaskCombinationMode::Add
            } else {
                MaskCombinationMode::Intersect
            },
            adjustments: adj,
        }))
    } else {
        None
    }
}

fn mask_item_attributes(desc: &str) -> &str {
    let Some(start) = desc.find("<rdf:Description") else {
        return desc.split_once('>').map_or(desc, |(head, _)| head);
    };
    let Some(end) = desc[start..].find('>') else {
        return desc;
    };
    &desc[start..=start + end]
}

fn mask_item_adjustment_scope(desc: &str) -> &str {
    desc.split_once("<crs:Masks>")
        .map_or(desc, |(container, _)| container)
}

fn parse_combined_components(desc: &str, depth: usize) -> Option<Vec<Mask>> {
    if !desc.contains("<crs:Masks>") {
        return Some(Vec::new());
    }
    let block = extract_matching_tag_inner(desc, "crs:Masks")?;
    extract_top_level_rdf_li_items_checked(&block)?
        .into_iter()
        .map(|item| parse_single_mask_at_depth(&item, depth + 1))
        .collect()
}

pub(crate) fn parse_brush_mask(
    desc: &str,
    name: String,
    enabled: bool,
    adj: MaskAdjustments,
) -> Mask {
    let aggregate_blend_mode = extract_int_value(desc, "crs:MaskBlendMode").unwrap_or(0);
    let aggregate_eraser =
        aggregate_blend_mode != 0 || !extract_bool_value(desc, "crs:MaskValue").unwrap_or(true);

    parse_brush_mask_with_parent_mode(desc, name, enabled, adj, aggregate_eraser)
}

fn parse_brush_mask_with_parent_mode(
    desc: &str,
    name: String,
    enabled: bool,
    adj: MaskAdjustments,
    aggregate_eraser: bool,
) -> Mask {
    let strokes = extract_tag_inner(desc, "crs:Masks")
        .map(|block| {
            extract_wrapped_rdf_li_items(&block)
                .into_iter()
                .filter_map(|item| parse_brush_stroke(&item, aggregate_eraser))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Mask::Brush(BrushMask {
        id: mask_item_id(mask_item_attributes(desc)).unwrap_or_else(generate_mask_id),
        name: if name.trim().is_empty() {
            "Brush".to_string()
        } else {
            name
        },
        enabled,
        strokes,
        density: extract_float_value(mask_item_attributes(desc), "redlnx:MaskFlow")
            .unwrap_or(100.0),
        auto_mask: extract_bool_value(desc, "crs:AutoMask").unwrap_or(false),
        show_overlay: true,
        adjustments: adj,
    })
}

pub(crate) fn parse_brush_stroke(desc: &str, aggregate_eraser: bool) -> Option<BrushStroke> {
    let what = extract_string_value(desc, "crs:What")?;
    if !what.to_lowercase().contains("paint") {
        return None;
    }
    let eraser = aggregate_eraser
        || extract_int_value(desc, "crs:MaskBlendMode").is_some_and(|mode| mode != 0);

    let raw_dabs = extract_xml_sequence_values(desc, "crs:Dabs");
    let (dabs, dab_radius) = parse_dabs(&raw_dabs)?;
    let points = dabs
        .into_iter()
        .map(|(index, [x, y])| BrushPoint {
            x,
            y,
            pressure: 1.0,
            timestamp: index as u64,
        })
        .collect::<Vec<_>>();

    if points.is_empty() {
        return None;
    }

    // A gesture names its radius in an `r` dab next to a zero `crs:Radius`.
    let size = match (extract_float_value(desc, "crs:Radius"), dab_radius) {
        (Some(radius), _) if radius > 0.0 => radius,
        (_, Some(radius)) => radius,
        (radius, None) => radius.unwrap_or(0.1),
    };
    Some(BrushStroke {
        points,
        size,
        feather: extract_float_value(desc, "crs:CenterWeight")
            .or_else(|| extract_brush_dab_scalar(&raw_dabs, "h"))
            .map(|value| (value * 100.0).clamp(0.0, 100.0))
            .unwrap_or(50.0),
        flow: extract_float_value(desc, "crs:Flow")
            .or_else(|| extract_brush_dab_scalar(&raw_dabs, "f"))
            .map(|value| (value * 100.0).clamp(0.0, 100.0))
            .unwrap_or(100.0),
        eraser,
    })
}

pub(crate) fn extract_brush_dab_scalar(dabs: &[String], prefix: &str) -> Option<f32> {
    let prefix = format!("{prefix} ");
    dabs.iter().find_map(|dab| {
        dab.trim()
            .strip_prefix(&prefix)
            .and_then(|value| value.parse::<f32>().ok())
    })
}

pub(crate) fn parse_range_mask(
    desc: &str,
    name: String,
    enabled: bool,
    adj: MaskAdjustments,
) -> Mask {
    let type_id = extract_int_value(desc, "crs:Type");
    let sample_type = extract_int_value(desc, "crs:SampleType");
    let invert = extract_bool_value(desc, "crs:Invert")
        .or_else(|| extract_bool_value(desc, "crs:MaskInverted"))
        .unwrap_or(false);
    let point_models = extract_xml_sequence_values(desc, "crs:PointModels");
    let color_amount = extract_float_value(desc, "crs:ColorAmount").unwrap_or(0.0);
    let lum_range = extract_string_value(desc, "crs:LumRange");
    let depth_sample_info = extract_string_value(desc, "crs:LuminanceDepthSampleInfo");
    if type_id == Some(2)
        && depth_sample_info
            .as_deref()
            .is_some_and(is_redlnx_depth_ref)
    {
        return Mask::DepthRange(DepthRangeMask {
            id: mask_item_id(mask_item_attributes(desc)).unwrap_or_else(generate_mask_id),

            name: if name.trim().is_empty() {
                "Depth Range".to_string()
            } else {
                name
            },
            enabled,
            depth_ref: depth_sample_info.expect("validated depth reference"),
            near: (extract_float_value(desc, "crs:LuminanceRangeMin").unwrap_or(0.0) / 100.0)
                .clamp(0.0, 1.0),
            far: (extract_float_value(desc, "crs:LuminanceRangeMax").unwrap_or(100.0) / 100.0)
                .clamp(0.0, 1.0),
            feather: (extract_float_value(desc, "crs:LuminanceRangeFeather").unwrap_or(5.0)
                / 100.0)
                .clamp(0.0, 1.0),
            adjustments: adj,
        });
    }

    let assumed = ColorRange::default();
    let own = |name: &str, default: f32| {
        extract_float_value(desc, &format!("redlnx:{name}")).unwrap_or(default)
    };
    let color_range = ColorRange {
        enabled: type_id == Some(1) || !point_models.is_empty(),
        color_amount,
        sample_type,
        point_models,
        invert,
        sampled_color: extract_string_value(desc, "redlnx:SampledColor")
            .and_then(|value| parse_rgb(&value))
            .unwrap_or(assumed.sampled_color),
        hue_center: own("HueCenter", assumed.hue_center),
        hue_width: own("HueWidth", assumed.hue_width),
        hue_feather: own("HueFeather", assumed.hue_feather),
        sat_min: own("SatMin", assumed.sat_min),
        sat_max: own("SatMax", assumed.sat_max),
        sat_feather: own("SatFeather", assumed.sat_feather),
    };

    let mut luminance_range = LuminanceRange::default();
    if let Some(raw) = lum_range.clone() {
        luminance_range =
            decode_luminance_range_quad(raw, sample_type, depth_sample_info.clone(), invert);
    } else {
        luminance_range.enabled = extract_float_value(desc, "crs:LuminanceRangeMin").is_some()
            || extract_float_value(desc, "crs:LuminanceRangeMax").is_some();
        luminance_range.min = extract_float_value(desc, "crs:LuminanceRangeMin").unwrap_or(0.0);
        luminance_range.max = extract_float_value(desc, "crs:LuminanceRangeMax").unwrap_or(100.0);
        luminance_range.feather =
            extract_float_value(desc, "crs:LuminanceRangeFeather").unwrap_or(10.0);
        luminance_range.invert = invert;
    }

    Mask::Range(RangeMask {
        id: mask_item_id(mask_item_attributes(desc)).unwrap_or_else(generate_mask_id),

        name: if name.trim().is_empty() {
            "Range".to_string()
        } else {
            name
        },
        enabled,
        color_range,
        luminance_range,
        smoothness: own("Smoothness", 50.0),
        refinement: own("Refinement", 50.0),
        show_overlay: true,
        raw: redlnx_common::masking::RangeMaskPayload {
            type_id,
            version: extract_int_value(desc, "crs:Version"),
            map_info: None,
        },
        adjustments: adj,
    })
}

/// `"r g b"`.
fn parse_rgb(value: &str) -> Option<[u8; 3]> {
    let mut channels = value.split_whitespace().map(str::parse::<u8>);
    Some([
        channels.next()?.ok()?,
        channels.next()?.ok()?,
        channels.next()?.ok()?,
    ])
}

fn is_redlnx_depth_ref(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn apply_range_mask_map_info(content: &str, masks: &mut [Mask]) {
    let Some(map_info) = parse_range_mask_map_info(content) else {
        return;
    };

    for mask in masks.iter_mut() {
        if let Mask::Range(range) = mask {
            range.raw.map_info = Some(map_info.clone());
        }
    }
}

pub(crate) fn parse_range_mask_map_info(content: &str) -> Option<RangeMaskMapInfo> {
    let block = extract_tag_inner(content, "crs:RangeMaskMapInfo")?;
    let rgb_min = extract_string_value(&block, "crs:RGBMin");
    let rgb_max = extract_string_value(&block, "crs:RGBMax");
    let lab_min = extract_string_value(&block, "crs:LabMin");
    let lab_max = extract_string_value(&block, "crs:LabMax");
    let lum_eq = extract_xml_sequence_values(&block, "crs:LumEq");

    if rgb_min.is_none()
        && rgb_max.is_none()
        && lab_min.is_none()
        && lab_max.is_none()
        && lum_eq.is_empty()
    {
        return None;
    }

    Some(RangeMaskMapInfo {
        rgb_min,
        rgb_max,
        lab_min,
        lab_max,
        lum_eq,
    })
}

/// Local-correction blocks: `MaskGroupBasedCorrections` and the older per-tool
/// tables, which share the correction shape.
pub(crate) const CORRECTION_BLOCKS: [&str; 4] = [
    "crs:MaskGroupBasedCorrections",
    "crs:GradientBasedCorrections",
    "crs:CircularGradientBasedCorrections",
    "crs:PaintBasedCorrections",
];

/// One correction of a local-correction block: the block it sits in, its
/// `<rdf:li>` element and the element's inner text, as byte ranges of the
/// document.
pub(crate) struct CorrectionSpan {
    pub(crate) block: &'static str,
    pub(crate) outer: std::ops::Range<usize>,
    pub(crate) inner: std::ops::Range<usize>,
}

pub(crate) fn correction_spans(content: &str) -> Vec<CorrectionSpan> {
    let mut spans = Vec::new();
    for tag in CORRECTION_BLOCKS {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut search_from = 0usize;
        while let Some(block_start_rel) = content[search_from..].find(&open) {
            let block_start = search_from + block_start_rel + open.len();
            let Some(block_end_rel) = content[block_start..].find(&close) else {
                break;
            };
            let block = &content[block_start..block_start + block_end_rel];
            search_from = block_start + block_end_rel + close.len();
            let mut cursor = 0usize;
            while let Some(start_rel) = block[cursor..].find("<rdf:li>") {
                let start = cursor + start_rel;
                let Some(end) = find_matching_wrapped_rdf_li_end(block, start) else {
                    break;
                };
                cursor = end + "</rdf:li>".len();
                spans.push(CorrectionSpan {
                    block: tag,
                    outer: block_start + start..block_start + cursor,
                    inner: block_start + start + "<rdf:li>".len()..block_start + end,
                });
            }
        }
    }
    spans
}

pub(crate) fn parse_mask_group_based_corrections(content: &str) -> Vec<Mask> {
    correction_spans(content)
        .into_iter()
        .filter_map(|span| parse_correction(&content[span.inner]))
        .collect()
}

/// A stable id for a correction that names none: its text, hashed (FNV-1a).
fn correction_text_id(correction: &str) -> String {
    let hash = correction
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    format!("correction-{hash:016x}")
}

/// One `crs:` correction as one mask (`fold_correction`). `None` when any of
/// its items is one RedLnx cannot represent: part of a correction would apply
/// it where the full correction does not.
pub(crate) fn parse_correction(correction: &str) -> Option<Mask> {
    let head = mask_item_attributes(correction);
    let mask_block = extract_tag_inner(correction, "crs:CorrectionMasks")?;
    let amount = extract_float_value(head, "crs:CorrectionAmount")
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let fallback_id = correction_text_id(correction);

    // Strokes listed straight in the correction (the older brush, and a
    // direct paint component) are brushes: a run of strokes with one blend
    // mode is one brush that adds or subtracts, where its first stroke is.
    let mut items: Vec<Option<CorrectionItem>> = Vec::new();
    let mut brushes: Vec<(usize, usize, &str, bool, Vec<BrushStroke>)> = Vec::new();
    let mut after_stroke = false;
    let mask_items = extract_top_level_rdf_li_items_checked(&mask_block)?;
    for (index, item) in mask_items.iter().enumerate() {
        let attrs = mask_item_attributes(item);
        let what = extract_string_value(attrs, "crs:What")?.to_lowercase();
        let subtract = match extract_int_value(attrs, "crs:MaskBlendMode") {
            None | Some(0) => false,
            Some(1) => true,
            Some(_) => return None,
        };
        let inverted = correction_item_inverted(attrs);
        if what.contains("mask/paint") {
            if inverted {
                return None;
            }
            let erases = extract_float_value(attrs, "crs:MaskValue") == Some(0.0);
            let stroke = BrushStroke {
                eraser: erases,
                ..parse_brush_stroke(item, erases)?
            };
            match brushes.last_mut() {
                Some((_, _, _, run_subtracts, strokes))
                    if after_stroke && *run_subtracts == subtract =>
                {
                    strokes.push(stroke)
                }
                _ => {
                    brushes.push((items.len(), index, item, subtract, vec![stroke]));
                    items.push(None);
                }
            }
            after_stroke = true;
            continue;
        }
        after_stroke = false;
        let mut mask = parse_mask_item(item, MaskAdjustments::default())?;
        if subtract && let Mask::Brush(aggregate) = &mask {
            // A subtracted aggregate's strokes paint what the item removes.
            mask = parse_brush_mask_with_parent_mode(
                item,
                aggregate.name.clone(),
                aggregate.enabled,
                MaskAdjustments::default(),
                false,
            );
        }
        let holds_inversion = matches!(
            mask,
            Mask::Sky(_)
                | Mask::Subject(_)
                | Mask::Background(_)
                | Mask::Radial(_)
                | Mask::Linear(_)
                | Mask::Range(_)
        );
        if inverted && !holds_inversion {
            return None;
        }
        if mask_item_id(attrs).is_none() {
            *mask_fields_mut(&mut mask).0 = format!("{fallback_id}/{index}");
        }
        items.push(Some(CorrectionItem { mask, subtract }));
    }
    for (position, index, first, subtract, strokes) in brushes {
        let attrs = mask_item_attributes(first);
        items[position] = Some(CorrectionItem {
            mask: Mask::Brush(BrushMask {
                id: mask_item_id(attrs).unwrap_or_else(|| format!("{fallback_id}/{index}")),
                name: text_value(attrs, "crs:MaskName")
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| "Brush".to_string()),
                enabled: extract_bool_value(attrs, "crs:MaskActive").unwrap_or(true),
                strokes,
                density: redlnx_float(attrs, "", "MaskFlow").unwrap_or(100.0),
                auto_mask: redlnx_bool(attrs, "", "AutoMask").unwrap_or(false),
                show_overlay: true,
                adjustments: MaskAdjustments::default(),
            }),
            subtract,
        });
    }

    fold_correction(
        CorrectionHead {
            id: text_value(head, "crs:CorrectionSyncID")
                .or_else(|| text_value(head, "crs:CorrectionID")),
            fallback_id,
            name: text_value(head, "crs:CorrectionName"),
            enabled: extract_bool_value(head, "crs:CorrectionActive").unwrap_or(true),
            adjustments: scale_mask_adjustments_by_amount(
                parse_mask_adjustments(correction),
                amount,
            ),
        },
        items.into_iter().collect::<Option<Vec<_>>>()?,
    )
}

pub(crate) fn generate_mask_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("mask-{:x}", ts)
}

/// Decode the scalar sliders of a mask/correction description through the
/// shared codec table (`redlnx_common::mask_codec`): canonical `crs:Local*`
/// tags first, then the raw aliases older RedLnx sidecars carry. Serves both
/// slot-based `<crs:Mask>` items and group-based corrections.
pub(crate) fn parse_mask_adjustments(desc: &str) -> MaskAdjustments {
    let mut adjustments =
        decode_mask_adjustments(MaskTagSource::Xmp, &|tag| extract_float_value(desc, tag));
    adjustments.point_colors = extract_local_point_colors(desc);
    adjustments.native_point_colors = extract_xml_sequence_values(desc, "redlnx:NativePointColors")
        .into_iter()
        .filter_map(|value| serde_json::from_str(&unescape_xml_attr(&value)).ok())
        .collect();
    adjustments.skin_match = extract_xml_sequence_values(desc, "redlnx:SkinMatch")
        .first()
        .and_then(|value| serde_json::from_str(&unescape_xml_attr(value)).ok());
    adjustments.retouch = extract_xml_sequence_values(desc, "redlnx:Retouch")
        .first()
        .is_some_and(|value| value == "True");
    adjustments.curves = extract_local_curves(desc);
    adjustments
}

pub(crate) fn extract_local_point_colors(content: &str) -> Option<PointColorPayload> {
    if !content.contains("LocalPointColors") {
        return None;
    }

    let entries = extract_xml_sequence_values(content, "crs:LocalPointColors");
    if entries.is_empty() {
        return None;
    }

    let variances = extract_xml_sequence_values(content, "crs:LocalColorVariance")
        .into_iter()
        .filter_map(|value| value.parse::<f32>().ok())
        .collect::<Vec<_>>();

    Some(PointColorPayload {
        entries,
        variances,
        translated: extract_bool_value(content, "redlnx:LocalPointColorsTranslated")
            .unwrap_or(false),
    })
}

pub(crate) fn extract_local_curves(content: &str) -> Option<LocalCurvePayload> {
    let main = extract_xml_sequence_values(content, "crs:MainCurve");
    let red = extract_xml_sequence_values(content, "crs:RedCurve");
    let green = extract_xml_sequence_values(content, "crs:GreenCurve");
    let blue = extract_xml_sequence_values(content, "crs:BlueCurve");

    if main.is_empty() && red.is_empty() && green.is_empty() && blue.is_empty() {
        return None;
    }

    Some(LocalCurvePayload {
        main,
        red,
        green,
        blue,
    })
}
