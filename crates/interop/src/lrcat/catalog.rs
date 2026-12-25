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

//! SQLite `.lrcat` access, schema probing, and `ValueRef` coercion.
//!
//! Opens the catalog read-only, detects the develop-settings source table and
//! its columns, and converts SQLite `ValueRef` cells into the normalized
//! ratings / labels / camera scalars / dates the higher-level concerns expect.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OpenFlags, params, types::ValueRef};
use std::path::{Path, PathBuf};

use crate::lrcat::types::SettingsSource;

/// Leading marker on errors raised because Lightroom Classic holds the catalog.
pub const LRCAT_OPEN_IN_LIGHTROOM_MARKER: &str = "LRCAT_OPEN_IN_LIGHTROOM";

/// Lightroom Classic keeps `<catalog>.lock` beside a catalog it has open, and
/// the database lock with it. The UI reads the leading marker to say it in the
/// user's language.
const OPEN_IN_LIGHTROOM: &str =
    "LRCAT_OPEN_IN_LIGHTROOM: Lightroom Classic has this catalog open: close it and try again";

pub fn is_open_in_lightroom_error(error: &str) -> bool {
    error.contains(LRCAT_OPEN_IN_LIGHTROOM_MARKER)
}

fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

/// Whether `<catalog>.lock` exists beside `path` (Windows, macOS and Linux).
pub fn is_catalog_locked(path: &Path) -> bool {
    lock_path(path).exists()
}

pub(crate) fn pick_column(columns: &[String], candidates: &[&str]) -> Option<String> {
    candidates.iter().find_map(|candidate| {
        columns
            .iter()
            .find(|column| column.eq_ignore_ascii_case(candidate))
            .cloned()
    })
}

pub(crate) fn quote_ident(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

pub(crate) fn normalize_optional_text(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(crate) fn normalize_catalog_rating(value: f32) -> i8 {
    value.round().clamp(-1.0, 5.0) as i8
}

pub(crate) fn normalize_catalog_pick_status(value: f32) -> i8 {
    let rounded = value.round();
    if rounded < 0.0 {
        -1
    } else if rounded > 0.0 {
        1
    } else {
        0
    }
}

pub(crate) fn value_ref_to_i64(value: ValueRef<'_>) -> Option<i64> {
    match value {
        ValueRef::Integer(v) => Some(v),
        ValueRef::Real(v) => Some(v.round() as i64),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok()),
        _ => None,
    }
}

pub(crate) fn value_ref_to_u32(value: ValueRef<'_>) -> Option<u32> {
    value_ref_to_f32(value).map(|value| value.round().max(0.0) as u32)
}

pub(crate) fn value_ref_to_f64(value: ValueRef<'_>) -> Option<f64> {
    match value {
        ValueRef::Integer(v) => Some(v as f64),
        ValueRef::Real(v) => Some(v),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok()),
        _ => None,
    }
}

pub(crate) fn value_ref_to_f32(value: ValueRef<'_>) -> Option<f32> {
    match value {
        ValueRef::Integer(v) => Some(v as f32),
        ValueRef::Real(v) => Some(v as f32),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok()),
        _ => None,
    }
}

pub(crate) fn normalize_lrcat_aperture(value: f32) -> f32 {
    let converted = (2.0f32.powf(value)).sqrt();
    if converted.is_finite() && (0.6..=64.0).contains(&converted) {
        converted
    } else {
        value
    }
}

pub(crate) fn normalize_lrcat_shutter_speed(value: f32) -> f32 {
    let converted = 2.0f32.powf(-value);
    if converted.is_finite() && (0.0..=120.0).contains(&converted) {
        converted
    } else {
        value
    }
}

pub(crate) fn value_ref_to_string(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).to_string()),
        ValueRef::Integer(v) => Some(v.to_string()),
        ValueRef::Real(v) => Some(v.to_string()),
        _ => None,
    }
}

pub(crate) fn value_ref_to_capture_date(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .ok()
            .and_then(normalize_lrcat_date_text),
        ValueRef::Integer(value) => normalize_lrcat_numeric_date(value as f64),
        ValueRef::Real(value) => normalize_lrcat_numeric_date(value),
        _ => None,
    }
}

fn normalize_lrcat_date_text(raw: &str) -> Option<String> {
    let value = raw.trim().trim_matches('"').trim_matches('\'');
    if value.is_empty() || value.eq_ignore_ascii_case("null") {
        return None;
    }

    if let Ok(date_time) = DateTime::parse_from_rfc3339(value) {
        return Some(
            date_time
                .with_timezone(&Utc)
                .to_rfc3339_opts(SecondsFormat::AutoSi, true),
        );
    }

    for format in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y:%m:%d %H:%M:%S",
        "%Y:%m:%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        // Real catalogs carry a minutes-only tail (28 rows in the 289k
        // reference lrcat): without these the whole timestamp is dropped.
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(date_time) = NaiveDateTime::parse_from_str(value, format) {
            return Some(
                date_time
                    .and_utc()
                    .to_rfc3339_opts(SecondsFormat::AutoSi, true),
            );
        }
    }

    for format in ["%Y-%m-%d", "%Y:%m:%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(value, format) {
            return Some(date.format("%Y-%m-%d").to_string());
        }
    }

    None
}

pub fn parse_capture_time(raw: &str) -> Option<DateTime<Utc>> {
    let normalized = normalize_lrcat_date_text(raw)?;
    if let Ok(date_time) = DateTime::parse_from_rfc3339(&normalized) {
        return Some(date_time.with_timezone(&Utc));
    }
    NaiveDate::parse_from_str(&normalized, "%Y-%m-%d")
        .ok()?
        .and_hms_opt(0, 0, 0)
        .map(|date_time| date_time.and_utc())
}

/// Convert an lrcat numeric timestamp to unix seconds. Catalog date fields
/// are usually Cocoa epoch (seconds since 2001-01-01), occasionally unix
/// seconds or milliseconds; shared so `touchTime` and the other dates
/// resolve identically.
pub(crate) fn lrcat_numeric_to_unix_seconds(value: f64) -> Option<i64> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }

    let mut seconds = value.round() as i64;
    if seconds > 10_000_000_000 {
        seconds /= 1000;
    }

    if seconds < 946_684_800 {
        // Catalog date fields are often seconds since 2001-01-01.
        seconds += 978_307_200;
    }

    Some(seconds)
}

fn normalize_lrcat_numeric_date(value: f64) -> Option<String> {
    let seconds = lrcat_numeric_to_unix_seconds(value)?;
    let date_time = DateTime::<Utc>::from_timestamp(seconds, 0)?;
    let date = date_time.date_naive();
    let current_year = chrono::Utc::now().date_naive().year() + 1;
    if !(1970..=current_year).contains(&date.year()) {
        return None;
    }

    Some(date_time.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// SELECT expressions for the absolute-path pieces (root / folder / basename /
/// extension) resolved by [`path_tables_join`], `NULL`-degraded when the path
/// tables are absent. Shared by the develop-records and image-index readers.
pub(crate) fn path_select_exprs(has_path_tables: bool) -> [&'static str; 4] {
    if has_path_tables {
        [
            "rf.absolutePath",
            "fo.pathFromRoot",
            "fi.baseName",
            "fi.extension",
        ]
    } else {
        ["NULL", "NULL", "NULL", "NULL"]
    }
}

/// The `AgLibraryFile`/`AgLibraryFolder`/`AgLibraryRootFolder` join chain that
/// resolves an `Adobe_images` alias to its on-disk path pieces.
pub(crate) fn path_tables_join(image_alias: &str) -> String {
    format!(
        " LEFT JOIN AgLibraryFile fi ON fi.id_local = {image_alias}.rootFile \
         LEFT JOIN AgLibraryFolder fo ON fo.id_local = fi.folder \
         LEFT JOIN AgLibraryRootFolder rf ON rf.id_local = fo.rootFolder"
    )
}

/// Opens the catalog read-only. One Lightroom Classic has open is refused
/// before any read, so no read lock of ours stalls Lightroom's writes; a lock
/// another program holds fails at once instead of being waited on.
pub(crate) fn open_catalog(path: &Path) -> Result<Connection, String> {
    let lock = lock_path(path);
    if lock.exists() {
        return Err(format!("{OPEN_IN_LIGHTROOM} ({})", lock.display()));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed opening .lrcat file: {}", e))?;
    conn.busy_timeout(std::time::Duration::ZERO)
        .map_err(|e| format!("Failed opening .lrcat file: {}", e))?;
    // The read lock taken and let go here: a catalog held locked answers now
    // rather than partway through a read.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|error| match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                OPEN_IN_LIGHTROOM.to_string()
            }
            _ => format!("Failed opening .lrcat file: {error}"),
        })?;
    Ok(conn)
}

pub(crate) fn detect_settings_source(conn: &Connection) -> Result<SettingsSource, String> {
    let candidates = [
        "Adobe_ImageDevelopSettings",
        "Adobe_libraryImageDevelopSettings",
        "Adobe_libraryImageDevelopHistoryStep",
    ];

    for table in candidates {
        let columns = table_columns(conn, table)?;
        if columns.is_empty() {
            continue;
        }

        let image_column = ["image", "imageId", "image_id"]
            .iter()
            .find(|candidate| {
                columns
                    .iter()
                    .any(|column| column.eq_ignore_ascii_case(candidate))
            })
            .map(|column| column.to_string());

        let settings_column = ["text", "settings", "developSettings", "value", "xmp"]
            .iter()
            .find(|candidate| {
                columns
                    .iter()
                    .any(|column| column.eq_ignore_ascii_case(candidate))
            })
            .map(|column| column.to_string());

        if let (Some(image_column), Some(settings_column)) = (image_column, settings_column) {
            let order_column = ["id_local", "id", "dateCreated"]
                .iter()
                .find(|candidate| {
                    columns
                        .iter()
                        .any(|column| column.eq_ignore_ascii_case(candidate))
                })
                .map(|column| column.to_string());

            return Ok(SettingsSource {
                table: table.to_string(),
                image_column,
                settings_column,
                order_column,
            });
        }
    }

    Err("Unable to locate develop settings table in .lrcat file".to_string())
}

pub(crate) fn has_table(conn: &Connection, table_name: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM sqlite_master WHERE type='table' AND lower(name)=lower(?1)",
            params![table_name],
            |row| row.get(0),
        )
        .map_err(|e| format!("Failed checking table existence: {}", e))?;

    Ok(count > 0)
}

pub(crate) fn table_columns(conn: &Connection, table_name: &str) -> Result<Vec<String>, String> {
    if !has_table(conn, table_name)? {
        return Ok(Vec::new());
    }

    let escaped = table_name.replace('"', "\"\"");
    let sql = format!("PRAGMA table_info(\"{}\")", escaped);
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed preparing table_info for {}: {}", table_name, e))?;

    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Failed reading table_info for {}: {}", table_name, e))?;

    let mut columns = Vec::new();
    for row in rows {
        columns.push(row.map_err(|e| format!("Failed decoding table column: {}", e))?);
    }

    Ok(columns)
}
