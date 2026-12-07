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

//! lrcat mask, point-colour and local-curve extraction.
//!
//! Walks the local-correction tables, reads each correction as one mask
//! (its items: sky / subject / people / object / background / linear /
//! radial / range / brush), scales local adjustments by the correction
//! amount, and applies point colours, local curves and range-mask map info
//! onto the `DevelopSettings`.

use std::collections::HashMap;

use redlnx_common::{
    BackgroundMask, DevelopSettings, PointColorPayload, SkyMask, SubjectMask,
    mask_codec::{
        CorrectionHead, CorrectionItem, CrsImageMask, MaskTagSource, classify_crs_image_mask,
        crs_object_options, crs_people_part, decode_luminance_range_quad, decode_mask_adjustments,
        fold_correction, scale_mask_adjustments_by_amount,
    },
    masking::{
        BrushMask, BrushPoint, BrushStroke, LEGACY_SKY_FEATHER_PX, LEGACY_SKY_RASTER_SHORT_SIDE,
        LEGACY_SUBJECT_FEATHER_PX, LEGACY_SUBJECT_RASTER_SHORT_SIDE, LandscapeRegion, LinearMask,
        LocalCurvePayload, Mask, MaskAdjustments, ObjectPrompt, PeopleMaskOptions, PersonReference,
        RadialMask, RangeMask, RangeMaskMapInfo, SubjectSelection,
    },
    utils::{normalize_mask_unit_interval, parse_bool_str},
};

use crate::lrcat::blob_parse::{
    collapse_internal_whitespace, extract_bool_setting_value, extract_float_setting_value,
    extract_int_setting_value, extract_named_table_block, extract_scalar_table_entries,
    extract_setting_value, lua_table_entries_to_attrs, split_top_level_table_entries,
};

/// Tables holding local corrections: mask groups, and the older per-tool
/// tables, which share the correction shape.
pub(crate) const LOCAL_CORRECTION_TABLES: [&str; 4] = [
    "MaskGroupBasedCorrections",
    "GradientBasedCorrections",
    "CircularGradientBasedCorrections",
    "PaintBasedCorrections",
];

pub(crate) fn apply_local_corrections(blob: &str, adjustments: &mut DevelopSettings) {
    for table in LOCAL_CORRECTION_TABLES {
        let Some(corrections) = extract_named_table_block(blob, table) else {
            continue;
        };
        for correction in split_top_level_table_entries(&corrections) {
            apply_lrcat_correction(&correction, adjustments);
        }
    }
}

fn apply_lrcat_correction(correction: &str, adjustments: &mut DevelopSettings) {
    if extract_bool_setting_value(correction, "CorrectionActive") == Some(false) {
        return;
    }
    let fallback_id = format!("lrcat-mask-{}", adjustments.masks.len());
    if let Some(mask) = parse_lrcat_correction(correction, &fallback_id) {
        adjustments.masks.push(mask);
    }
}

/// One correction as one mask, by the sidecar parser's rules
/// (`redlnx_common::mask_codec::fold_correction`): `None` when any item is one
/// RedLnx cannot represent.
fn parse_lrcat_correction(correction: &str, fallback_id: &str) -> Option<Mask> {
    let correction_amount = extract_float_setting_value(correction, "CorrectionAmount")
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let local_adjustments = scale_mask_adjustments_by_amount(
        parse_local_mask_adjustments(correction),
        correction_amount,
    );
    let correction_masks = extract_named_table_block(correction, "CorrectionMasks")?;
    let head = lua_table_entries_to_attrs(correction);

    // Strokes listed straight in the correction are brushes: a run of
    // strokes with one blend mode is one brush that adds or subtracts, where
    // its first stroke is.
    let mut items: Vec<Option<CorrectionItem>> = Vec::new();
    type StrokeRun = (
        usize,
        usize,
        HashMap<String, String>,
        bool,
        Vec<BrushStroke>,
    );
    let mut brushes: Vec<StrokeRun> = Vec::new();
    let mut after_stroke = false;
    for (index, component) in split_top_level_table_entries(&correction_masks)
        .iter()
        .enumerate()
    {
        // Only a component's own scalars: an aggregate lists its strokes, and
        // an Objects item its gesture, with their own `What`, before its own
        // in the blob's sorted key order.
        let attrs = lua_table_entries_to_attrs(component);
        let what = attrs.get("crs:What")?.to_lowercase();
        let subtract = match attrs.get("crs:MaskBlendMode").map(String::as_str) {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => return None,
        };
        let flag = |key: &str| {
            attrs
                .get(key)
                .and_then(|value| parse_bool_str(value))
                .unwrap_or(false)
        };
        let inverted = flag("crs:Flipped") ^ flag("crs:MaskInverted");
        if what.contains("mask/paint") {
            if inverted {
                return None;
            }
            let erases = attrs
                .get("crs:MaskValue")
                .and_then(|value| value.parse::<f32>().ok())
                == Some(0.0);
            let stroke = BrushStroke {
                eraser: erases,
                ..parse_lrcat_brush_stroke(component, false)?
            };
            match brushes.last_mut() {
                Some((_, _, _, run_subtracts, strokes))
                    if after_stroke && *run_subtracts == subtract =>
                {
                    strokes.push(stroke)
                }
                _ => {
                    brushes.push((items.len(), index, attrs, subtract, vec![stroke]));
                    items.push(None);
                }
            }
            after_stroke = true;
            continue;
        }
        after_stroke = false;
        let item_id = attrs
            .get("crs:MaskID")
            .or_else(|| attrs.get("crs:MaskSyncID"))
            .cloned()
            .unwrap_or_else(|| format!("{fallback_id}/{index}"));
        let mask = if what.contains("mask/aggregate") {
            // A subtracted aggregate's strokes paint what the item removes.
            let eraser = !subtract
                && (attrs
                    .get("crs:MaskBlendMode")
                    .is_some_and(|mode| mode != "0")
                    || attrs
                        .get("crs:MaskValue")
                        .and_then(|value| parse_bool_str(value))
                        == Some(false));
            if inverted {
                return None;
            }
            Mask::Brush(BrushMask {
                id: item_id,
                name: attrs
                    .get("crs:MaskName")
                    .filter(|name| !name.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| "Brush".to_string()),
                enabled: attrs
                    .get("crs:MaskActive")
                    .and_then(|value| parse_bool_str(value))
                    .unwrap_or(true),
                strokes: extract_named_table_block(component, "Masks")
                    .map(|masks| split_top_level_table_entries(&masks))
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|stroke| parse_lrcat_brush_stroke(stroke, eraser))
                    .collect(),
                ..BrushMask::default()
            })
        } else {
            parse_lrcat_mask(component, &attrs, item_id, inverted)?
        };
        items.push(Some(CorrectionItem { mask, subtract }));
    }
    for (position, index, attrs, subtract, strokes) in brushes {
        items[position] = Some(CorrectionItem {
            mask: Mask::Brush(BrushMask {
                id: attrs
                    .get("crs:MaskID")
                    .or_else(|| attrs.get("crs:MaskSyncID"))
                    .cloned()
                    .unwrap_or_else(|| format!("{fallback_id}/{index}")),
                name: attrs
                    .get("crs:MaskName")
                    .filter(|name| !name.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| "Brush".to_string()),
                enabled: attrs
                    .get("crs:MaskActive")
                    .and_then(|value| parse_bool_str(value))
                    .unwrap_or(true),
                strokes,
                ..BrushMask::default()
            }),
            subtract,
        });
    }

    fold_correction(
        CorrectionHead {
            id: head
                .get("crs:CorrectionSyncID")
                .or_else(|| head.get("crs:CorrectionID"))
                .cloned(),
            fallback_id: fallback_id.to_string(),
            name: head.get("crs:CorrectionName").cloned(),
            enabled: true,
            adjustments: local_adjustments,
        },
        items.into_iter().collect::<Option<Vec<_>>>()?,
    )
}

/// One `Mask/Paint` stroke, read with the sidecar parser's conventions: dabs
/// are `d x y` in normalized image space, `Radius` stays normalized (a
/// gesture's `r` dab names it when `Radius` is zero), and a stroke with
/// `MaskValue = 0` or a non-zero blend mode erases.
fn parse_lrcat_brush_stroke(stroke: &str, parent_eraser: bool) -> Option<BrushStroke> {
    let attrs = lua_table_entries_to_attrs(stroke);
    let scalar = |key: &str| {
        attrs
            .get(&format!("crs:{key}"))
            .and_then(|value| value.parse::<f32>().ok())
    };
    let (dabs, dab_radius) = parse_lrcat_dabs(stroke)?;
    let points: Vec<BrushPoint> = dabs
        .into_iter()
        .enumerate()
        .map(|(index, [x, y])| BrushPoint {
            x,
            y,
            pressure: 1.0,
            timestamp: index as u64,
        })
        .collect();
    if points.is_empty() {
        return None;
    }

    Some(BrushStroke {
        points,
        size: match (scalar("Radius"), dab_radius) {
            (Some(radius), _) if radius > 0.0 => radius,
            (_, Some(radius)) => radius,
            (radius, None) => radius.unwrap_or(0.1),
        },
        feather: scalar("CenterWeight")
            .map(|value| (value * 100.0).clamp(0.0, 100.0))
            .unwrap_or(50.0),
        flow: scalar("Flow")
            .map(|value| (value * 100.0).clamp(0.0, 100.0))
            .unwrap_or(100.0),
        eraser: parent_eraser
            || scalar("MaskValue") == Some(0.0)
            || scalar("MaskBlendMode").is_some_and(|mode| mode != 0.0),
    })
}

/// A stroke's `M`/`d`/`m`/`D` dab positions and the radius of its first `r`
/// dab.
fn parse_lrcat_dabs(stroke: &str) -> Option<(Vec<[f32; 2]>, Option<f32>)> {
    let mut points = Vec::new();
    let mut radius = None;
    for dab in extract_named_table_block(stroke, "Dabs")
        .map(|dabs| extract_scalar_table_entries(&dabs))
        .unwrap_or_default()
    {
        let dab = dab.trim();
        if let Some(value) = dab.strip_prefix("r ") {
            let value = value.trim().parse::<f32>().ok()?;
            radius.get_or_insert(value);
            continue;
        }
        let Some(payload) = ["M ", "d ", "m ", "D "]
            .iter()
            .find_map(|prefix| dab.strip_prefix(prefix))
        else {
            continue;
        };
        let mut coords = payload.split_whitespace().map(str::parse::<f32>);
        points.push([coords.next()?.ok()?, coords.next()?.ok()?]);
    }
    Some((points, radius))
}

/// `ReferencePoint = "x y"`.
fn lrcat_reference_point(attrs: &HashMap<String, String>) -> Option<[f32; 2]> {
    let mut values = attrs
        .get("crs:ReferencePoint")?
        .split_whitespace()
        .map(str::parse::<f32>);
    Some([values.next()?.ok()?, values.next()?.ok()?])
}

/// The entries of a nested list of tables, each as its own scalars.
fn lrcat_table_list(blob: &str, key: &str) -> Vec<HashMap<String, String>> {
    extract_named_table_block(blob, key)
        .map(|block| {
            split_top_level_table_entries(&block)
                .iter()
                .map(|entry| lua_table_entries_to_attrs(entry))
                .collect()
        })
        .unwrap_or_default()
}

/// The persons a People item names and the bounds of every person found.
fn lrcat_person_instances(mask_blob: &str) -> Option<(Vec<i32>, Vec<[f32; 4]>)> {
    let ids = match lrcat_table_list(mask_blob, "InstanceIDs") {
        tables if !tables.is_empty() => tables
            .iter()
            .map(|table| table.get("crs:InstanceID")?.parse::<f32>().ok())
            .map(|id| id.map(|id| id.round() as i32))
            .collect::<Option<Vec<_>>>()?,
        _ => extract_named_table_block(mask_blob, "InstanceIDs")
            .map(|block| extract_scalar_table_entries(&block))
            .unwrap_or_default()
            .iter()
            .map(|id| id.parse::<f32>().ok().map(|id| id.round() as i32))
            .collect::<Option<Vec<_>>>()?,
    };
    let bounds = lrcat_table_list(mask_blob, "InstanceBounds")
        .iter()
        .map(|table| {
            let side = |key: &str| table.get(key)?.parse::<f32>().ok();
            Some([
                side("crs:Left")?,
                side("crs:Top")?,
                side("crs:Right")?,
                side("crs:Bottom")?,
            ])
        })
        .collect::<Option<Vec<_>>>()?;
    Some((ids, bounds))
}

/// The gesture an Objects item was found from.
fn lrcat_object_prompt(mask_blob: &str) -> Option<ObjectPrompt> {
    let gesture = extract_named_table_block(mask_blob, "Gesture")?;
    let mut points = Vec::new();
    let mut radius = None;
    for stroke in split_top_level_table_entries(&gesture) {
        let (dabs, dab_radius) = parse_lrcat_dabs(&stroke)?;
        points.extend(dabs);
        radius = radius.or(dab_radius).or_else(|| {
            lua_table_entries_to_attrs(&stroke)
                .get("crs:Radius")
                .and_then(|value| value.parse::<f32>().ok())
        });
    }
    (!points.is_empty()).then(|| ObjectPrompt {
        points,
        radius: radius.unwrap_or(0.0),
    })
}

/// One item that is not a brush, with default adjustments: the correction
/// carries them.
fn parse_lrcat_mask(
    mask_blob: &str,
    attrs: &HashMap<String, String>,
    mask_id: String,
    inverted: bool,
) -> Option<Mask> {
    let mask_name = attrs.get("crs:MaskName").cloned().unwrap_or_default();
    let enabled = attrs
        .get("crs:MaskActive")
        .or_else(|| attrs.get("crs:MaskValue"))
        .and_then(|value| parse_bool_str(value))
        .unwrap_or(true);
    let scalar = |key: &str| {
        attrs
            .get(&format!("crs:{key}"))
            .and_then(|value| value.parse::<f32>().ok())
    };
    let named = |default: &str| {
        if mask_name.trim().is_empty() {
            default.to_string()
        } else {
            mask_name.clone()
        }
    };
    let subject_adjustments = || {
        MaskAdjustments::default()
            .with_legacy_feather(LEGACY_SUBJECT_FEATHER_PX, LEGACY_SUBJECT_RASTER_SHORT_SIDE)
    };

    let mask = match infer_lrcat_mask_type(mask_blob, attrs)? {
        LrcatMaskType::Sky(region) => Mask::Sky(SkyMask {
            id: mask_id,
            name: named("Sky"),
            enabled,
            density: 100.0,
            include_horizon: true,
            horizon_blend: 50.0,
            invert: inverted,
            region,
            adjustments: MaskAdjustments::default()
                .with_legacy_feather(LEGACY_SKY_FEATHER_PX, LEGACY_SKY_RASTER_SHORT_SIDE),
        }),
        LrcatMaskType::Subject => Mask::Subject(SubjectMask {
            id: mask_id,
            name: named("Subject"),
            enabled,
            density: 100.0,
            invert: inverted,
            people_options: PeopleMaskOptions {
                reference: lrcat_reference_point(attrs).map(|point| PersonReference {
                    point: Some(point),
                    bounds: None,
                }),
                ..PeopleMaskOptions::default()
            },
            adjustments: subject_adjustments(),
            ..SubjectMask::default()
        }),
        LrcatMaskType::People => {
            let (ids, bounds) = lrcat_person_instances(mask_blob)?;
            let subtype = scalar("MaskSubType")?.round() as i32;
            let category = scalar("MaskSubCategoryID").map(|value| value.round() as i32);
            Mask::Subject(SubjectMask {
                id: mask_id,
                name: named("People"),
                enabled,
                density: 100.0,
                invert: inverted,
                people_options: crs_people_part(
                    subtype,
                    category,
                    lrcat_reference_point(attrs),
                    &ids,
                    &bounds,
                )?,
                selection: SubjectSelection::People,
                adjustments: subject_adjustments(),
            })
        }
        LrcatMaskType::Object => Mask::Subject(SubjectMask {
            id: mask_id,
            name: named("Object"),
            enabled,
            density: 100.0,
            invert: inverted,
            people_options: crs_object_options(lrcat_reference_point(attrs)),
            selection: SubjectSelection::Object(lrcat_object_prompt(mask_blob)?),
            adjustments: subject_adjustments(),
        }),
        LrcatMaskType::Background => Mask::Background(BackgroundMask {
            id: mask_id,
            name: named("Background"),
            enabled,
            density: 100.0,
            invert: inverted,
            adjustments: subject_adjustments(),
            ..BackgroundMask::default()
        }),
        LrcatMaskType::LinearGradient => {
            // `Full` selects fully, `Zero` not at all: the full end is `start`.
            let start_x = scalar("FullX").unwrap_or(0.0);
            let start_y = scalar("FullY").unwrap_or(0.0);
            let end_x = scalar("ZeroX").unwrap_or(0.0);
            let end_y = scalar("ZeroY").unwrap_or(1.0);
            let width = ((end_x - start_x).powi(2) + (end_y - start_y).powi(2)).sqrt();
            Mask::Linear(LinearMask {
                id: mask_id,
                name: named("Linear Gradient"),
                enabled,
                start_x,
                start_y,
                end_x,
                end_y,
                width: width.clamp(0.0, 1.0),
                angle: (end_y - start_y).atan2(end_x - start_x).to_degrees(),
                invert: inverted,
                adjustments: MaskAdjustments::default(),
            })
        }
        LrcatMaskType::RadialGradient => {
            let left = scalar("Left").unwrap_or(0.2);
            let top = scalar("Top").unwrap_or(0.2);
            let right = scalar("Right").unwrap_or(0.8);
            let bottom = scalar("Bottom").unwrap_or(0.8);
            let width = (right - left).abs();
            let height = (bottom - top).abs();
            Mask::Radial(RadialMask {
                id: mask_id,
                name: named("Radial Gradient"),
                enabled,
                center_x: (left + right) * 0.5,
                center_y: (top + bottom) * 0.5,
                radius: width.max(height) * 0.5,
                feather: normalize_mask_unit_interval(scalar("Feather").unwrap_or(50.0)),
                angle: scalar("Angle").unwrap_or(0.0),
                aspect_ratio: if height.abs() > f32::EPSILON {
                    width / height
                } else {
                    1.0
                },
                invert: inverted,
                adjustments: MaskAdjustments::default(),
            })
        }
        LrcatMaskType::Range => {
            if inverted {
                return None;
            }
            parse_lrcat_range_mask(
                mask_blob,
                mask_id,
                mask_name,
                enabled,
                MaskAdjustments::default(),
            )
        }
    };
    Some(mask)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LrcatMaskType {
    Sky(LandscapeRegion),
    Subject,
    People,
    Object,
    Background,
    LinearGradient,
    RadialGradient,
    Range,
}

fn infer_lrcat_mask_type(
    mask_blob: &str,
    attrs: &HashMap<String, String>,
) -> Option<LrcatMaskType> {
    let int = |key: &str| {
        attrs
            .get(key)
            .and_then(|value| value.parse::<f32>().ok())
            .map(|value| value.round() as i32)
    };
    let subtype = int("crs:MaskSubType");
    let what = attrs
        .get("crs:What")
        .map(|what| what.to_lowercase())
        .unwrap_or_default();
    let name = attrs
        .get("crs:MaskName")
        .map(|name| name.to_lowercase())
        .unwrap_or_default();

    if what.contains("mask/circulargradient") {
        return Some(LrcatMaskType::RadialGradient);
    }
    if what.contains("mask/gradient") {
        return Some(LrcatMaskType::LinearGradient);
    }
    if what.contains("mask/rangemask") {
        return Some(LrcatMaskType::Range);
    }

    if what.contains("mask/image") {
        let category = int("crs:MaskSubCategoryID");
        return match classify_crs_image_mask(
            subtype,
            category,
            extract_named_table_block(mask_blob, "Gesture").is_some(),
        )? {
            CrsImageMask::Subject => Some(LrcatMaskType::Subject),
            CrsImageMask::Sky => Some(LrcatMaskType::Sky(LandscapeRegion::Sky)),
            CrsImageMask::Landscape(region) => Some(LrcatMaskType::Sky(region)),
            CrsImageMask::Background => Some(LrcatMaskType::Background),
            CrsImageMask::People => Some(LrcatMaskType::People),
            CrsImageMask::Object => Some(LrcatMaskType::Object),
        };
    } else if !name.contains("cielo")
        && !name.contains("soggetto")
        && !name.contains("sfondo")
        && !name.contains("sky")
        && !name.contains("subject")
        && !name.contains("background")
    {
        return None;
    }

    match subtype {
        Some(2) => Some(LrcatMaskType::Sky(LandscapeRegion::Sky)),
        Some(1) => Some(LrcatMaskType::Subject),
        Some(0) => Some(LrcatMaskType::Background),
        _ if name.contains("cielo") || name.contains("sky") => {
            Some(LrcatMaskType::Sky(LandscapeRegion::Sky))
        }
        _ if name.contains("soggetto") || name.contains("subject") || name.contains("people") => {
            Some(LrcatMaskType::Subject)
        }
        _ if name.contains("sfondo") || name.contains("background") => {
            Some(LrcatMaskType::Background)
        }
        _ => None,
    }
}

/// Decode the scalar sliders of a correction blob through the shared codec
/// table (`redlnx_common::mask_codec`); raw aliases are XMP-only (the blob
/// extractor matches keys by substring).
fn parse_local_mask_adjustments(correction_blob: &str) -> MaskAdjustments {
    let mut adjustments = decode_mask_adjustments(MaskTagSource::Lrcat, &|tag| {
        extract_float_setting_value(correction_blob, tag)
    });
    adjustments.point_colors = extract_local_point_colors_from_lrcat(correction_blob);
    adjustments.curves = extract_local_curves_from_lrcat(correction_blob);
    adjustments
}

fn parse_lrcat_range_mask(
    mask_blob: &str,
    mask_id: String,
    mask_name: String,
    enabled: bool,
    adjustments: MaskAdjustments,
) -> Mask {
    let range_block =
        extract_named_table_block(mask_blob, "CorrectionRangeMask").unwrap_or_default();
    let type_id = extract_int_setting_value(&range_block, "Type");
    let sample_type = extract_int_setting_value(&range_block, "SampleType");
    let invert = extract_bool_setting_value(&range_block, "Invert").unwrap_or(false);
    let point_models = extract_named_table_block(&range_block, "PointModels")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    let color_amount = extract_float_setting_value(&range_block, "ColorAmount").unwrap_or(0.0);
    let lum_range = extract_setting_value(&range_block, "LumRange");
    let depth_sample_info = extract_setting_value(&range_block, "LuminanceDepthSampleInfo");

    let color_range = redlnx_common::masking::ColorRange {
        enabled: type_id == Some(1) || !point_models.is_empty(),
        color_amount,
        sample_type,
        point_models,
        invert,
        ..Default::default()
    };

    let mut luminance_range = redlnx_common::masking::LuminanceRange::default();
    if let Some(raw) = lum_range.clone() {
        luminance_range = decode_luminance_range_quad(raw, sample_type, depth_sample_info, invert);
    }

    Mask::Range(RangeMask {
        id: mask_id,
        name: if mask_name.trim().is_empty() {
            "Range".to_string()
        } else {
            mask_name
        },
        enabled,
        color_range,
        luminance_range,
        smoothness: 50.0,
        refinement: 50.0,
        show_overlay: true,
        raw: redlnx_common::masking::RangeMaskPayload {
            type_id,
            version: extract_int_setting_value(&range_block, "Version"),
            map_info: None,
        },
        adjustments,
    })
}

pub(crate) fn apply_range_mask_map_info_from_lrcat(blob: &str, adjustments: &mut DevelopSettings) {
    let Some(range_block) = extract_named_table_block(blob, "RangeMaskMapInfo") else {
        return;
    };
    let Some(inner) = extract_named_table_block(&range_block, "RangeMaskMapInfo") else {
        return;
    };
    let lum_eq = extract_named_table_block(&inner, "LumEq")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    let map_info = RangeMaskMapInfo {
        rgb_min: extract_setting_value(&inner, "RGBMin"),
        rgb_max: extract_setting_value(&inner, "RGBMax"),
        lab_min: extract_setting_value(&inner, "LabMin"),
        lab_max: extract_setting_value(&inner, "LabMax"),
        lum_eq,
    };

    for mask in &mut adjustments.masks {
        if let Mask::Range(range) = mask {
            range.raw.map_info = Some(map_info.clone());
        }
    }
}

pub(crate) fn apply_point_colors_from_lrcat(blob: &str, adjustments: &mut DevelopSettings) {
    let entries = extract_named_table_block(blob, "PointColors")
        .map(|block| extract_point_color_entries_from_lrcat(&block))
        .unwrap_or_default();
    if entries.is_empty() {
        return;
    }

    let variances = extract_named_table_block(blob, "ColorVariance")
        .map(|block| {
            extract_scalar_table_entries(&block)
                .into_iter()
                .filter_map(|value| value.parse::<f32>().ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    adjustments.point_colors = Some(PointColorPayload {
        entries,
        variances,
        translated: false,
    });
}

fn extract_point_color_entries_from_lrcat(table_inner: &str) -> Vec<String> {
    let structured = split_top_level_table_entries(table_inner)
        .into_iter()
        .map(|entry| collapse_internal_whitespace(&entry))
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>();
    if !structured.is_empty() {
        return structured;
    }

    extract_scalar_table_entries(table_inner)
}

fn extract_local_point_colors_from_lrcat(blob: &str) -> Option<PointColorPayload> {
    let entries = extract_named_table_block(blob, "LocalPointColors")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    if entries.is_empty() {
        return None;
    }

    let variances = extract_named_table_block(blob, "LocalColorVariance")
        .map(|block| {
            extract_scalar_table_entries(&block)
                .into_iter()
                .filter_map(|value| value.parse::<f32>().ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(PointColorPayload {
        entries,
        variances,
        translated: false,
    })
}

fn extract_local_curves_from_lrcat(blob: &str) -> Option<LocalCurvePayload> {
    let main = extract_named_table_block(blob, "MainCurve")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    let red = extract_named_table_block(blob, "RedCurve")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    let green = extract_named_table_block(blob, "GreenCurve")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();
    let blue = extract_named_table_block(blob, "BlueCurve")
        .map(|block| extract_scalar_table_entries(&block))
        .unwrap_or_default();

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
