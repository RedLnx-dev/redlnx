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

//! Per-image IPTC fields from `.lrcat` catalogs.
//!
//! Structured tables (`AgLibraryIPTC`, `AgHarvestedIptcMetadata`,
//! `AgInternedIptc*`) carry caption, copyright, accessibility descriptions,
//! copyright state, creator, place and job identifier cheaply during import
//! and sync. The remaining fields (title, headline, persons, event, contact
//! details, usage terms, web statement, credit, source, instructions) live in
//! compressed XMP packets in `Adobe_AdditionalMetadata.xmp` and are extracted
//! in bounded batches by the background post-import pass.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use flate2::read::ZlibDecoder;
use redlnx_xmp::IptcFields;
use rusqlite::{Connection, params_from_iter, types::ValueRef};

use crate::lrcat::catalog::{
    has_table, normalize_optional_text, open_catalog, pick_column, quote_ident, table_columns,
    value_ref_to_i64, value_ref_to_string,
};

const IMAGES_TABLE: &str = "Adobe_images";
const TEXT_TABLE: &str = "AgLibraryIPTC";
const HARVEST_TABLE: &str = "AgHarvestedIptcMetadata";
const ADDITIONAL_METADATA_TABLE: &str = "Adobe_AdditionalMetadata";
const IMAGE_COLUMNS: [&str; 3] = ["image", "imageId", "image_id"];

/// Upper bound on an inflated `Adobe_AdditionalMetadata.xmp` packet, matching
/// the develop-history decoder.
pub const MAX_XMP_PACKET_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

/// Field keys covered by the structured `.lrcat` tables (`load_image_iptc`).
/// Sync diffs and baselines only this perimeter so XMP-only fields filled by
/// the background pass are preserved untouched.
pub const STRUCTURED_IPTC_KEYS: [&str; 12] = [
    "caption",
    "copyright",
    "altText",
    "extDescr",
    "copyrightStatus",
    "creator",
    "jobId",
    "sublocation",
    "city",
    "state",
    "country",
    "countryCode",
];

/// Field key and its column in [`TEXT_TABLE`].
const TEXT_FIELDS: [(&str, &str); 4] = [
    ("caption", "caption"),
    ("copyright", "copyright"),
    ("altText", "altTextAccessibility"),
    ("extDescr", "extDescrAccessibility"),
];

/// Field key, its reference in [`HARVEST_TABLE`] and the table that holds the
/// text.
const INTERNED_FIELDS: [(&str, &str, &str); 7] = [
    ("creator", "creatorRef", "AgInternedIptcCreator"),
    ("jobId", "jobIdentifierRef", "AgInternedIptcJobIdentifier"),
    ("sublocation", "locationRef", "AgInternedIptcLocation"),
    ("city", "cityRef", "AgInternedIptcCity"),
    ("state", "stateRef", "AgInternedIptcState"),
    ("country", "countryRef", "AgInternedIptcCountry"),
    (
        "countryCode",
        "isoCountryCodeRef",
        "AgInternedIptcIsoCountryCode",
    ),
];

/// Local XML property markers corresponding to all IPTC properties parsed by
/// `redlnx_xmp::read_iptc`. Packets containing none of these skip XML parsing.
const XMP_IPTC_MARKERS: [&str; 24] = [
    ":title",
    ":Headline",
    ":description",
    ":CaptionWriter",
    ":AltTextAccessibility",
    ":ExtDescrAccessibility",
    ":Event",
    ":PersonInImage",
    ":creator",
    ":AuthorsPosition",
    ":CreatorContactInfo",
    ":rights",
    ":Marked",
    ":UsageTerms",
    ":WebStatement",
    ":Credit",
    ":Source",
    ":Instructions",
    ":TransmissionReference",
    ":Location",
    ":City",
    ":State",
    ":Country",
    ":CountryCode",
];

/// Raw XMP payload read from `Adobe_AdditionalMetadata.xmp`, kept compressed so
/// SQLite connections close before parallel inflate + XML parsing begins.
#[derive(Debug, Clone)]
pub enum RawXmpPayload {
    Text(String),
    Zlib(Vec<u8>),
}

/// No XML document can hold it, and these fields go in an XMP packet.
fn is_not_xml(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) || matches!(c, '\u{fffe}' | '\u{ffff}')
}

fn sanitize_value(value: String) -> Option<String> {
    normalize_optional_text(value.replace(is_not_xml, ""))
}

struct StructuredQuery {
    id_expr: String,
    keys: Vec<&'static str>,
    copyright_state_index: Option<usize>,
    select_from: String,
}

fn build_structured_query(conn: &Connection) -> Result<Option<StructuredQuery>, String> {
    let Some(id_col) = pick_column(&table_columns(conn, IMAGES_TABLE)?, &["id_local", "id"]) else {
        return Ok(None);
    };
    let id_expr = format!("img.{}", quote_ident(&id_col));
    let mut keys = Vec::new();
    let mut exprs = vec![id_expr.clone()];
    let mut joins = String::new();
    let mut copyright_state_index = None;

    let columns = table_columns(conn, TEXT_TABLE)?;
    if let Some(image_col) = pick_column(&columns, &IMAGE_COLUMNS) {
        for (key, column) in TEXT_FIELDS {
            if let Some(column) = pick_column(&columns, &[column]) {
                keys.push(key);
                exprs.push(format!("txt.{}", quote_ident(&column)));
            }
        }
        joins.push_str(&format!(
            " LEFT JOIN {} txt ON txt.{} = {id_expr}",
            quote_ident(TEXT_TABLE),
            quote_ident(&image_col),
        ));
    }

    let columns = table_columns(conn, HARVEST_TABLE)?;
    if let Some(image_col) = pick_column(&columns, &IMAGE_COLUMNS) {
        joins.push_str(&format!(
            " LEFT JOIN {} hrv ON hrv.{} = {id_expr}",
            quote_ident(HARVEST_TABLE),
            quote_ident(&image_col),
        ));
        for (key, reference, table) in INTERNED_FIELDS {
            let interned = table_columns(conn, table)?;
            if let (Some(reference), Some(id), Some(value)) = (
                pick_column(&columns, &[reference]),
                pick_column(&interned, &["id_local", "id"]),
                pick_column(&interned, &["value", "name"]),
            ) {
                keys.push(key);
                exprs.push(format!("\"{key}\".{}", quote_ident(&value)));
                joins.push_str(&format!(
                    " LEFT JOIN {} \"{key}\" ON \"{key}\".{} = hrv.{}",
                    quote_ident(table),
                    quote_ident(&id),
                    quote_ident(&reference),
                ));
            }
        }
        if let Some(state_col) = pick_column(&columns, &["copyrightState"]) {
            copyright_state_index = Some(exprs.len());
            exprs.push(format!("hrv.{}", quote_ident(&state_col)));
        }
    }

    if keys.is_empty() && copyright_state_index.is_none() {
        return Ok(None);
    }

    let select_from = format!(
        "SELECT {} FROM {} img{joins}",
        exprs.join(", "),
        quote_ident(IMAGES_TABLE),
    );
    Ok(Some(StructuredQuery {
        id_expr,
        keys,
        copyright_state_index,
        select_from,
    }))
}

fn read_structured_row(
    row: &rusqlite::Row<'_>,
    query: &StructuredQuery,
) -> Option<(i64, IptcFields)> {
    let image_id = row.get_ref(0).ok().and_then(value_ref_to_i64)?;
    let mut fields: IptcFields = query
        .keys
        .iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let value = row.get_ref(index + 1).ok().and_then(value_ref_to_string)?;
            let value = sanitize_value(value)?;
            Some(((*key).to_string(), value))
        })
        .collect();
    if let Some(state_index) = query.copyright_state_index
        && row.get_ref(state_index).ok().and_then(value_ref_to_i64) == Some(1)
    {
        fields.insert("copyrightStatus".to_string(), "True".to_string());
    }
    Some((image_id, fields))
}

/// The fields of every image `wanted` takes, keyed by image id, from one
/// query. An image with no field is absent.
pub fn load_image_iptc(
    catalog_path: &Path,
    wanted: impl Fn(i64) -> bool,
) -> Result<HashMap<i64, IptcFields>, String> {
    let conn = open_catalog(catalog_path)?;
    let Some(spec) = build_structured_query(&conn)? else {
        return Ok(HashMap::new());
    };
    let mut stmt = conn
        .prepare(&spec.select_from)
        .map_err(|e| format!("Failed preparing IPTC query: {e}"))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing IPTC query: {e}"))?;
    let mut by_image = HashMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading IPTC row: {e}"))?
    {
        let Some((image_id, fields)) = read_structured_row(row, &spec) else {
            continue;
        };
        if !wanted(image_id) || fields.is_empty() {
            continue;
        }
        by_image.insert(image_id, fields);
    }
    Ok(by_image)
}

/// Structured IPTC fields for an explicit batch of `image_ids`, chunked by 500
/// so background backfill queries touch only the active slice.
pub fn load_image_iptc_batch(
    catalog_path: &Path,
    image_ids: &[i64],
) -> Result<HashMap<i64, IptcFields>, String> {
    if image_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let conn = open_catalog(catalog_path)?;
    let Some(spec) = build_structured_query(&conn)? else {
        return Ok(HashMap::new());
    };
    let mut by_image = HashMap::new();
    for chunk in image_ids.chunks(500) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "{} WHERE {} IN ({placeholders})",
            spec.select_from, spec.id_expr
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("Failed preparing IPTC batch query: {e}"))?;
        let mut rows = stmt
            .query(params_from_iter(chunk.iter()))
            .map_err(|e| format!("Failed executing IPTC batch query: {e}"))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| format!("Failed reading IPTC batch row: {e}"))?
        {
            let Some((image_id, fields)) = read_structured_row(row, &spec) else {
                continue;
            };
            if !fields.is_empty() {
                by_image.insert(image_id, fields);
            }
        }
    }
    Ok(by_image)
}

/// Raw `Adobe_AdditionalMetadata.xmp` payloads for `image_ids`. Returns the
/// compressed bytes verbatim so the SQLite handle drops before parallel
/// inflation and XML parsing.
pub fn load_additional_xmp_blobs(
    catalog_path: &Path,
    image_ids: &[i64],
) -> Result<Vec<(i64, RawXmpPayload)>, String> {
    if image_ids.is_empty() {
        return Ok(Vec::new());
    }
    let conn = open_catalog(catalog_path)?;
    if !has_table(&conn, ADDITIONAL_METADATA_TABLE)? {
        return Ok(Vec::new());
    }
    let columns = table_columns(&conn, ADDITIONAL_METADATA_TABLE)?;
    let (Some(image_col), Some(xmp_col)) = (
        pick_column(&columns, &IMAGE_COLUMNS),
        pick_column(&columns, &["xmp"]),
    ) else {
        return Ok(Vec::new());
    };
    let table = quote_ident(ADDITIONAL_METADATA_TABLE);
    let image_ident = quote_ident(&image_col);
    let xmp_ident = quote_ident(&xmp_col);

    let mut payloads = Vec::new();
    for chunk in image_ids.chunks(500) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT {image_ident}, {xmp_ident} FROM {table} \
             WHERE {image_ident} IN ({placeholders}) AND {xmp_ident} IS NOT NULL"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("Failed preparing additional XMP query: {e}"))?;
        let mut rows = stmt
            .query(params_from_iter(chunk.iter()))
            .map_err(|e| format!("Failed executing additional XMP query: {e}"))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| format!("Failed reading additional XMP row: {e}"))?
        {
            let Some(image_id) = row.get_ref(0).ok().and_then(value_ref_to_i64) else {
                continue;
            };
            match row.get_ref(1) {
                Ok(ValueRef::Blob(bytes)) if !bytes.is_empty() => {
                    payloads.push((image_id, RawXmpPayload::Zlib(bytes.to_vec())));
                }
                Ok(ValueRef::Text(bytes))
                    if !bytes.is_empty() && bytes.len() <= MAX_XMP_PACKET_DECOMPRESSED_BYTES =>
                {
                    if let Ok(text) = std::str::from_utf8(bytes) {
                        payloads.push((image_id, RawXmpPayload::Text(text.to_string())));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(payloads)
}

fn decode_zlib_xmp(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 6 {
        return Err("compressed XMP packet is shorter than its header".to_string());
    }
    let declared = u32::from_be_bytes(bytes[..4].try_into().expect("four-byte header")) as usize;
    if declared > MAX_XMP_PACKET_DECOMPRESSED_BYTES {
        return Err(format!(
            "declared decompressed XMP size {declared} exceeds {MAX_XMP_PACKET_DECOMPRESSED_BYTES} bytes"
        ));
    }
    let decoder = ZlibDecoder::new(&bytes[4..]);
    let mut decoded = Vec::with_capacity(declared.min(1024 * 1024));
    decoder
        .take((MAX_XMP_PACKET_DECOMPRESSED_BYTES + 1) as u64)
        .read_to_end(&mut decoded)
        .map_err(|error| format!("XMP zlib decode failed: {error}"))?;
    if decoded.len() != declared {
        return Err(format!(
            "XMP decompressed size mismatch: header {declared}, actual {}",
            decoded.len()
        ));
    }
    String::from_utf8(decoded).map_err(|error| format!("decoded XMP is not UTF-8: {error}"))
}

fn has_iptc_markers(xml: &str) -> bool {
    XMP_IPTC_MARKERS.iter().any(|marker| xml.contains(marker))
}

/// Inflate (with bounded size), prefilter for IPTC markers, parse with
/// `redlnx_xmp::read_iptc` and sanitize. Returns `None` when the packet carries
/// no IPTC fields or cannot be decoded.
pub fn parse_lrcat_xmp_iptc(payload: &RawXmpPayload) -> Option<IptcFields> {
    let xml = match payload {
        RawXmpPayload::Text(text) => std::borrow::Cow::Borrowed(text.as_str()),
        RawXmpPayload::Zlib(bytes) => {
            let inflated = decode_zlib_xmp(bytes).ok()?;
            std::borrow::Cow::Owned(inflated)
        }
    };
    if !has_iptc_markers(&xml) {
        return None;
    }
    let raw = redlnx_xmp::read_iptc(&xml).ok()?;
    let cleaned: IptcFields = raw
        .into_iter()
        .filter_map(|(key, value)| sanitize_value(value).map(|value| (key, value)))
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}
