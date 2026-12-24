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

//! XMP sidecar parser (`crs:` develop settings). Public entry points live
//! here, per-concern parsing in the sibling submodules.

mod basic;
mod camera;
mod colour;
mod detail;
mod doc;
mod effects;
mod extract;
mod geometry;
mod gps;
pub(crate) mod keywords;
mod lr_preset;
// `pub(crate)`: the writer's merge reads a single on-disk mask item back
// through this parser to tell an in-app edit from untouched foreign text
// (`xmp_writer::masks::parse_disk_mask_item`).
pub(crate) mod masks;
mod metadata;
mod native;
mod poison;

use basic::*;
use camera::*;
use colour::*;
use detail::*;
use doc::*;
use effects::*;
use geometry::*;
use masks::*;
use native::*;

use redlnx_common::{DevelopSettings, FilmSimulation, Result, masking::Mask};
use std::path::Path;

// Public so a negative-clarity sweep renders what the import produces.
pub use basic::translate_negative_clarity;
pub use gps::parse_xmp_gps_content;
pub use keywords::{XmpKeywords, parse_xmp_keywords, parse_xmp_keywords_content};
pub use lr_preset::{LrPreset, parse_lr_preset, parse_lr_preset_file};
pub use metadata::{
    XmpImportGrading, XmpMetadata, parse_import_grading, parse_xmp_metadata_content,
};
pub use poison::{detect_ai_training_poison_content, detect_ai_training_poison_path};

/// Parse an XMP file and extract its `crs:` develop settings.
pub fn parse_xmp(path: &Path) -> Result<DevelopSettings> {
    let content = std::fs::read_to_string(path).map_err(redlnx_common::PhotoStyleError::Io)?;

    parse_xmp_content(&content)
}

pub fn parse_xmp_with_metadata(path: &Path) -> Result<(DevelopSettings, XmpMetadata)> {
    let content = std::fs::read_to_string(path).map_err(redlnx_common::PhotoStyleError::Io)?;
    let adjustments = parse_xmp_content(&content)?;
    let metadata = parse_xmp_metadata_content(&content);
    Ok((adjustments, metadata))
}

/// The render version a RedLnx develop write saved the sidecar under
/// (`redlnx:RenderVersion`); `None` when it carries none or cannot be read.
pub fn saved_render_version(path: &Path) -> Option<u32> {
    let content = std::fs::read_to_string(path).ok()?;
    extract::extract_string_value(&content, crate::xmp_writer::RENDER_VERSION_ATTR)?
        .parse()
        .ok()
}

/// The film simulation a sidecar's content names, in any form the parser reads.
pub(crate) fn film_simulation_of(content: &str) -> Option<FilmSimulation> {
    parse_film_simulation(&XmpDoc::parse(content))
}

/// Parse XMP content from a string.
pub fn parse_xmp_content(content: &str) -> Result<DevelopSettings> {
    // One tokenizing pass: Description-scoped attribute/element maps. The
    // raw string survives inside `doc` for the block-anchored scanners
    // (masks, curve blocks, rdf:Seq sequences).
    let doc = XmpDoc::parse(content);
    let mut adjustments = parse_doc(&doc)?;
    // Crop and masks sit in the unrotated sensor frame of the photo the
    // sidecar names the orientation of (`redlnx_common::sensor_geometry`).
    // That orientation is the frame the edit shows, a rotation included.
    if let Some(orientation) = extract_int_value(&doc, "tiff:Orientation") {
        let orientation = orientation.clamp(0, 8) as u16;
        redlnx_common::sensor_geometry::orient_sensor_geometry(&mut adjustments, orientation);
        adjustments.transform.orientation = (1..=8).contains(&orientation).then_some(orientation);
    }
    Ok(adjustments)
}

/// Parse develop settings already extracted as a `key → value` attribute map
/// (keys in the `crs:`-prefixed wire form), for non-XML sources (the `.lrcat`
/// Lua blob, `.lrtemplate` presets) through the same field pipeline as
/// sidecar XMP. Mask/curve block scanners see an empty raw document;
/// block-shaped payloads are the caller's job.
pub fn parse_develop_attrs(
    attrs: std::collections::HashMap<String, String>,
) -> Result<DevelopSettings> {
    parse_doc(&XmpDoc::from_attrs(attrs))
}

fn parse_doc(content: &XmpDoc<'_>) -> Result<DevelopSettings> {
    let mut adjustments = DevelopSettings::default();

    // Basic adjustments + detail panel (sharpening + noise reduction)
    apply_basic_adjustments(content, &mut adjustments);
    apply_detail_adjustments(content, &mut adjustments);

    // Parse tone curve (master + RGB channels + parametric)
    if let Some(curve) = extract_tone_curve_for_tag(content, "ToneCurvePV2012") {
        adjustments.tone_curve = curve;
    }
    apply_tone_curve_settings(content, &mut adjustments);

    apply_hsl_adjustments(content, &mut adjustments);

    // Parse split toning / color grading
    apply_split_toning(content, &mut adjustments);
    apply_point_colors(content, &mut adjustments);

    apply_calibration(content, &mut adjustments);

    // Parse lens corrections (profile + manual + defringe)
    apply_lens_corrections(content, &mut adjustments);

    // Parse creative effects (grain + vignette)
    apply_effects(content, &mut adjustments);
    apply_lens_blur(content, &mut adjustments);

    if let Some(dr) = parse_dynamic_range(content) {
        adjustments.dynamic_range = dr;
    }

    // Parse camera profile + EXIF shooting metadata
    apply_camera_metadata(content, &mut adjustments);

    let metadata = metadata::metadata_from_doc(content);
    adjustments.rating = metadata.rating;
    adjustments.label = metadata.label;
    adjustments.pick_status = metadata.pick_status;

    if let Some(film_sim) = parse_film_simulation(content) {
        adjustments.film_simulation = Some(film_sim);
    }
    apply_film_controls(content, &mut adjustments);

    // Parse crop settings (nested in transform)
    adjustments.transform.crop = parse_crop_settings(content);

    // Parse upright/straightening (nested in transform)
    adjustments.transform.upright_mode = parse_upright_mode(content);
    apply_transform_adjustments(content, &mut adjustments);

    // Every mask lands in `masks`, in document order (as in the .lrcat
    // parser): the one list the render and the develop panel read. A `crs:`
    // subject, sky or background mask carries no usable pixels; RedLnx's own
    // models draw it.
    adjustments.masks.extend(parse_masks(content.raw));
    apply_range_mask_map_info(content.raw, &mut adjustments.masks);
    apply_editor_mask_stack_order(content, &mut adjustments);

    // A foreign `crs:` develop carries 3/5 of Contrast as chroma contrast and a
    // far weaker grain (its 100 is RedLnx's 20); a RedLnx sidecar writes its
    // own.
    if !content.raw.contains("xmlns:redlnx") {
        adjustments.chroma_contrast = (adjustments.contrast as f32 * 0.6).round() as i32;
        let grain = &mut adjustments.grain;
        if grain.enabled {
            for value in [&mut grain.amount, &mut grain.size, &mut grain.roughness] {
                *value = 2.0 * value.max(0.0).sqrt();
            }
            grain.film_type = redlnx_common::FilmGrainType::IlfordDelta;
        }
    }

    // RedLnx-native controls last: they win over any import fallback (e.g.
    // the negative-clarity → soften/bloom translation).
    apply_redlnx_native(content, &mut adjustments);

    Ok(adjustments)
}

fn apply_editor_mask_stack_order(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    // Only editor-written sidecars carry this sequence. Masks absent from it
    // follow the named ones in document order; unknown and duplicate IDs cannot
    // consume masks.
    let order = extract_xml_sequence_values(content, "redlnx:MaskStackOrder")
        .into_iter()
        .map(|id| unescape_xml_attr(&id))
        .collect::<Vec<_>>();
    if order.is_empty() {
        return;
    }

    let mut available = std::mem::take(&mut adjustments.masks);

    let mut ordered = Vec::new();
    let mut claimed = std::collections::HashSet::new();
    for id in order {
        if !claimed.insert(id.clone()) {
            continue;
        }
        if let Some(index) = available.iter().position(|mask| mask_id(mask) == id) {
            ordered.push(available.remove(index));
        }
    }

    ordered.extend(available);
    adjustments.masks = ordered;
}

fn mask_id(mask: &Mask) -> &str {
    match mask {
        Mask::Subject(mask) => &mask.id,
        Mask::Sky(mask) => &mask.id,
        Mask::Background(mask) => &mask.id,
        Mask::Radial(mask) => &mask.id,
        Mask::Linear(mask) => &mask.id,
        Mask::Brush(mask) => &mask.id,
        Mask::Range(mask) => &mask.id,
        Mask::DepthRange(mask) => &mask.id,
        Mask::Combined(mask) => &mask.id,
    }
}

#[cfg(test)]
#[path = "../xmp_parser_tests.rs"]
mod tests;
