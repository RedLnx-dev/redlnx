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

use std::fmt;
use std::io::ErrorKind;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use redlnx_common::DevelopSettings;

use crate::xmp_parser::parse_xmp_content;

#[derive(Debug)]
pub enum XmpLoadError {
    Io(std::io::Error),
    Malformed(String),
}

impl fmt::Display for XmpLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Malformed(error) => write!(formatter, "malformed XML: {error}"),
        }
    }
}

#[derive(Debug)]
pub enum XmpLoadState {
    Absent,
    Parsed(Box<DevelopSettings>),
    Invalid(XmpLoadError),
}

pub fn load_xmp(path: &Path) -> XmpLoadState {
    load_xmp_unless(path, |_| false)
}

/// [`load_xmp`], reading a sidecar that yields to the catalog develop as absent.
pub fn load_xmp_over_catalog(path: &Path, catalog_touched_unix: Option<i64>) -> XmpLoadState {
    load_xmp_unless(path, |content| {
        foreign_sidecar_yields(content, catalog_touched_unix)
    })
}

/// A foreign sidecar (no RedLnx namespace) yields to the catalog develop when
/// it holds no develop or was not written after the catalog's last touch.
pub fn foreign_sidecar_yields(content: &str, catalog_touched_unix: Option<i64>) -> bool {
    // A sidecar saved by the same edit lands just after the catalog touch.
    const SAME_WRITE_SECONDS: i64 = 2;
    if content.contains("xmlns:redlnx") {
        return false;
    }
    is_empty_crs_develop(content)
        || metadata_date_unix(content)
            .zip(catalog_touched_unix)
            .is_some_and(|(written, touched)| written <= touched + SAME_WRITE_SECONDS)
}

/// An embedded packet stands in for an absent sidecar only with a develop to
/// show: `crs:` settings beyond the file name and a neutral crop, declared
/// (`crs:HasSettings` not false) and not already baked into the pixels (an
/// exported JPEG or TIFF carries its source's settings under
/// `crs:AlreadyApplied`).
fn holds_develop(content: &str) -> bool {
    !is_empty_crs_develop(content)
        && !crs_properties(content).any(|(name, value)| {
            (name == "HasSettings" && value.eq_ignore_ascii_case("false"))
                || (name == "AlreadyApplied" && value.eq_ignore_ascii_case("true"))
        })
}

/// Whether the packet embedded in `photo` holds a develop still to apply to
/// it: [`holds_develop`], written for this file (`crs:RawFileName` absent or
/// naming it), and not by RedLnx, which writes XMP into no file but its
/// exports. An export carries the develop of its source already applied.
pub(crate) fn develop_to_apply(packet: &str, photo: &Path) -> bool {
    let named_for_photo = crs_properties(packet)
        .find(|(name, _)| *name == "RawFileName")
        .is_none_or(|(_, value)| {
            photo
                .file_name()
                .is_some_and(|own| own.eq_ignore_ascii_case(value))
        });
    let exported = packet.contains("xmlns:redlnx") || packet.contains("x:xmptk=\"RedLnx");
    holds_develop(packet) && named_for_photo && !exported
}

/// Only the file name and a neutral crop under `crs:`.
fn is_empty_crs_develop(content: &str) -> bool {
    const NEUTRAL: [(&str, &str); 7] = [
        ("CropTop", "0"),
        ("CropLeft", "0"),
        ("CropBottom", "1"),
        ("CropRight", "1"),
        ("CropAngle", "0"),
        ("CropConstrainToWarp", "0"),
        ("HasCrop", "False"),
    ];
    crs_properties(content).all(|(name, value)| {
        name == "RawFileName"
            || NEUTRAL.iter().any(|(key, neutral)| {
                *key == name
                    && (value.eq_ignore_ascii_case(neutral)
                        || value
                            .parse::<f64>()
                            .is_ok_and(|v| v.to_string() == *neutral))
            })
    })
}

/// The value of the `crs:` property `key`.
pub(crate) fn crs_property<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    crs_properties(content)
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value)
}

/// `crs:` properties as attributes or simple elements.
fn crs_properties(content: &str) -> impl Iterator<Item = (&str, &str)> {
    content.match_indices("crs:").filter_map(move |(at, _)| {
        let rest = &content[at + 4..];
        let name_len = rest
            .find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(name_len);
        let before = content[..at].chars().next_back();
        let opens_element = before == Some('<');
        if name.is_empty() || !(opens_element || before.is_some_and(char::is_whitespace)) {
            return None;
        }
        if opens_element {
            let body = after.strip_prefix('>')?;
            let value = &body[..body.find('<').unwrap_or(body.len())];
            return Some((name, value.trim()));
        }
        let value = after.strip_prefix("=\"")?;
        Some((name, &value[..value.find('"')?]))
    })
}

/// When the sidecar was last written (`xmp:MetadataDate`, else
/// `xmp:ModifyDate`), as unix seconds.
pub fn metadata_date_unix(content: &str) -> Option<i64> {
    ["xmp:MetadataDate", "xmp:ModifyDate"]
        .iter()
        .find_map(|key| {
            let at = content
                .find(&format!("{key}=\""))
                .map(|at| at + key.len() + 2)
                .or_else(|| {
                    content
                        .find(&format!("<{key}>"))
                        .map(|at| at + key.len() + 2)
                })?;
            let value = &content[at..];
            let value = &value[..value.find(['"', '<'])?];
            chrono::DateTime::parse_from_rfc3339(value.trim())
                .ok()
                .map(|date| date.timestamp())
        })
}

/// A sidecar not on disk, or one silent on the develop (grading, keywords or
/// GPS alone), leaves the develop to the packet embedded in its photo when
/// that packet holds one, and is otherwise [`XmpLoadState::Absent`].
fn load_xmp_unless(path: &Path, yields: impl Fn(&str) -> bool) -> XmpLoadState {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return embedded_develop(path, &yields).unwrap_or(XmpLoadState::Absent);
        }
        Err(error) => return XmpLoadState::Invalid(XmpLoadError::Io(error)),
    };
    if is_empty_crs_develop(&content) && validate_xml(&content).is_ok() {
        return embedded_develop(path, &yields).unwrap_or(XmpLoadState::Absent);
    }
    if yields(&content) {
        return XmpLoadState::Absent;
    }

    if let Err(error) = validate_xml(&content) {
        return XmpLoadState::Invalid(XmpLoadError::Malformed(error));
    }

    match parse_xmp_content(&content) {
        Ok(adjustments) => XmpLoadState::Parsed(Box::new(adjustments)),
        Err(error) => XmpLoadState::Invalid(XmpLoadError::Malformed(error.to_string())),
    }
}

/// The develop embedded in a DNG, TIFF or JPEG packet when it carries an
/// unapplied develop for `photo` without AI-poison markers, with its metadata
/// timestamp if present. Returns `None` without opening camera RAWs.
pub fn load_embedded_training_develop(photo: &Path) -> Option<(DevelopSettings, Option<i64>)> {
    let packet =
        crate::embedded::embedded_packet(photo).filter(|packet| develop_to_apply(packet, photo))?;
    if crate::xmp_parser::detect_ai_training_poison_content(&packet).is_some() {
        return None;
    }
    validate_xml(&packet).ok()?;
    let adjustments = parse_xmp_content(&packet).ok()?;
    Some((adjustments, metadata_date_unix(&packet)))
}

/// The develop of the packet inside the photo the sidecar at `path` belongs
/// to, read as that sidecar would be; `None` when the packet holds none or
/// cannot be read.
fn embedded_develop(path: &Path, yields: impl Fn(&str) -> bool) -> Option<XmpLoadState> {
    let (_, packet) = crate::embedded::packet_for_sidecar(path)
        .filter(|(photo, packet)| develop_to_apply(packet, photo))?;
    if yields(&packet) {
        return Some(XmpLoadState::Absent);
    }
    validate_xml(&packet).ok()?;
    let adjustments = parse_xmp_content(&packet).ok()?;
    Some(XmpLoadState::Parsed(Box::new(adjustments)))
}

fn validate_xml(content: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(content);
    let mut depth = 0usize;
    let mut roots = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => {
                if depth == 0 {
                    roots += 1;
                }
                depth += 1;
            }
            Ok(Event::Empty(_)) => {
                if depth == 0 {
                    roots += 1;
                }
            }
            Ok(Event::End(_)) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| "closing tag without an opening tag".to_string())?;
            }
            Ok(Event::Text(text)) if depth == 0 && !text.iter().all(u8::is_ascii_whitespace) => {
                return Err("text outside the document root".to_string());
            }
            Ok(Event::CData(_)) if depth == 0 => {
                return Err("CDATA outside the document root".to_string());
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(error.to_string()),
            Ok(_) => {}
        }
    }

    if roots != 1 {
        return Err(format!("expected one document root, found {roots}"));
    }
    if depth != 0 {
        return Err("unclosed document root".to_string());
    }
    Ok(())
}
