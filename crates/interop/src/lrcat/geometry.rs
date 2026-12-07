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

//! Catalog spot removal, read in the unrotated sensor frame the catalog keeps
//! it in (crop and masks share that frame: `redlnx_common::sensor_geometry`).
//! Measured on reference previews: heal/clone source texture reappears at the
//! target only with sensor-frame coordinates.

pub use redlnx_common::sensor_geometry::{orient_sensor_geometry, sensor_to_oriented};

use crate::lrcat::blob_parse::{
    extract_named_table_block, extract_scalar_table_entries, lua_table_entries_to_attrs,
    split_top_level_table_entries,
};

/// One catalog spot-removal area, still in the sensor frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LrcatSpot {
    pub center: (f32, f32),
    pub source: (f32, f32),
    /// Fraction of the image's LONG side (measured; RedLnx uses the short side
    /// of the canvas).
    pub radius: f32,
    pub feather: f32,
    pub opacity: f32,
    pub clone: bool,
    /// Brush-shaped spots: the painted dabs. `center` is the first dab, the
    /// point the stored source offset is anchored to.
    pub dabs: Vec<(f32, f32)>,
    pub flow: f32,
}

/// Spot removal from `RetouchAreas`, or the pre-2013 `RetouchInfo` circles
/// when a develop carries only those (circles are mirrored into both).
pub fn parse_lrcat_spots(blob: &str) -> Vec<LrcatSpot> {
    let areas: Vec<LrcatSpot> = extract_named_table_block(blob, "RetouchAreas")
        .map(|block| split_top_level_table_entries(&block))
        .unwrap_or_default()
        .iter()
        .filter_map(|area| parse_retouch_area(area))
        .collect();
    if !areas.is_empty() {
        return areas;
    }
    extract_named_table_block(blob, "RetouchInfo")
        .map(|block| split_top_level_table_entries(&block))
        .unwrap_or_default()
        .iter()
        .filter_map(|circle| {
            let attrs = lua_table_entries_to_attrs(circle);
            let number = |key: &str| attrs.get(&format!("crs:{key}"))?.parse::<f32>().ok();
            Some(LrcatSpot {
                center: (number("centerX")?, number("centerY")?),
                source: (number("sourceX")?, number("sourceY")?),
                radius: number("radius")?,
                feather: 0.0,
                opacity: number("opacity").unwrap_or(1.0),
                clone: attrs.get("crs:spotType").map(String::as_str) == Some("clone"),
                dabs: Vec::new(),
                flow: 1.0,
            })
        })
        .collect()
}

fn parse_retouch_area(area: &str) -> Option<LrcatSpot> {
    let attrs = lua_table_entries_to_attrs(area);
    let number = |key: &str| attrs.get(&format!("crs:{key}"))?.parse::<f32>().ok();
    // The source point is stored as `SourceX` / `OffsetY`: on circles it equals
    // the `sourceX` / `sourceY` pair mirrored into `RetouchInfo`.
    let source = (number("SourceX")?, number("OffsetY")?);
    let masks = extract_named_table_block(area, "Masks")?;
    let mut center = None;
    let mut radius = None;
    let mut dabs = Vec::new();
    let mut flow = 1.0;
    for mask in split_top_level_table_entries(&masks) {
        let mask_attrs = lua_table_entries_to_attrs(&mask);
        let mask_number = |key: &str| mask_attrs.get(&format!("crs:{key}"))?.parse::<f32>().ok();
        if mask_number("MaskValue") == Some(0.0) {
            continue;
        }
        match mask_attrs.get("crs:What").map(String::as_str) {
            Some("Mask/Ellipse") => {
                center = center.or(Some((mask_number("X")?, mask_number("Y")?)));
                radius = radius.or(match (mask_number("SizeX"), mask_number("SizeY")) {
                    (Some(x), Some(y)) => Some(x.max(y)),
                    (x, y) => x.or(y),
                });
            }
            Some("Mask/Paint") => {
                let stroke: Vec<(f32, f32)> = extract_named_table_block(&mask, "Dabs")
                    .map(|block| extract_scalar_table_entries(&block))
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|dab| {
                        let mut coords = dab.strip_prefix("d ")?.split_whitespace();
                        Some((coords.next()?.parse().ok()?, coords.next()?.parse().ok()?))
                    })
                    .collect();
                center = center.or(stroke.first().copied());
                radius = radius.or(mask_number("Radius"));
                flow = mask_number("Flow").unwrap_or(1.0);
                dabs.extend(stroke);
            }
            _ => {}
        }
    }
    Some(LrcatSpot {
        center: center?,
        source,
        radius: radius?,
        feather: number("Feather").unwrap_or(0.0),
        opacity: number("Opacity").unwrap_or(1.0),
        clone: attrs.get("crs:SpotType").map(String::as_str) == Some("clone"),
        dabs,
        flow,
    })
}
