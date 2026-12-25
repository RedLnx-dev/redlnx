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

//! Read-only access to lrcat develop-history rows.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Utc};
use flate2::read::ZlibDecoder;
use rusqlite::{Connection, params_from_iter, types::ValueRef};

use crate::lrcat::catalog::{
    has_table, open_catalog, pick_column, quote_ident, table_columns, value_ref_to_f64,
    value_ref_to_i64, value_ref_to_string,
};

pub const HISTORY_TABLE: &str = "Adobe_libraryImageDevelopHistoryStep";
pub const MAX_HISTORY_STEP_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatHistorySummary {
    pub available: bool,
    pub steps: u64,
    pub images: u64,
    pub stored_bytes: u64,
    pub big_data_steps: u64,
}

#[derive(Debug, Clone)]
pub struct LrcatHistoryStep {
    pub id_local: i64,
    pub external_id: String,
    pub image_id: i64,
    pub occurred_at: DateTime<Utc>,
    pub digest: Option<String>,
    pub has_big_data: bool,
    pub label: Option<String>,
    pub settings_blob: String,
    pub stored_bytes: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LrcatHistoryScan {
    pub steps: u64,
    pub stored_bytes: u64,
    pub decoded_bytes: u64,
}

struct HistoryColumns {
    id: String,
    global_id: Option<String>,
    date: String,
    digest: Option<String>,
    big_data: Option<String>,
    image: String,
    label: Option<String>,
    settings: String,
}

pub fn inspect_history(catalog_path: &Path) -> Result<LrcatHistorySummary, String> {
    let conn = open_catalog(catalog_path)?;
    inspect_history_from_connection(&conn, None)
}

pub fn inspect_history_for_images(
    catalog_path: &Path,
    image_ids: &[i64],
) -> Result<LrcatHistorySummary, String> {
    let conn = open_catalog(catalog_path)?;
    inspect_history_from_connection(&conn, Some(image_ids))
}

pub fn scan_history_steps_for_images(
    catalog_path: &Path,
    image_ids: &[i64],
    mut on_step: impl FnMut(LrcatHistoryStep) -> Result<(), String>,
) -> Result<LrcatHistoryScan, String> {
    let conn = open_catalog(catalog_path)?;
    if !has_table(&conn, HISTORY_TABLE)? {
        return Ok(LrcatHistoryScan::default());
    }
    let columns = history_columns(&conn)?;
    let image_ids = sorted_unique(image_ids);
    if image_ids.is_empty() {
        return Ok(LrcatHistoryScan::default());
    }

    conn.execute_batch("PRAGMA query_only = ON; BEGIN DEFERRED TRANSACTION")
        .map_err(|error| format!("Failed starting Lightroom history snapshot: {error}"))?;
    let result = scan_chunks(&conn, &columns, &image_ids, &mut on_step);
    match result {
        Ok(report) => {
            conn.execute_batch("COMMIT")
                .map_err(|error| format!("Failed closing Lightroom history snapshot: {error}"))?;
            Ok(report)
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

fn inspect_history_from_connection(
    conn: &Connection,
    image_ids: Option<&[i64]>,
) -> Result<LrcatHistorySummary, String> {
    if !has_table(conn, HISTORY_TABLE)? {
        return Ok(LrcatHistorySummary::default());
    }
    let columns = history_columns(conn)?;
    let base = format!(
        "SELECT COUNT(*), COUNT(DISTINCT {image}), \
         COALESCE(SUM(LENGTH({settings})), 0), \
         COALESCE(SUM(CASE WHEN {big_data} != 0 THEN 1 ELSE 0 END), 0) \
         FROM {table}",
        image = quote_ident(&columns.image),
        settings = quote_ident(&columns.settings),
        big_data = columns
            .big_data
            .as_deref()
            .map(quote_ident)
            .unwrap_or_else(|| "0".to_string()),
        table = quote_ident(HISTORY_TABLE),
    );

    let mut summary = LrcatHistorySummary {
        available: true,
        ..Default::default()
    };
    match image_ids {
        None => add_summary_row(conn, &base, &[], &mut summary)?,
        Some(ids) => {
            for chunk in sorted_unique(ids).chunks(500) {
                let placeholders = std::iter::repeat_n("?", chunk.len())
                    .collect::<Vec<_>>()
                    .join(",");
                let sql = format!(
                    "{base} WHERE {} IN ({placeholders})",
                    quote_ident(&columns.image)
                );
                add_summary_row(conn, &sql, chunk, &mut summary)?;
            }
        }
    }
    Ok(summary)
}

fn add_summary_row(
    conn: &Connection,
    sql: &str,
    image_ids: &[i64],
    summary: &mut LrcatHistorySummary,
) -> Result<(), String> {
    let row = conn
        .query_row(sql, params_from_iter(image_ids.iter()), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|error| format!("Failed inspecting Lightroom history: {error}"))?;
    summary.steps = summary.steps.saturating_add(non_negative(row.0));
    summary.images = summary.images.saturating_add(non_negative(row.1));
    summary.stored_bytes = summary.stored_bytes.saturating_add(non_negative(row.2));
    summary.big_data_steps = summary.big_data_steps.saturating_add(non_negative(row.3));
    Ok(())
}

fn scan_chunks(
    conn: &Connection,
    columns: &HistoryColumns,
    image_ids: &[i64],
    on_step: &mut impl FnMut(LrcatHistoryStep) -> Result<(), String>,
) -> Result<LrcatHistoryScan, String> {
    let mut report = LrcatHistoryScan::default();
    for chunk in image_ids.chunks(500) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = history_select(columns, &placeholders);
        let mut statement = conn
            .prepare(&sql)
            .map_err(|error| format!("Failed preparing Lightroom history scan: {error}"))?;
        let mut rows = statement
            .query(params_from_iter(chunk.iter()))
            .map_err(|error| format!("Failed querying Lightroom history: {error}"))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| format!("Failed reading Lightroom history row: {error}"))?
        {
            let id_local = required_i64(row.get_ref(0), "id_local")?;
            let external_id =
                optional_string(row.get_ref(1)).unwrap_or_else(|| format!("local:{id_local}"));
            let date = row
                .get_ref(2)
                .ok()
                .and_then(value_ref_to_f64)
                .and_then(lrcat_history_datetime)
                .ok_or_else(|| format!("History step {external_id} has no valid dateCreated"))?;
            let digest = optional_string(row.get_ref(3));
            let has_big_data = row
                .get_ref(4)
                .ok()
                .and_then(value_ref_to_i64)
                .is_some_and(|value| value != 0);
            let image_id = required_i64(row.get_ref(5), "image")?;
            let label = optional_string(row.get_ref(6));
            let value = row
                .get_ref(7)
                .map_err(|error| format!("History step {external_id} has no settings: {error}"))?;
            let stored_bytes = value_length(value);
            let settings_blob = decode_settings(value)
                .map_err(|error| format!("History step {external_id}: {error}"))?;
            report.steps = report.steps.saturating_add(1);
            report.stored_bytes = report.stored_bytes.saturating_add(stored_bytes as u64);
            report.decoded_bytes = report
                .decoded_bytes
                .saturating_add(settings_blob.len() as u64);
            on_step(LrcatHistoryStep {
                id_local,
                external_id,
                image_id,
                occurred_at: date,
                digest,
                has_big_data,
                label,
                settings_blob,
                stored_bytes,
            })?;
        }
    }
    Ok(report)
}

fn history_select(columns: &HistoryColumns, placeholders: &str) -> String {
    let selected = |column: Option<&str>| {
        column
            .map(quote_ident)
            .unwrap_or_else(|| "NULL".to_string())
    };
    format!(
        "SELECT {id}, {global_id}, {date}, {digest}, {big_data}, {image}, {label}, {settings} \
         FROM {table} WHERE {image} IN ({placeholders}) \
         ORDER BY {image}, {date}, {id}",
        id = quote_ident(&columns.id),
        global_id = selected(columns.global_id.as_deref()),
        date = quote_ident(&columns.date),
        digest = selected(columns.digest.as_deref()),
        big_data = selected(columns.big_data.as_deref()),
        image = quote_ident(&columns.image),
        label = selected(columns.label.as_deref()),
        settings = quote_ident(&columns.settings),
        table = quote_ident(HISTORY_TABLE),
    )
}

fn history_columns(conn: &Connection) -> Result<HistoryColumns, String> {
    let columns = table_columns(conn, HISTORY_TABLE)?;
    let required = |candidates: &[&str], label: &str| {
        pick_column(&columns, candidates)
            .ok_or_else(|| format!("{HISTORY_TABLE} is missing required history column {label}"))
    };
    Ok(HistoryColumns {
        id: required(&["id_local"], "id_local")?,
        global_id: pick_column(&columns, &["id_global"]),
        date: required(&["dateCreated", "date_created"], "dateCreated")?,
        digest: pick_column(&columns, &["digest"]),
        big_data: pick_column(&columns, &["hasBigData", "has_big_data"]),
        image: required(&["image"], "image")?,
        label: pick_column(&columns, &["name", "valueString"]),
        settings: required(&["text"], "text")?,
    })
}

fn decode_settings(value: ValueRef<'_>) -> Result<String, String> {
    match value {
        ValueRef::Null => Ok(String::new()),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|error| format!("settings text is not UTF-8: {error}")),
        ValueRef::Blob(bytes) => decode_zlib_blob(bytes),
        _ => Err("settings payload is neither TEXT nor BLOB".to_string()),
    }
}

fn decode_zlib_blob(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 6 {
        return Err("compressed settings blob is shorter than its header".to_string());
    }
    let declared = u32::from_be_bytes(bytes[..4].try_into().expect("four-byte header")) as usize;
    if declared > MAX_HISTORY_STEP_DECOMPRESSED_BYTES {
        return Err(format!(
            "declared decompressed size {declared} exceeds {} bytes",
            MAX_HISTORY_STEP_DECOMPRESSED_BYTES
        ));
    }
    let decoder = ZlibDecoder::new(&bytes[4..]);
    let mut decoded = Vec::with_capacity(declared.min(1024 * 1024));
    decoder
        .take((MAX_HISTORY_STEP_DECOMPRESSED_BYTES + 1) as u64)
        .read_to_end(&mut decoded)
        .map_err(|error| format!("zlib decode failed: {error}"))?;
    if decoded.len() != declared {
        return Err(format!(
            "decompressed size mismatch: header {declared}, actual {}",
            decoded.len()
        ));
    }
    String::from_utf8(decoded).map_err(|error| format!("decoded settings are not UTF-8: {error}"))
}

fn lrcat_history_datetime(value: f64) -> Option<DateTime<Utc>> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let mut seconds = if value > 10_000_000_000.0 {
        value / 1000.0
    } else {
        value
    };
    if seconds < 946_684_800.0 {
        seconds += 978_307_200.0;
    }
    let mut whole = seconds.floor() as i64;
    let nanos_total = ((seconds - whole as f64) * 1_000_000_000.0).round() as i64;
    whole = whole.saturating_add(nanos_total / 1_000_000_000);
    let nanos = (nanos_total % 1_000_000_000) as u32;
    DateTime::from_timestamp(whole, nanos)
}

fn optional_string(value: rusqlite::Result<ValueRef<'_>>) -> Option<String> {
    value.ok().and_then(value_ref_to_string).and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn required_i64(value: rusqlite::Result<ValueRef<'_>>, label: &str) -> Result<i64, String> {
    value
        .ok()
        .and_then(value_ref_to_i64)
        .ok_or_else(|| format!("History row has no valid {label}"))
}

fn value_length(value: ValueRef<'_>) -> usize {
    match value {
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.len(),
        _ => 0,
    }
}

fn sorted_unique(values: &[i64]) -> Vec<i64> {
    let mut values: Vec<i64> = values
        .iter()
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    values.sort_unstable();
    values
}

fn non_negative(value: i64) -> u64 {
    value.max(0) as u64
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
