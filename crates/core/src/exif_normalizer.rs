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

//! EXIF normalizer: reads every EXIF tag through the native reader and maps
//! them to the canonical `ExifMetadata` fields, `raw_tags` included.
//!
//! The primary EXIF reader: it reads TIFF IFD entries directly, without
//! rawler's camera-specific decoder logic.

use redlnx_common::ExifMetadata;
use std::collections::HashMap;
use std::io::BufReader;
use std::path::Path;

use crate::exif_native::tag;
use crate::exif_native::{self, Exif, PRIMARY_IFD, Tag, Value};

/// Extract normalised EXIF metadata from a RAW (or TIFF/JPEG) file.
///
/// A TIFF container is tried over its head first ([`crate::exif_head`]); every
/// other container, and any head that cannot answer, goes through the whole
/// file. Both routes read the same standard fields and the same `raw_tags`.
pub fn extract_normalized(path: &Path) -> Result<ExifMetadata, Box<dyn std::error::Error>> {
    match extract_normalized_head(path) {
        Some(metadata) => Ok(metadata),
        None => extract_normalized_full(path),
    }
}

/// Link 1 over the file's head alone; `None` when only the full read can answer.
pub(crate) fn extract_normalized_head(path: &Path) -> Option<ExifMetadata> {
    let exif = crate::exif_head::parse_tiff_head(path)?;
    Some(build_metadata(&exif, raw_format_of(path)))
}

/// Link 1 over the whole container: the cost the head parse avoids, and the
/// reference its golden gate compares against.
pub(crate) fn extract_normalized_full(
    path: &Path,
) -> Result<ExifMetadata, Box<dyn std::error::Error>> {
    let file = std::fs::File::open(path)?;
    let mut buf = BufReader::new(file);
    let exif = exif_native::read_container(&mut buf)?;
    Ok(build_metadata(&exif, raw_format_of(path)))
}

fn raw_format_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_lowercase())
}

/// EXIF from in-memory JPEG bytes (the embedded preview of a raw whose
/// container the primary reader cannot open), metadata only. `raw_format`
/// stays `None`: this third link of the chain only fills holes and never
/// overwrites the extension the rawler step stamped.
pub(crate) fn extract_normalized_from_jpeg_bytes(
    bytes: &[u8],
) -> Result<ExifMetadata, Box<dyn std::error::Error>> {
    let exif = exif_native::parse_container(bytes)?;
    Ok(build_metadata(&exif, None))
}

/// Map a parsed native [`Exif`] container into [`ExifMetadata`], for the file
/// and embedded-JPEG readers alike.
pub(crate) fn build_metadata(exif: &Exif, raw_format: Option<String>) -> ExifMetadata {
    let make = get_ascii(exif, tag::MAKE);
    let model = get_ascii(exif, tag::MODEL);

    // --- raw_tags: every field as "TagName" → "display value" ---
    let raw_tags = collect_raw_tags(exif);

    let make_upper = make.as_deref().unwrap_or("").to_uppercase();

    ExifMetadata {
        make: make.clone(),
        model: model.clone(),
        lens: resolve_lens(exif, &raw_tags),
        lens_make: get_ascii(exif, tag::LENS_MAKE),
        focal_length: get_rational_f32(exif, tag::FOCAL_LENGTH)
            .or_else(|| resolve_from_raw_tags_f32(&raw_tags, &make_upper, FOCAL_LENGTH_FALLBACKS)),
        aperture: get_rational_f32(exif, tag::F_NUMBER)
            .or_else(|| resolve_from_raw_tags_f32(&raw_tags, &make_upper, APERTURE_FALLBACKS)),
        shutter_speed: get_rational_f32(exif, tag::EXPOSURE_TIME)
            .or_else(|| resolve_from_raw_tags_f32(&raw_tags, &make_upper, SHUTTER_FALLBACKS)),
        iso: resolve_iso(exif)
            .or_else(|| resolve_from_raw_tags_u32(&raw_tags, &make_upper, ISO_FALLBACKS)),
        date_taken: get_ascii(exif, tag::DATE_TIME_ORIGINAL),
        exposure_compensation: get_srational_f32(exif, tag::EXPOSURE_BIAS_VALUE),
        flash: get_first_u16(exif, tag::FLASH)
            .map(|v| v > 0)
            .or_else(|| resolve_flash_from_raw_tags(&raw_tags, &make_upper)),
        metering_mode: get_first_u16(exif, tag::METERING_MODE)
            .map(decode_metering_mode)
            .or_else(|| resolve_string_from_raw_tags(&raw_tags, &make_upper, METERING_FALLBACKS)),
        white_balance: get_first_u16(exif, tag::WHITE_BALANCE)
            .map(decode_white_balance)
            .or_else(|| resolve_string_from_raw_tags(&raw_tags, &make_upper, WB_FALLBACKS)),
        gps: resolve_gps(exif),
        gps_altitude_meters: resolve_gps_altitude(exif),
        orientation: get_first_u16(exif, tag::ORIENTATION),
        software: resolve_software(exif, &raw_tags),
        artist: get_ascii(exif, tag::ARTIST),
        copyright: get_ascii(exif, tag::COPYRIGHT),
        raw_format,
        raw_tags,
    }
}

/// EXIF `Software` (0x131) wins; `ProcessingSoftware` (0x000b — not a standard
/// tag constant) is recovered from `raw_tags` when a reader surfaced it.
fn resolve_software(exif: &Exif, raw_tags: &HashMap<String, String>) -> Option<String> {
    get_ascii(exif, tag::SOFTWARE).or_else(|| {
        raw_tags.iter().find_map(|(key, value)| {
            (key.to_ascii_lowercase().contains("processingsoftware") && !value.trim().is_empty())
                .then(|| value.trim().to_string())
        })
    })
}

// ─── Field extraction helpers ────────────────────────────────────────────────

fn get_ascii(exif: &Exif, tag: Tag) -> Option<String> {
    let field = exif.get_field(tag, PRIMARY_IFD)?;
    match &field.value {
        Value::Ascii(vecs) if !vecs.is_empty() => {
            let s = String::from_utf8_lossy(&vecs[0]).trim().to_string();
            if s.is_empty() { None } else { Some(s) }
        }
        // Some cameras store strings as Undefined
        Value::Undefined(bytes, _) => {
            let s = String::from_utf8_lossy(bytes).trim().to_string();
            if s.is_empty() { None } else { Some(s) }
        }
        _ => Some(field.display_value()),
    }
}

fn get_rational_f32(exif: &Exif, tag: Tag) -> Option<f32> {
    let field = exif.get_field(tag, PRIMARY_IFD)?;
    match &field.value {
        Value::Rational(vals) if !vals.is_empty() => {
            let r = &vals[0];
            if r.denom == 0 {
                None
            } else {
                Some(r.num as f32 / r.denom as f32)
            }
        }
        _ => None,
    }
}

fn get_srational_f32(exif: &Exif, tag: Tag) -> Option<f32> {
    let field = exif.get_field(tag, PRIMARY_IFD)?;
    match &field.value {
        Value::SRational(vals) if !vals.is_empty() => {
            let r = &vals[0];
            if r.denom == 0 {
                Some(0.0)
            } else {
                Some(r.num as f32 / r.denom as f32)
            }
        }
        _ => None,
    }
}

/// Decimal `[lat, lon]` from the EXIF GPS IFD, or `None` unless BOTH coordinates
/// are readable — half a fix is not a position.
///
/// The sign lives in `GPSLatitudeRef`/`GPSLongitudeRef` (`S`/`W` = negative),
/// never in the rationals. Out-of-range values are dropped, not clamped: a
/// clamped coordinate would be indexed as a real place.
fn resolve_gps(exif: &Exif) -> Option<[f64; 2]> {
    let lat = signed_coordinate(exif, tag::GPS_LATITUDE, tag::GPS_LATITUDE_REF, 'S')?;
    let lon = signed_coordinate(exif, tag::GPS_LONGITUDE, tag::GPS_LONGITUDE_REF, 'W')?;
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some([lat, lon])
}

fn signed_coordinate(exif: &Exif, tag: Tag, ref_tag: Tag, negative_ref: char) -> Option<f64> {
    let degrees = dms_degrees(exif, tag)?;
    let negative = get_ascii(exif, ref_tag)
        .and_then(|value| value.trim().chars().next())
        .is_some_and(|hemisphere| hemisphere.eq_ignore_ascii_case(&negative_ref));
    Some(if negative { -degrees } else { degrees })
}

/// Degrees-minutes-seconds triplet collapsed to decimal degrees. A short field
/// is tolerated (some writers omit seconds) but a missing degrees component is
/// not a coordinate.
fn dms_degrees(exif: &Exif, tag: Tag) -> Option<f64> {
    let field = exif.get_field(tag, PRIMARY_IFD)?;
    let Value::Rational(parts) = &field.value else {
        return None;
    };
    let mut degrees = 0.0f64;
    for (index, scale) in [1.0f64, 60.0, 3600.0].into_iter().enumerate() {
        let Some(part) = parts.get(index) else { break };
        if part.denom == 0 {
            return None;
        }
        degrees += (part.num as f64 / part.denom as f64) / scale;
    }
    parts.first().map(|_| degrees)
}

fn resolve_gps_altitude(exif: &Exif) -> Option<f64> {
    let field = exif.get_field(tag::GPS_ALTITUDE, PRIMARY_IFD)?;
    let Value::Rational(values) = &field.value else {
        return None;
    };
    let value = values.first().filter(|value| value.denom != 0)?;
    let altitude = f64::from(value.num) / f64::from(value.denom);
    let reference = match exif.get_field(tag::GPS_ALTITUDE_REF, PRIMARY_IFD) {
        Some(field) => field.value.get_uint(0)?,
        None => 0,
    };
    match reference {
        0 => Some(altitude),
        1 => Some(-altitude),
        _ => None,
    }
}

fn get_first_u16(exif: &Exif, tag: Tag) -> Option<u16> {
    let field = exif.get_field(tag, PRIMARY_IFD)?;
    match &field.value {
        Value::Short(vals) if !vals.is_empty() => Some(vals[0]),
        Value::Long(vals) if !vals.is_empty() => Some(vals[0] as u16),
        _ => None,
    }
}

// ─── Composite / fallback resolution ────────────────────────────────────────

/// ISO: try PhotographicSensitivity (0x8827), then ISOSpeed (0x8833).
fn resolve_iso(exif: &Exif) -> Option<u32> {
    // PhotographicSensitivity (the old "ISOSpeedRatings" tag 0x8827)
    if let Some(field) = exif.get_field(tag::PHOTOGRAPHIC_SENSITIVITY, PRIMARY_IFD) {
        match &field.value {
            Value::Short(v) if !v.is_empty() && v[0] > 0 => return Some(v[0] as u32),
            Value::Long(v) if !v.is_empty() && v[0] > 0 => return Some(v[0]),
            _ => {}
        }
    }
    // ISOSpeed (newer 32-bit tag 0x8833)
    if let Some(field) = exif.get_field(tag::ISO_SPEED, PRIMARY_IFD) {
        match &field.value {
            Value::Long(v) if !v.is_empty() && v[0] > 0 => return Some(v[0]),
            _ => {}
        }
    }
    None
}

/// Lens: standard LensModel, then search raw_tags for vendor-specific keys.
fn resolve_lens(exif: &Exif, raw_tags: &HashMap<String, String>) -> Option<String> {
    // 1. Standard field
    if let Some(s) = get_ascii(exif, tag::LENS_MODEL)
        && !s.is_empty()
    {
        return Some(s);
    }

    // Match tag leaves, never LensMake/LensSerialNumber or arbitrary substrings.
    // Sorting makes competing vendor tags independent of HashMap iteration order.
    let mut tags: Vec<_> = raw_tags.iter().collect();
    tags.sort_by_key(|(key, _)| *key);
    for leaf in ["LensModel", "LensType", "LensID", "Lens", "LensInfo"] {
        for (key, value) in &tags {
            let key_leaf = key.rsplit(['.', ':']).next().unwrap_or(key);
            let value = value.trim().trim_matches('"').trim();
            if key_leaf.eq_ignore_ascii_case(leaf)
                && !value.starts_with('(')
                && value.chars().any(|c| c.is_ascii_alphabetic())
                && value.chars().any(|c| c.is_ascii_digit())
            {
                return Some(value.to_owned());
            }
        }
    }

    None
}

// ─── Vendor fallback tables (generated from raw.pixls.us analysis) ───────────
//
// Each entry: (vendor_prefix, &[tag_leaf_fragments])

struct VendorFallback {
    vendor: &'static str,
    tag_fragments: &'static [&'static str],
}

static ISO_FALLBACKS: &[VendorFallback] = &[
    VendorFallback {
        vendor: "CANON",
        tag_fragments: &["ISOSpeed"],
    },
    VendorFallback {
        vendor: "NIKON",
        tag_fragments: &["ISO", "ISOExpansion"],
    },
    VendorFallback {
        vendor: "PANASONIC",
        tag_fragments: &["ISOSpeed", "ProgramISO"],
    },
    VendorFallback {
        vendor: "LEICA",
        tag_fragments: &["ISOSpeed"],
    },
];

static FOCAL_LENGTH_FALLBACKS: &[VendorFallback] = &[VendorFallback {
    vendor: "CANON",
    tag_fragments: &["FocalLength"],
}];

static APERTURE_FALLBACKS: &[VendorFallback] = &[VendorFallback {
    vendor: "MINOLTA",
    tag_fragments: &["FNumber", "MaxAperture"],
}];

static SHUTTER_FALLBACKS: &[VendorFallback] = &[VendorFallback {
    vendor: "MINOLTA",
    tag_fragments: &["ExposureTime"],
}];

static METERING_FALLBACKS: &[VendorFallback] = &[VendorFallback {
    vendor: "CANON",
    tag_fragments: &["MeteringMode"],
}];

static WB_FALLBACKS: &[VendorFallback] = &[
    VendorFallback {
        vendor: "CANON",
        tag_fragments: &["WhiteBalance"],
    },
    VendorFallback {
        vendor: "NIKON",
        tag_fragments: &["WhiteBalance"],
    },
    VendorFallback {
        vendor: "OLYMPUS",
        tag_fragments: &["WhiteBalance"],
    },
    VendorFallback {
        vendor: "MINOLTA",
        tag_fragments: &["WhiteBalance"],
    },
    VendorFallback {
        vendor: "PANASONIC",
        tag_fragments: &["WhiteBalance", "WBRedLevel"],
    },
    VendorFallback {
        vendor: "LEICA",
        tag_fragments: &["WBRedLevel"],
    },
];

/// Search raw_tags for a numeric (u32) value using vendor-specific fallbacks.
fn resolve_from_raw_tags_u32(
    raw_tags: &HashMap<String, String>,
    make_upper: &str,
    fallbacks: &[VendorFallback],
) -> Option<u32> {
    let val_str = find_vendor_tag(raw_tags, make_upper, fallbacks)?;
    parse_first_number_u32(&val_str)
}

/// Search raw_tags for a numeric (f32) value using vendor-specific fallbacks.
fn resolve_from_raw_tags_f32(
    raw_tags: &HashMap<String, String>,
    make_upper: &str,
    fallbacks: &[VendorFallback],
) -> Option<f32> {
    let val_str = find_vendor_tag(raw_tags, make_upper, fallbacks)?;
    parse_first_number_f32(&val_str)
}

/// Search raw_tags for a string value using vendor-specific fallbacks.
fn resolve_string_from_raw_tags(
    raw_tags: &HashMap<String, String>,
    make_upper: &str,
    fallbacks: &[VendorFallback],
) -> Option<String> {
    let val = find_vendor_tag(raw_tags, make_upper, fallbacks)?;
    if val.is_empty() { None } else { Some(val) }
}

/// Flash fallback: Canon stores flash mode in MakerNote.
fn resolve_flash_from_raw_tags(
    raw_tags: &HashMap<String, String>,
    make_upper: &str,
) -> Option<bool> {
    if !make_upper.contains("CANON") {
        return None;
    }
    for (key, val) in raw_tags {
        let key_lower = key.to_lowercase();
        if key_lower.contains("flashmode") || key_lower.contains("flashactivity") {
            let val_lower = val.to_lowercase();
            if val_lower.contains("off") || val_lower.contains("no") || val == "0" {
                return Some(false);
            }
            return Some(true);
        }
    }
    None
}

/// Find the first matching vendor tag value from raw_tags.
fn find_vendor_tag(
    raw_tags: &HashMap<String, String>,
    make_upper: &str,
    fallbacks: &[VendorFallback],
) -> Option<String> {
    for fb in fallbacks {
        if !make_upper.contains(fb.vendor) {
            continue;
        }
        for fragment in fb.tag_fragments {
            let frag_lower = fragment.to_lowercase();
            for (key, val) in raw_tags {
                let key_lower = key.to_lowercase();
                if key_lower.contains(&frag_lower)
                    && !key_lower.starts_with("exif.photo.")
                    && !val.is_empty()
                    && !val.starts_with('(')
                {
                    return Some(val.clone());
                }
            }
        }
    }
    None
}

/// Parse first numeric value from a display string like "3200" or "F13" or "1/6 s".
fn parse_first_number_u32(s: &str) -> Option<u32> {
    let cleaned: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    cleaned.parse().ok().filter(|&v| v > 0)
}

fn parse_first_number_f32(s: &str) -> Option<f32> {
    // Handle "F13" → 13.0, "1/6 s" → 0.1667, "51.0 mm" → 51.0
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('F') {
        return rest.trim().parse().ok();
    }
    if s.contains('/') {
        let parts: Vec<&str> = s.split(|c: char| !c.is_ascii_digit() && c != '.').collect();
        if parts.len() >= 2 {
            let num: f32 = parts[0].parse().ok()?;
            let den: f32 = parts[1].parse().ok()?;
            if den > 0.0 {
                return Some(num / den);
            }
        }
    }
    // Try parsing as plain float, stripping units
    let numeric: String = s
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    numeric.parse().ok().filter(|&v: &f32| v > 0.0)
}

// ─── raw_tags collection ─────────────────────────────────────────────────────

fn collect_raw_tags(exif: &Exif) -> HashMap<String, String> {
    let mut tags = HashMap::new();
    for field in exif.fields() {
        let key = format!("{}", field.tag);
        let val = exif.display_with_unit(field);
        // Skip huge binary blobs
        if val.len() < 512 {
            tags.insert(key, val);
        }
    }
    tags
}

// ─── EXIF code → human-readable string ──────────────────────────────────────

fn decode_metering_mode(code: u16) -> String {
    match code {
        0 => "Unknown",
        1 => "Average",
        2 => "CenterWeightedAverage",
        3 => "Spot",
        4 => "MultiSpot",
        5 => "Pattern",
        6 => "Partial",
        255 => "Other",
        _ => "Unknown",
    }
    .to_string()
}

/// Decode the standard EXIF `WhiteBalance` tag (0xa403): 0 = Auto, 1 = Manual.
/// Shared with the rawler fallback (`map_rawler_metadata`) so both readers
/// emit the same string.
pub(crate) fn decode_white_balance(code: u16) -> String {
    match code {
        0 => "Auto",
        1 => "Manual",
        _ => "Unknown",
    }
    .to_string()
}
