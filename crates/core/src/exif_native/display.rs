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

//! Value formatting: the string a field prints, and the unit appended to it.
//!
//! Ported from kamadak-exif 0.5.5 `tag.rs` display functions (BSD-2-Clause,
//! © 2016-2017 KAMADA Ken'ichi). These strings are not cosmetic: they are the
//! values of `ExifMetadata::raw_tags`, which the vendor fallbacks in
//! `exif_normalizer` parse back into ISO, aperture and white balance. A comma,
//! a quote or a decimal digit out of place is a metadata regression.

use std::fmt::{self, Write as _};

use super::tags::{Disp, Tag, UnitPiece, unit_default};
use super::value::Value;

pub(super) fn write_value(out: &mut String, tag: Tag, value: &Value) {
    let _ = write_display(out, tag.display(), value);
}

/// The value followed by its unit, where a unit that names another tag is
/// resolved against `lookup` (the same IFD), then that tag's own default.
pub(super) fn write_value_with_unit(
    out: &mut String,
    tag: Tag,
    value: &Value,
    lookup: impl Fn(Tag) -> Option<&'static str> + Copy,
    resolve: impl Fn(Tag) -> Option<String>,
) {
    let unit = tag.unit();
    if unit.is_empty() {
        write_value(out, tag, value);
        return;
    }
    for piece in unit {
        match piece {
            UnitPiece::Value => write_value(out, tag, value),
            UnitPiece::Str(text) => out.push_str(text),
            UnitPiece::Tag(referenced) => match resolve(*referenced) {
                Some(rendered) => out.push_str(&rendered),
                None => match lookup(*referenced) {
                    Some(fallback) => out.push_str(fallback),
                    None => out.push_str(&format!("[{referenced} missing]")),
                },
            },
        }
    }
}

pub(super) fn unit_fallback(tag: Tag) -> Option<&'static str> {
    unit_default(tag)
}

fn write_display(out: &mut String, display: Disp, value: &Value) -> fmt::Result {
    match display {
        Disp::Default => default(out, value),
        Disp::Decimal => decimal(out, value),
        Disp::OptDecimal => optional_decimal(out, value),
        Disp::UintEnum(name, table) => match value.get_uint(0).and_then(|code| lookup(table, code))
        {
            Some(text) => {
                out.push_str(text);
                Ok(())
            }
            None => reserved(out, value, name),
        },
        Disp::AsciiEnum(name, table) => match value
            .ascii_first()
            .and_then(|first| table.iter().find(|(key, _)| *key == first))
        {
            Some((_, text)) => {
                out.push_str(text);
                Ok(())
            }
            None => reserved(out, value, name),
        },
        Disp::UndefEnum(name, table) => match value
            .undefined()
            .and_then(<[u8]>::first)
            .and_then(|code| table.iter().find(|(key, _)| key == code))
        {
            Some((_, text)) => {
                out.push_str(text);
                Ok(())
            }
            None => reserved(out, value, name),
        },
        Disp::DateTime => date_time(out, value),
        Disp::ExposureTime => exposure_time(out, value),
        Disp::ExifVersion => version(out, value, false),
        Disp::InteropVersion => version(out, value, true),
        Disp::ComponentsConfig => components_config(out, value),
        Disp::Flash => flash(out, value),
        Disp::DigitalZoomRatio => match value.rational().and_then(<[_]>::first).map(|r| r.num) {
            Some(0) => {
                out.push_str("unused");
                Ok(())
            }
            _ => decimal(out, value),
        },
        Disp::FocalLength35 => match value.get_uint(0) {
            Some(0) => {
                out.push_str("unknown");
                Ok(())
            }
            _ => default(out, value),
        },
        Disp::LensSpec => lens_specification(out, value),
        Disp::SubjectArea => subject_area(out, value),
        Disp::SubjectDistance => subject_distance(out, value),
        Disp::YCbCrSubSampling => ycbcr_subsampling(out, value),
        Disp::CompositeCount => match (value.get_uint(0), value.get_uint(1)) {
            (Some(total), Some(used)) => write!(out, "total {total}, used {used}"),
            _ => default(out, value),
        },
        Disp::GpsVersion => match value.byte().and_then(|b| b.get(..4)) {
            Some(v) => write!(out, "{}.{}.{}.{}", v[0], v[1], v[2], v[3]),
            None => default(out, value),
        },
        Disp::GpsDms => match value.rational().and_then(|r| r.get(..3)) {
            Some(v) => write!(
                out,
                "{} deg {} min {} sec",
                v[0].to_f64(),
                v[1].to_f64(),
                v[2].to_f64()
            ),
            None => default(out, value),
        },
        Disp::GpsTimeStamp => gps_time_stamp(out, value),
        Disp::GpsDateStamp => gps_date_stamp(out, value),
        Disp::GpsLatLongRef => match value.ascii_first() {
            Some([c]) if c.is_ascii_uppercase() => {
                out.push(*c as char);
                Ok(())
            }
            _ => default(out, value),
        },
        Disp::AsciiInUndef => match value.undefined() {
            Some(bytes) => {
                ascii(out, bytes);
                Ok(())
            }
            None => default(out, value),
        },
    }
}

fn lookup(table: &[(u32, &'static str)], code: u32) -> Option<&'static str> {
    table
        .iter()
        .find_map(|(key, text)| (*key == code).then_some(*text))
}

fn default(out: &mut String, value: &Value) -> fmt::Result {
    match value {
        Value::Byte(v) => comma(out, v),
        Value::Ascii(v) => {
            for (index, part) in v.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                ascii(out, part);
            }
            Ok(())
        }
        Value::Short(v) => comma(out, v),
        Value::Long(v) => comma(out, v),
        Value::Rational(v) => comma(out, v),
        Value::SByte(v) => comma(out, v),
        Value::Undefined(v, _) => {
            // A MakerNote runs to tens of kilobytes: this loop is the hot path
            // of the whole formatter and must not allocate per byte.
            out.reserve(2 + v.len() * 2);
            out.push_str("0x");
            for byte in v {
                write!(out, "{byte:02x}")?;
            }
            Ok(())
        }
        Value::SShort(v) => comma(out, v),
        Value::SLong(v) => comma(out, v),
        Value::SRational(v) => comma(out, v),
        Value::Float(v) => comma(out, v),
        Value::Double(v) => comma(out, v),
        Value::Unknown(type_code, count, offset) => write!(
            out,
            "unknown value (type={type_code}, count={count}, offset={offset:#x})"
        ),
    }
}

fn comma<T: fmt::Display>(out: &mut String, values: &[T]) -> fmt::Result {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        write!(out, "{value}")?;
    }
    Ok(())
}

/// An ASCII run prints quoted, with backslash escapes and `\xNN` for anything
/// outside printable ASCII, so a binary blob can never break the line.
fn ascii(out: &mut String, bytes: &[u8]) {
    out.reserve(bytes.len() + 2);
    out.push('"');
    for &byte in bytes {
        match byte {
            b'\\' | b'"' => {
                out.push('\\');
                out.push(byte as char);
            }
            0x20..=0x7e => out.push(byte as char),
            _ => {
                let _ = write!(out, "\\x{byte:02x}");
            }
        }
    }
    out.push('"');
}

fn reserved(out: &mut String, value: &Value, name: &str) -> fmt::Result {
    out.push_str(&format!("[reserved {name} "));
    default(out, value)?;
    out.push(']');
    Ok(())
}

fn decimal(out: &mut String, value: &Value) -> fmt::Result {
    match value {
        Value::Rational(v) => comma(out, &v.iter().map(|r| r.to_f64()).collect::<Vec<_>>()),
        Value::SRational(v) => comma(out, &v.iter().map(|r| r.to_f64()).collect::<Vec<_>>()),
        _ => default(out, value),
    }
}

/// A denominator of all-ones marks "unknown" for the environmental tags.
fn optional_decimal(out: &mut String, value: &Value) -> fmt::Result {
    match value {
        Value::Rational(v) if !v.is_empty() => match v[0].denom != 0xffff_ffff {
            true => {
                out.push_str(&v[0].to_f64().to_string());
                Ok(())
            }
            false => {
                out.push_str("unknown");
                Ok(())
            }
        },
        Value::SRational(v) if !v.is_empty() => match v[0].denom != -1 {
            true => {
                out.push_str(&v[0].to_f64().to_string());
                Ok(())
            }
            false => {
                out.push_str("unknown");
                Ok(())
            }
        },
        _ => decimal(out, value),
    }
}

fn date_time(out: &mut String, value: &Value) -> fmt::Result {
    if let Some(raw) = value.ascii_first() {
        if raw == b"    :  :     :  :  " || raw == b"                   " {
            return {
                out.push_str("unknown");
                Ok(())
            };
        }
        if raw.len() >= 19
            && raw[4] == b':'
            && raw[7] == b':'
            && raw[10] == b' '
            && raw[13] == b':'
            && raw[16] == b':'
            && let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
                atou(&raw[0..4]),
                atou(&raw[5..7]),
                atou(&raw[8..10]),
                atou(&raw[11..13]),
                atou(&raw[14..16]),
                atou(&raw[17..19]),
            )
        {
            return write!(
                out,
                "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
            );
        }
    }
    default(out, value)
}

/// Sub-second exposures print as `1/x` with a fractional x, the way a shutter
/// speed is read off a camera.
fn exposure_time(out: &mut String, value: &Value) -> fmt::Result {
    if let Some(time) = value.rational().and_then(<[_]>::first) {
        if time.num >= time.denom {
            return {
                out.push_str(&time.to_f64().to_string());
                Ok(())
            };
        } else if time.num != 0 {
            return write!(out, "1/{}", f64::from(time.denom) / f64::from(time.num));
        }
    }
    default(out, value)
}

fn version(out: &mut String, value: &Value, always_two_digits: bool) -> fmt::Result {
    if let Some(raw) = value.undefined().filter(|raw| raw.len() == 4)
        && let (Some(major), Some(minor)) = (atou(&raw[0..2]), atou(&raw[2..4]))
    {
        return match !always_two_digits && minor % 10 == 0 {
            true => write!(out, "{major}.{}", minor / 10),
            false => write!(out, "{major}.{minor:02}"),
        };
    }
    default(out, value)
}

fn components_config(out: &mut String, value: &Value) -> fmt::Result {
    match value.undefined() {
        Some(components) => {
            for component in components {
                out.push_str(match component {
                    0 => "_",
                    1 => "Y",
                    2 => "Cb",
                    3 => "Cr",
                    4 => "R",
                    5 => "G",
                    6 => "B",
                    _ => "?",
                });
            }
            Ok(())
        }
        None => default(out, value),
    }
}

/// The Flash tag packs six independent bit fields; every one of them is spelled
/// out because a bare number tells a reader nothing.
fn flash(out: &mut String, value: &Value) -> fmt::Result {
    const FIRED: [&str; 2] = ["not fired", "fired"];
    const RETURN: [&str; 4] = [
        ", no return light detection function",
        ", return light status 1 (reserved)",
        ", return light not detected",
        ", return light detected",
    ];
    const AUTO: [&str; 4] = [
        ", auto mode 0 (unknown)",
        ", forced",
        ", suppressed",
        ", auto",
    ];
    const FUNCTION: [&str; 2] = ["", ", no function present"];
    const RED_EYE: [&str; 2] = ["", ", red-eye reduction"];

    match value.get_uint(0) {
        Some(bits) => {
            let bits = bits as usize;
            out.push_str(FIRED[bits & 1]);
            out.push_str(RETURN[bits >> 1 & 3]);
            out.push_str(AUTO[bits >> 3 & 3]);
            out.push_str(FUNCTION[bits >> 5 & 1]);
            out.push_str(RED_EYE[bits >> 6 & 1]);
            if bits >> 7 != 0 {
                out.push_str(", unknown MSB bits");
            }
            Ok(())
        }
        None => default(out, value),
    }
}

fn lens_specification(out: &mut String, value: &Value) -> fmt::Result {
    match value.rational().and_then(|r| r.get(..4)) {
        Some(v) => write!(
            out,
            "{}-{} mm, f/{}-{}",
            v[0].to_f64(),
            v[1].to_f64(),
            v[2].to_f64(),
            v[3].to_f64()
        ),
        None => default(out, value),
    }
}

fn subject_area(out: &mut String, value: &Value) -> fmt::Result {
    match (
        value.get_uint(0),
        value.get_uint(1),
        value.get_uint(2),
        value.get_uint(3),
    ) {
        (Some(x), Some(y), Some(d), Some(h)) => {
            write!(out, "rectangle (x={x}, y={y}, w={d}, h={h})")
        }
        (Some(x), Some(y), Some(d), None) => {
            write!(out, "circle (x={x}, y={y}, d={d})")
        }
        (Some(x), Some(y), None, _) => write!(out, "point (x={x}, y={y})"),
        _ => default(out, value),
    }
}

fn subject_distance(out: &mut String, value: &Value) -> fmt::Result {
    if let Some(distance) = value.rational().and_then(<[_]>::first) {
        if distance.num == 0 {
            return {
                out.push_str("unknown");
                Ok(())
            };
        } else if distance.num == 0xffff_ffff {
            return {
                out.push_str("infinity");
                Ok(())
            };
        }
    }
    decimal(out, value)
}

fn ycbcr_subsampling(out: &mut String, value: &Value) -> fmt::Result {
    let pair = (
        value.get_uint(0).unwrap_or(0),
        value.get_uint(1).unwrap_or(0),
    );
    let text = match pair {
        (1, 1) => "full horizontally, full vertically (4:4:4)",
        (2, 1) => "half horizontally, full vertically (4:2:2)",
        (2, 2) => "half horizontally, half vertically (4:2:0)",
        (4, 1) => "quarter horizontally, full vertically (4:1:1)",
        (4, 2) => "quarter horizontally, half vertically",
        (4, 4) => "quarter horizontally, quarter vertically",
        _ => return default(out, value),
    };
    {
        out.push_str(text);
        Ok(())
    }
}

fn gps_time_stamp(out: &mut String, value: &Value) -> fmt::Result {
    match value.rational().and_then(|r| r.get(..3)) {
        Some(v) => {
            let (hour, minute, second) = (v[0].to_f64(), v[1].to_f64(), v[2].to_f64());
            let pad = |x: f64| if x < 10.0 { "0" } else { "" };
            write!(
                out,
                "{}{hour}:{}{minute}:{}{second}",
                pad(hour),
                pad(minute),
                pad(second)
            )
        }
        None => default(out, value),
    }
}

fn gps_date_stamp(out: &mut String, value: &Value) -> fmt::Result {
    if let Some(raw) = value.ascii_first()
        && raw.len() >= 10
        && raw[4] == b':'
        && raw[7] == b':'
        && let (Some(year), Some(month), Some(day)) =
            (atou(&raw[0..4]), atou(&raw[5..7]), atou(&raw[8..10]))
    {
        return write!(out, "{year:04}-{month:02}-{day:02}");
    }
    default(out, value)
}

/// Strict ASCII-decimal: any non-digit makes the whole run unreadable, which is
/// what sends a malformed date back to the default formatting.
fn atou(bytes: &[u8]) -> Option<u16> {
    if bytes.is_empty() {
        return None;
    }
    let mut value: u16 = 0;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.wrapping_mul(10).wrapping_add(u16::from(byte - b'0'));
    }
    Some(value)
}

pub(super) const RESOLUTION_UNIT_INCH: &str = "inch";

pub const COMPRESSION: &[(u32, &str)] = &[
    (1, "uncompressed"),
    (2, "Modified Huffman"),
    (6, "JPEG"),
    (32773, "PackBits"),
];
pub const PHOTOMETRIC: &[(u32, &str)] = &[
    (0, "white is zero"),
    (1, "black is zero"),
    (2, "RGB"),
    (3, "palette color"),
    (4, "transparency mask"),
    (6, "YCbCr"),
];
pub const ORIENTATION: &[(u32, &str)] = &[
    (1, "row 0 at top and column 0 at left"),
    (2, "row 0 at top and column 0 at right"),
    (3, "row 0 at bottom and column 0 at right"),
    (4, "row 0 at bottom and column 0 at left"),
    (5, "row 0 at left and column 0 at top"),
    (6, "row 0 at right and column 0 at top"),
    (7, "row 0 at right and column 0 at bottom"),
    (8, "row 0 at left and column 0 at bottom"),
];
pub const PLANAR_CONFIG: &[(u32, &str)] = &[(1, "chunky"), (2, "planar")];
pub const RESOLUTION_UNIT: &[(u32, &str)] = &[
    (1, "no absolute unit"),
    (2, RESOLUTION_UNIT_INCH),
    (3, "cm"),
];
pub const YCBCR_POSITION: &[(u32, &str)] = &[(1, "centered"), (2, "co-sited")];
pub const EXPOSURE_PROGRAM: &[(u32, &str)] = &[
    (0, "not defined"),
    (1, "manual"),
    (2, "normal program"),
    (3, "aperture priority"),
    (4, "shutter priority"),
    (5, "creative program"),
    (6, "action program"),
    (7, "portrait mode"),
    (8, "landscape mode"),
];
pub const SENSITIVITY_TYPE: &[(u32, &str)] = &[
    (0, "unknown"),
    (1, "SOS"),
    (2, "REI"),
    (3, "ISO speed"),
    (4, "SOS/REI"),
    (5, "SOS/ISO speed"),
    (6, "REI/ISO speed"),
    (7, "SOS/REI/ISO speed"),
];
pub const METERING_MODE: &[(u32, &str)] = &[
    (0, "unknown"),
    (1, "average"),
    (2, "center-weighted average"),
    (3, "spot"),
    (4, "multi-spot"),
    (5, "pattern"),
    (6, "partial"),
    (255, "other"),
];
pub const LIGHT_SOURCE: &[(u32, &str)] = &[
    (0, "unknown"),
    (1, "daylight"),
    (2, "fluorescent"),
    (3, "tungsten"),
    (4, "flash"),
    (9, "fine weather"),
    (10, "cloudy weather"),
    (11, "shade"),
    (12, "daylight fluorescent (D 5700-7100K)"),
    (13, "day white fluorescent (N 4600-5500K)"),
    (14, "cool white fluorescent (W 3800-4500K)"),
    (15, "white fluorescent (WW 3250-3800K)"),
    (16, "warm white fluorescent (L 2600-3250K)"),
    (17, "standard light A"),
    (18, "standard light B"),
    (19, "standard light C"),
    (20, "D55"),
    (21, "D65"),
    (22, "D75"),
    (23, "D50"),
    (24, "ISO studio tungsten"),
    (255, "other"),
];
pub const COLOR_SPACE: &[(u32, &str)] = &[(1, "sRGB"), (0xffff, "uncalibrated")];
pub const SENSING_METHOD: &[(u32, &str)] = &[
    (1, "not defined"),
    (2, "one-chip color area sensor"),
    (3, "two-chip color area sensor"),
    (4, "three-chip color area sensor"),
    (5, "color sequential area sensor"),
    (7, "trilinear sensor"),
    (8, "color sequential linear sensor"),
];
pub const CUSTOM_RENDERED: &[(u32, &str)] = &[(0, "normal process"), (1, "custom process")];
pub const EXPOSURE_MODE: &[(u32, &str)] = &[
    (0, "auto exposure"),
    (1, "manual exposure"),
    (2, "auto bracket"),
];
pub const WHITE_BALANCE: &[(u32, &str)] = &[(0, "auto white balance"), (1, "manual white balance")];
pub const SCENE_CAPTURE: &[(u32, &str)] = &[
    (0, "standard"),
    (1, "landscape"),
    (2, "portrait"),
    (3, "night scene"),
];
pub const GAIN_CONTROL: &[(u32, &str)] = &[
    (0, "none"),
    (1, "low gain up"),
    (2, "high gain up"),
    (3, "low gain down"),
    (4, "high gain down"),
];
pub const CONTRAST: &[(u32, &str)] = &[(0, "normal"), (1, "soft"), (2, "hard")];
pub const SATURATION: &[(u32, &str)] =
    &[(0, "normal"), (1, "low saturation"), (2, "high saturation")];
pub const SHARPNESS: &[(u32, &str)] = &[(0, "normal"), (1, "soft"), (2, "hard")];
pub const SUBJECT_DISTANCE_RANGE: &[(u32, &str)] = &[
    (0, "unknown"),
    (1, "macro"),
    (2, "close view"),
    (3, "distant view"),
];
pub const COMPOSITE_IMAGE: &[(u32, &str)] = &[
    (0, "unknown"),
    (1, "non-composite"),
    (2, "composite (general)"),
    (3, "composite (at the moment of shooting)"),
];
pub const GPS_ALTITUDE_REF: &[(u32, &str)] = &[(0, "above sea level"), (1, "below sea level")];
pub const GPS_DIFFERENTIAL: &[(u32, &str)] = &[
    (0, "no differential correction"),
    (1, "differential correction applied"),
];

pub const GPS_STATUS: &[(&[u8], &str)] = &[
    (b"A", "measurement in progress"),
    (b"V", "measurement interrupted"),
];
pub const GPS_MEASURE_MODE: &[(&[u8], &str)] = &[
    (b"2", "2-dimensional measurement"),
    (b"3", "3-dimensional measurement"),
];
pub const GPS_SPEED_REF: &[(&[u8], &str)] = &[(b"K", "km/h"), (b"M", "mph"), (b"N", "knots")];
pub const GPS_DIRECTION_REF: &[(&[u8], &str)] =
    &[(b"T", "true direction"), (b"M", "magnetic direction")];
pub const GPS_DISTANCE_REF: &[(&[u8], &str)] =
    &[(b"K", "km"), (b"M", "miles"), (b"N", "nautical miles")];

pub const FILE_SOURCE: &[(u8, &str)] = &[
    (0, "others"),
    (1, "transparency scanner"),
    (2, "reflective scanner"),
    (3, "digital still camera"),
];
pub const SCENE_TYPE: &[(u8, &str)] = &[(1, "directly photographed image")];
