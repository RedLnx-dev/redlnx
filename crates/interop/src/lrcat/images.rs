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

//! Full-library image index: one record per `Adobe_images` row (developed or
//! not), with path pieces via the shared path-tables join and camera/GPS
//! enrichment from the shared harvested-metadata map. `load_develop_records`
//! stays the develop-scoped reader (training path).

use std::path::Path;

use crate::lrcat::camera_metadata::load_camera_metadata_map;
use rusqlite::Connection;

use crate::lrcat::catalog::{
    has_table, lrcat_numeric_to_unix_seconds, normalize_catalog_pick_status,
    normalize_catalog_rating, normalize_optional_text, open_catalog, path_select_exprs,
    path_tables_join, pick_column, quote_ident, table_columns, value_ref_to_f32, value_ref_to_f64,
    value_ref_to_i64, value_ref_to_string,
};
use crate::lrcat::develop_records::compose_raw_path;
use crate::lrcat::types::LrcatImageRecord;

/// lrcat two-letter orientation code → EXIF orientation (1-8).
///
/// Measured, not documented: crosstab of `Adobe_images.orientation` against
/// the `tiff:Orientation` of the per-image XMP (`Adobe_AdditionalMetadata`,
/// zlib after a 4-byte length header) on a 290k-image v13 catalog. 7 of the 8
/// corner-model codes occur, each >96% consistent (disagreements are stale
/// XMP); `CB` (EXIF 5 by symmetry) never occurred and stays unmapped.
pub fn orientation_exif_from_lr_code(code: &str) -> Option<i32> {
    match code.trim().to_ascii_uppercase().as_str() {
        "AB" => Some(1),
        "BA" => Some(2),
        "CD" => Some(3),
        "DC" => Some(4),
        "BC" => Some(6),
        "AD" => Some(7),
        "DA" => Some(8),
        _ => None,
    }
}

pub fn load_image_index(catalog_path: &Path) -> Result<Vec<LrcatImageRecord>, String> {
    let conn = open_catalog(catalog_path)?;
    load_image_index_from_connection(&conn)
}

pub(crate) fn load_image_index_from_connection(
    conn: &Connection,
) -> Result<Vec<LrcatImageRecord>, String> {
    const IMAGES_TABLE: &str = "Adobe_images";
    if !has_table(conn, IMAGES_TABLE)? {
        return Ok(Vec::new());
    }

    let image_columns = table_columns(conn, IMAGES_TABLE)?;
    let Some(id_col) = pick_column(&image_columns, &["id_local", "id"]) else {
        return Ok(Vec::new());
    };
    let has_path_tables = has_table(conn, "AgLibraryFile")?
        && has_table(conn, "AgLibraryFolder")?
        && has_table(conn, "AgLibraryRootFolder")?;

    let img_expr = |candidates: &[&str]| -> String {
        pick_column(&image_columns, candidates)
            .map(|column| format!("img.{}", quote_ident(&column)))
            .unwrap_or_else(|| "NULL".to_string())
    };
    let [
        root_select,
        folder_select,
        base_name_select,
        extension_select,
    ] = path_select_exprs(has_path_tables);
    let folder_external_expr = if has_path_tables {
        let folder_columns = table_columns(conn, "AgLibraryFolder")?;
        pick_column(&folder_columns, &["id_global", "globalId"])
            .map(|column| {
                format!(
                    "COALESCE(CAST(fo.{} AS TEXT), 'local:' || CAST(fo.id_local AS TEXT))",
                    quote_ident(&column)
                )
            })
            .unwrap_or_else(|| "'local:' || CAST(fo.id_local AS TEXT)".to_string())
    } else {
        "NULL".to_string()
    };

    let mut query = format!(
        "SELECT img.{id_col}, {external_expr}, {master_expr}, {copy_name_expr}, {rating_expr}, {label_expr}, \
         {pick_expr}, {format_expr}, {orientation_expr}, {root_select}, {folder_select}, \
         {base_name_select}, {extension_select}, {width_expr}, {height_expr}, \
         {folder_external_expr}, {touch_time_expr}, {touch_count_expr} FROM {table} img",
        id_col = quote_ident(&id_col),
        external_expr = img_expr(&["id_global", "globalId"]),
        master_expr = img_expr(&["masterImage"]),
        copy_name_expr = img_expr(&["copyName"]),
        rating_expr = img_expr(&["rating"]),
        label_expr = img_expr(&["colorLabels", "colorLabel", "label"]),
        pick_expr = img_expr(&["pick", "pickStatus", "flag", "flagged"]),
        format_expr = img_expr(&["fileFormat", "format"]),
        orientation_expr = img_expr(&["orientation"]),
        width_expr = img_expr(&["fileWidth", "file_width"]),
        height_expr = img_expr(&["fileHeight", "file_height"]),
        touch_time_expr = img_expr(&["touchTime", "touch_time"]),
        touch_count_expr = img_expr(&["touchCount", "touch_count"]),
        table = quote_ident(IMAGES_TABLE),
    );
    if has_path_tables {
        query.push_str(&path_tables_join("img"));
    }
    query.push_str(&format!(" ORDER BY img.{}", quote_ident(&id_col)));

    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed preparing image index query: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing image index query: {}", e))?;

    let camera_metadata_by_image = load_camera_metadata_map(conn).unwrap_or_default();

    let mut records = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading image index row: {}", e))?
    {
        let Some(image_id) = row.get_ref(0).ok().and_then(value_ref_to_i64) else {
            continue;
        };
        let text_at = |index: usize| {
            row.get_ref(index)
                .ok()
                .and_then(value_ref_to_string)
                .and_then(normalize_optional_text)
        };

        let metadata = camera_metadata_by_image.get(&image_id);
        records.push(LrcatImageRecord {
            external_id: text_at(1).unwrap_or_else(|| format!("local:{image_id}")),
            image_id,
            master_image: row
                .get_ref(2)
                .ok()
                .and_then(value_ref_to_i64)
                .filter(|id| *id != 0),
            copy_name: text_at(3),
            rating: row
                .get_ref(4)
                .ok()
                .and_then(value_ref_to_f32)
                .map(normalize_catalog_rating),
            color_label: text_at(5),
            pick_status: row
                .get_ref(6)
                .ok()
                .and_then(value_ref_to_f32)
                .map(normalize_catalog_pick_status),
            file_format: text_at(7),
            orientation: text_at(8),
            file_width: row
                .get_ref(13)
                .ok()
                .and_then(value_ref_to_i64)
                .filter(|value| *value > 0),
            file_height: row
                .get_ref(14)
                .ok()
                .and_then(value_ref_to_i64)
                .filter(|value| *value > 0),
            raw_path: compose_raw_path(
                text_at(9).as_deref(),
                text_at(10).as_deref(),
                text_at(11).as_deref(),
                text_at(12).as_deref(),
            ),
            folder_external_id: text_at(15),
            camera_make: metadata.and_then(|m| m.make.clone()),
            camera_model: metadata.and_then(|m| m.model.clone()),
            lens: metadata.and_then(|m| m.lens.clone()),
            iso: metadata.and_then(|m| m.iso),
            focal_length: metadata.and_then(|m| m.focal_length),
            aperture: metadata.and_then(|m| m.aperture),
            exposure_time: metadata.and_then(|m| m.exposure_time),
            capture_date: metadata.and_then(|m| m.capture_date.clone()),
            gps_latitude: metadata.and_then(|m| m.gps_latitude),
            gps_longitude: metadata.and_then(|m| m.gps_longitude),
            gps_altitude_meters: metadata.and_then(|m| m.gps_altitude_meters),
            flash: metadata.and_then(|m| m.flash),
            touch_time_unix_seconds: row
                .get_ref(16)
                .ok()
                .and_then(value_ref_to_f64)
                .and_then(lrcat_numeric_to_unix_seconds),
            touch_count: row.get_ref(17).ok().and_then(value_ref_to_i64),
        });
    }

    Ok(records)
}
