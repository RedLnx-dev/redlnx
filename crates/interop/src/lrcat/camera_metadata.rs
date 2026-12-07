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

//! Per-image camera metadata harvesting.
//!
//! Reads make/model/ISO/focal/aperture/shutter/capture-date, GPS and flash from
//! `AgHarvestedExifMetadata` and `Adobe_images`, resolves interned camera-model
//! references, and infers the manufacturer from the model name (JSON alias map
//! plus a prefix heuristic).
//!
//! Of the six EXIF fields the RedLnx chain extracts, the catalog stores only
//! `flashFired` (and `fileFormat`, read elsewhere): metering mode, white
//! balance and software have no column in any schema version.

use rusqlite::Connection;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::lrcat::catalog::{
    has_table, normalize_lrcat_aperture, normalize_lrcat_shutter_speed, normalize_optional_text,
    pick_column, quote_ident, table_columns, value_ref_to_capture_date, value_ref_to_f32,
    value_ref_to_f64, value_ref_to_i64, value_ref_to_string, value_ref_to_u32,
};
use crate::lrcat::types::{CameraMetadata, CameraModelLookup};

pub(crate) fn load_camera_metadata_map(
    conn: &Connection,
) -> Result<HashMap<i64, CameraMetadata>, String> {
    let mut metadata: HashMap<i64, CameraMetadata> = HashMap::new();
    load_camera_metadata_from_harvested_exif(conn, &mut metadata)?;
    load_camera_metadata_from_lrcat_images(conn, &mut metadata)?;
    Ok(metadata)
}

fn load_camera_metadata_from_harvested_exif(
    conn: &Connection,
    out: &mut HashMap<i64, CameraMetadata>,
) -> Result<(), String> {
    const EXIF_TABLE: &str = "AgHarvestedExifMetadata";
    if !has_table(conn, EXIF_TABLE)? {
        return Ok(());
    }

    let columns = table_columns(conn, EXIF_TABLE)?;
    let Some(image_col) = pick_column(&columns, &["image", "imageId", "image_id"]) else {
        return Ok(());
    };

    let make_col = pick_column(&columns, &["cameraMake", "make", "exifMake", "camera_make"]);
    let model_col = pick_column(
        &columns,
        &["cameraModel", "model", "exifModel", "camera_model"],
    );
    let model_ref_col = pick_column(
        &columns,
        &[
            "cameraModelRef",
            "cameraModelID",
            "cameraModelId",
            "camera_model_ref",
        ],
    );
    let iso_col = pick_column(&columns, &["isoSpeedRating", "iso", "iso_speed_rating"]);
    let focal_col = pick_column(&columns, &["focalLength", "focal_length"]);
    let aperture_col = pick_column(&columns, &["aperture", "fNumber", "f_number"]);
    let shutter_col = pick_column(&columns, &["shutterSpeed", "exposureTime", "shutter_speed"]);
    let date_col = pick_column(
        &columns,
        &[
            "dateTimeOriginal",
            "dateTimeDigitized",
            "dateTime",
            "captureTime",
            "captureDate",
            "dateCreated",
            "originalDateTime",
        ],
    );
    let gps_lat_col = pick_column(&columns, &["gpsLatitude", "gps_latitude", "latitude"]);
    let gps_lon_col = pick_column(&columns, &["gpsLongitude", "gps_longitude", "longitude"]);
    let has_gps_col = pick_column(&columns, &["hasGPS", "has_gps"]);
    let gps_expr = |column: Option<&String>| -> String {
        match (column, has_gps_col.as_ref()) {
            (Some(gps), Some(gate)) => format!(
                "CASE WHEN exif.{gate} > 0 THEN exif.{gps} ELSE NULL END",
                gate = quote_ident(gate),
                gps = quote_ident(gps),
            ),
            (Some(gps), None) => format!("exif.{}", quote_ident(gps)),
            (None, _) => "NULL".to_string(),
        }
    };
    let gps_lat_expr = gps_expr(gps_lat_col.as_ref());
    let gps_lon_expr = gps_expr(gps_lon_col.as_ref());
    // Altitude rides the `hasGPS` gate of lat/lon: a row without a position
    // must not leak a height.
    let gps_alt_col = pick_column(&columns, &["gpsAltitude", "gps_altitude", "altitude"]);
    let gps_alt_expr = gps_expr(gps_alt_col.as_ref());
    let flash_col = pick_column(&columns, &["flashFired", "flash", "flash_fired"]);
    // The lens is interned exactly like the camera model: the harvest row holds
    // a reference, the text lives in its own table. No reference or no table =
    // the column stays NULL and the rest of the harvest is unaffected.
    let lens_ref_col = pick_column(&columns, &["lensRef", "lensID", "lensId", "lens_ref"]);
    let lens_lookup = detect_lens_lookup(conn)?;
    let (lens_expr, lens_join) = match (lens_ref_col.as_ref(), lens_lookup.as_ref()) {
        (Some(lens_ref_col), Some(lookup)) => (
            format!("lns.{}", quote_ident(&lookup.value_column)),
            format!(
                " LEFT JOIN {lens_table} lns ON lns.{lens_id_col} = exif.{lens_ref_col}",
                lens_table = quote_ident(&lookup.table),
                lens_id_col = quote_ident(&lookup.id_column),
                lens_ref_col = quote_ident(lens_ref_col),
            ),
        ),
        _ => ("NULL".to_string(), String::new()),
    };

    if make_col.is_some()
        || model_col.is_some()
        || iso_col.is_some()
        || focal_col.is_some()
        || aperture_col.is_some()
        || shutter_col.is_some()
        || date_col.is_some()
        || gps_lat_col.is_some()
        || gps_lon_col.is_some()
        || gps_alt_col.is_some()
        || flash_col.is_some()
    {
        let query = format!(
            "SELECT exif.{image_col}, {make_expr}, {model_expr}, {iso_expr}, {focal_expr}, {aperture_expr}, {shutter_expr}, {date_expr}, {gps_lat_expr}, {gps_lon_expr}, {lens_expr}, {gps_alt_expr}, {flash_expr} FROM {table} exif{lens_join}",
            image_col = quote_ident(&image_col),
            make_expr = make_col
                .as_ref()
                .map(|c| format!("exif.{}", quote_ident(c)))
                .unwrap_or_else(|| "NULL".to_string()),
            model_expr = model_col
                .as_ref()
                .map(|c| format!("exif.{}", quote_ident(c)))
                .unwrap_or_else(|| "NULL".to_string()),
            iso_expr = opt_exif_expr("exif", iso_col.as_ref()),
            focal_expr = opt_exif_expr("exif", focal_col.as_ref()),
            aperture_expr = opt_exif_expr("exif", aperture_col.as_ref()),
            shutter_expr = opt_exif_expr("exif", shutter_col.as_ref()),
            date_expr = opt_exif_expr("exif", date_col.as_ref()),
            flash_expr = opt_exif_expr("exif", flash_col.as_ref()),
            table = quote_ident(EXIF_TABLE),
        );
        absorb_camera_metadata_query(conn, &query, out)?;
    }

    if let (Some(model_ref_col), Some(lookup)) = (model_ref_col, detect_camera_model_lookup(conn)?)
    {
        let make_expr = make_col
            .as_ref()
            .map(|c| format!("exif.{}", quote_ident(c)))
            .or_else(|| {
                lookup
                    .make_column
                    .as_ref()
                    .map(|c| format!("mdl.{}", quote_ident(c)))
            })
            .unwrap_or_else(|| "NULL".to_string());

        let query = format!(
            "SELECT exif.{image_col}, {make_expr}, mdl.{model_expr}, {iso_expr}, {focal_expr}, {aperture_expr}, {shutter_expr}, {date_expr}, {gps_lat_expr}, {gps_lon_expr}, {lens_expr}, {gps_alt_expr}, {flash_expr} \
             FROM {exif_table} exif \
             LEFT JOIN {model_table} mdl ON mdl.{model_id_col} = exif.{model_ref_col}{lens_join} \
             WHERE exif.{model_ref_col} IS NOT NULL",
            image_col = quote_ident(&image_col),
            make_expr = make_expr,
            model_expr = quote_ident(&lookup.value_column),
            iso_expr = opt_exif_expr("exif", iso_col.as_ref()),
            focal_expr = opt_exif_expr("exif", focal_col.as_ref()),
            aperture_expr = opt_exif_expr("exif", aperture_col.as_ref()),
            shutter_expr = opt_exif_expr("exif", shutter_col.as_ref()),
            date_expr = opt_exif_expr("exif", date_col.as_ref()),
            flash_expr = opt_exif_expr("exif", flash_col.as_ref()),
            exif_table = quote_ident(EXIF_TABLE),
            model_table = quote_ident(&lookup.table),
            model_id_col = quote_ident(&lookup.id_column),
            model_ref_col = quote_ident(&model_ref_col),
        );
        absorb_camera_metadata_query(conn, &query, out)?;
    }

    Ok(())
}

fn load_camera_metadata_from_lrcat_images(
    conn: &Connection,
    out: &mut HashMap<i64, CameraMetadata>,
) -> Result<(), String> {
    const IMAGES_TABLE: &str = "Adobe_images";
    if !has_table(conn, IMAGES_TABLE)? {
        return Ok(());
    }

    let columns = table_columns(conn, IMAGES_TABLE)?;
    let Some(image_col) = pick_column(&columns, &["id_local", "image", "imageId", "image_id"])
    else {
        return Ok(());
    };

    let make_col = pick_column(&columns, &["cameraMake", "make", "exifMake", "camera_make"]);
    let model_col = pick_column(
        &columns,
        &["cameraModel", "model", "exifModel", "camera_model"],
    );
    let model_ref_col = pick_column(
        &columns,
        &[
            "cameraModelRef",
            "cameraModelID",
            "cameraModelId",
            "camera_model_ref",
        ],
    );
    let date_col = pick_column(
        &columns,
        &[
            "captureTime",
            "captureDate",
            "dateTimeOriginal",
            "dateTime",
            "dateCreated",
            "touchTime",
            "remoteCaptureTime",
        ],
    );

    if make_col.is_some() || model_col.is_some() || date_col.is_some() {
        let query = format!(
            "SELECT img.{image_col}, {make_expr}, {model_expr}, NULL, NULL, NULL, NULL, {date_expr}, NULL, NULL, NULL, NULL, NULL FROM {table} img",
            image_col = quote_ident(&image_col),
            make_expr = make_col
                .as_ref()
                .map(|c| format!("img.{}", quote_ident(c)))
                .unwrap_or_else(|| "NULL".to_string()),
            model_expr = model_col
                .as_ref()
                .map(|c| format!("img.{}", quote_ident(c)))
                .unwrap_or_else(|| "NULL".to_string()),
            date_expr = opt_exif_expr("img", date_col.as_ref()),
            table = quote_ident(IMAGES_TABLE),
        );
        absorb_camera_metadata_query(conn, &query, out)?;
    }

    if let (Some(model_ref_col), Some(lookup)) = (model_ref_col, detect_camera_model_lookup(conn)?)
    {
        let make_expr = make_col
            .as_ref()
            .map(|c| format!("img.{}", quote_ident(c)))
            .or_else(|| {
                lookup
                    .make_column
                    .as_ref()
                    .map(|c| format!("mdl.{}", quote_ident(c)))
            })
            .unwrap_or_else(|| "NULL".to_string());

        let query = format!(
            "SELECT img.{image_col}, {make_expr}, mdl.{model_expr}, NULL, NULL, NULL, NULL, {date_expr}, NULL, NULL, NULL, NULL, NULL \
             FROM {images_table} img \
             LEFT JOIN {model_table} mdl ON mdl.{model_id_col} = img.{model_ref_col} \
             WHERE img.{model_ref_col} IS NOT NULL",
            image_col = quote_ident(&image_col),
            make_expr = make_expr,
            model_expr = quote_ident(&lookup.value_column),
            date_expr = opt_exif_expr("img", date_col.as_ref()),
            images_table = quote_ident(IMAGES_TABLE),
            model_table = quote_ident(&lookup.table),
            model_id_col = quote_ident(&lookup.id_column),
            model_ref_col = quote_ident(&model_ref_col),
        );
        absorb_camera_metadata_query(conn, &query, out)?;
    }

    Ok(())
}

fn absorb_camera_metadata_query(
    conn: &Connection,
    query: &str,
    out: &mut HashMap<i64, CameraMetadata>,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(query)
        .map_err(|e| format!("Failed preparing camera metadata query: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing camera metadata query: {}", e))?;

    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading camera metadata row: {}", e))?
    {
        let Some(image_id) = row.get_ref(0).ok().and_then(value_ref_to_i64) else {
            continue;
        };

        let make = row
            .get_ref(1)
            .ok()
            .and_then(value_ref_to_string)
            .and_then(normalize_optional_text);
        let model = row
            .get_ref(2)
            .ok()
            .and_then(value_ref_to_string)
            .and_then(normalize_optional_text);
        let iso = row.get_ref(3).ok().and_then(value_ref_to_u32);
        let focal_length = row.get_ref(4).ok().and_then(value_ref_to_f32);
        let aperture = row
            .get_ref(5)
            .ok()
            .and_then(value_ref_to_f32)
            .map(normalize_lrcat_aperture);
        let exposure_time = row
            .get_ref(6)
            .ok()
            .and_then(value_ref_to_f32)
            .map(normalize_lrcat_shutter_speed);
        let capture_date = row.get_ref(7).ok().and_then(value_ref_to_capture_date);
        let gps_latitude = row.get_ref(8).ok().and_then(value_ref_to_f64);
        let gps_longitude = row.get_ref(9).ok().and_then(value_ref_to_f64);
        let lens = row
            .get_ref(10)
            .ok()
            .and_then(value_ref_to_string)
            .and_then(normalize_optional_text);
        let gps_altitude_meters = row.get_ref(11).ok().and_then(value_ref_to_f64);
        // The catalog stores the flag numerically (0.0/1.0 across schema
        // versions); anything non-zero is "the flash fired".
        let flash = row
            .get_ref(12)
            .ok()
            .and_then(value_ref_to_f64)
            .map(|value| value != 0.0);

        merge_camera_metadata(
            out,
            image_id,
            CameraMetadata {
                make,
                model,
                lens,
                iso,
                focal_length,
                aperture,
                exposure_time,
                capture_date,
                gps_latitude,
                gps_longitude,
                gps_altitude_meters,
                flash,
            },
        );
    }

    Ok(())
}

fn detect_camera_model_lookup(conn: &Connection) -> Result<Option<CameraModelLookup>, String> {
    let candidates = ["AgInternedExifCameraModel", "AgInternedCameraModel"];

    for table in candidates {
        if !has_table(conn, table)? {
            continue;
        }

        let columns = table_columns(conn, table)?;
        let Some(id_column) = pick_column(&columns, &["id_local", "id", "id_global"]) else {
            continue;
        };
        let Some(value_column) = pick_column(&columns, &["value", "model", "name"]) else {
            continue;
        };

        return Ok(Some(CameraModelLookup {
            table: table.to_string(),
            id_column,
            value_column,
            make_column: pick_column(&columns, &["make", "cameraMake", "brand"]),
        }));
    }

    Ok(None)
}

/// The interned-lens table, when the catalog has one. Detected like the camera
/// model lookup: column names differ across schema versions.
fn detect_lens_lookup(conn: &Connection) -> Result<Option<CameraModelLookup>, String> {
    for table in ["AgInternedExifLens", "AgInternedLens"] {
        if !has_table(conn, table)? {
            continue;
        }
        let columns = table_columns(conn, table)?;
        let Some(id_column) = pick_column(&columns, &["id_local", "id", "id_global"]) else {
            continue;
        };
        let Some(value_column) = pick_column(&columns, &["value", "lens", "name"]) else {
            continue;
        };
        return Ok(Some(CameraModelLookup {
            table: table.to_string(),
            id_column,
            value_column,
            make_column: None,
        }));
    }
    Ok(None)
}

fn merge_camera_metadata(
    out: &mut HashMap<i64, CameraMetadata>,
    image_id: i64,
    mut incoming: CameraMetadata,
) {
    if incoming.make.is_none() {
        incoming.make = incoming
            .model
            .as_deref()
            .and_then(infer_camera_make_from_model);
    }

    let entry = out.entry(image_id).or_default();
    if entry.make.is_none() {
        entry.make = incoming.make;
    }
    if entry.model.is_none() {
        entry.model = incoming.model;
    }
    if entry.lens.is_none() {
        entry.lens = incoming.lens;
    }
    if entry.iso.is_none() {
        entry.iso = incoming.iso;
    }
    if entry.focal_length.is_none() {
        entry.focal_length = incoming.focal_length;
    }
    if entry.aperture.is_none() {
        entry.aperture = incoming.aperture;
    }
    if entry.exposure_time.is_none() {
        entry.exposure_time = incoming.exposure_time;
    }
    if entry.capture_date.is_none() {
        entry.capture_date = incoming.capture_date;
    }
    if entry.gps_latitude.is_none() {
        entry.gps_latitude = incoming.gps_latitude;
    }
    if entry.gps_longitude.is_none() {
        entry.gps_longitude = incoming.gps_longitude;
    }
    if entry.gps_altitude_meters.is_none() {
        entry.gps_altitude_meters = incoming.gps_altitude_meters;
    }
    if entry.flash.is_none() {
        entry.flash = incoming.flash;
    }
}

#[derive(Debug, Deserialize)]
struct CameraModelMapDoc {
    aliases: HashMap<String, CameraModelAliasEntry>,
}

#[derive(Debug, Deserialize)]
struct CameraModelAliasEntry {
    manufacturer: String,
}

static CAMERA_MODEL_MAKE_MAP: OnceLock<HashMap<String, String>> = OnceLock::new();

pub(crate) fn infer_camera_make_from_model(model: &str) -> Option<String> {
    let alias = normalize_camera_model_alias(model);
    if alias.is_empty() {
        return None;
    }

    camera_model_make_map()
        .get(&alias)
        .cloned()
        .or_else(|| infer_camera_make_from_model_legacy(model))
}

fn camera_model_make_map() -> &'static HashMap<String, String> {
    CAMERA_MODEL_MAKE_MAP.get_or_init(|| {
        let json = include_str!("../../assets/camera_model_map.json");
        let parsed: CameraModelMapDoc =
            serde_json::from_str(json).expect("camera_model_map.json must be valid JSON");
        parsed
            .aliases
            .into_iter()
            .map(|(alias, entry)| (alias, entry.manufacturer))
            .collect()
    })
}

fn normalize_camera_model_alias(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn infer_camera_make_from_model_legacy(model: &str) -> Option<String> {
    let upper = model.trim().to_ascii_uppercase();
    if upper.is_empty() {
        return None;
    }

    if upper.starts_with("CANON") || upper.starts_with("EOS") {
        return Some("Canon".to_string());
    }
    if upper.starts_with("NIKON") || upper.starts_with("Z ") || upper.starts_with("D") {
        return Some("Nikon".to_string());
    }
    if upper.starts_with("ILCE")
        || upper.starts_with("DSC")
        || upper.starts_with("ZV")
        || upper.starts_with("SLT")
        || upper.contains("SONY")
    {
        return Some("Sony".to_string());
    }
    if upper.starts_with("X-")
        || upper.starts_with("X ")
        || upper.starts_with("GFX")
        || upper.starts_with("X100")
        || upper.contains("FUJI")
    {
        return Some("Fujifilm".to_string());
    }
    if upper.starts_with("DMC-") || upper.starts_with("DC-") || upper.contains("LUMIX") {
        return Some("Panasonic".to_string());
    }
    if upper.starts_with("E-")
        || upper.starts_with("TG-")
        || upper.starts_with("XZ-")
        || upper.starts_with("SP-")
        || upper.contains("OLYMPUS")
    {
        return Some("Olympus".to_string());
    }
    if upper.starts_with("M10")
        || upper.starts_with("M11")
        || upper.starts_with("Q2")
        || upper.starts_with("Q3")
        || upper.starts_with("SL2")
        || upper.starts_with("SL3")
        || upper.contains("LEICA")
    {
        return Some("Leica".to_string());
    }
    if upper.starts_with("PENTAX") || upper.starts_with("K-") || upper.starts_with("KR") {
        return Some("Pentax".to_string());
    }
    if upper.starts_with("HASSELBLAD") {
        return Some("Hasselblad".to_string());
    }
    if upper.starts_with("PHASE ONE") || upper.starts_with("IQ") {
        return Some("Phase One".to_string());
    }
    if upper.starts_with("RICOH") || upper.starts_with("GR") {
        return Some("Ricoh".to_string());
    }

    None
}

fn opt_exif_expr(alias: &str, column: Option<&String>) -> String {
    column
        .map(|c| format!("{alias}.{}", quote_ident(c)))
        .unwrap_or_else(|| "NULL".to_string())
}
