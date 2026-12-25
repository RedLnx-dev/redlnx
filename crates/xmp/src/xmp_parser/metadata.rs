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

//! XMP metadata: rating, colour label and pick/flag status.

use super::doc::*;

#[derive(Debug, Clone, Default)]
pub struct XmpMetadata {
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub pick_status: Option<i8>,
}

/// Presence is separate from value: empty labels and rating zero are canonical.
#[derive(Debug, Clone)]
pub struct XmpImportGrading {
    pub metadata: XmpMetadata,
    pub rating_present: bool,
    pub label_present: bool,
    pub pick_present: bool,
    pub(crate) description: Option<(usize, String, bool)>,
}

/// Checked primary-resource grading, including namespace aliases and clears.
pub fn parse_import_grading(content: &str) -> std::result::Result<XmpImportGrading, String> {
    use quick_xml::{XmlVersion, events::Event, name::ResolveResult, reader::NsReader};
    use std::collections::{HashMap, hash_map::Entry};

    fn named(ns: &ResolveResult<'_>, name: &[u8], uri: &[u8], qualified: &[u8]) -> bool {
        match ns {
            ResolveResult::Bound(ns) => {
                ns.as_ref() == uri
                    && name.rsplit(|b| *b == b':').next() == qualified.rsplit(|b| *b == b':').next()
            }
            ResolveResult::Unknown(_) => name == qualified,
            _ => false,
        }
    }
    fn axis(ns: &ResolveResult<'_>, name: &[u8]) -> Option<String> {
        for (prefix, uri, names) in [
            (
                "xmp",
                b"http://ns.adobe.com/xap/1.0/".as_slice(),
                &["Rating", "Label", "Pick", "PickStatus"][..],
            ),
            (
                "crs",
                b"http://ns.adobe.com/camera-raw-settings/1.0/".as_slice(),
                &["Pick", "PickStatus"][..],
            ),
            (
                "lr",
                b"http://ns.adobe.com/lightroom/1.0/".as_slice(),
                &["Pick", "PickStatus"][..],
            ),
        ] {
            for local in names {
                let key = format!("{prefix}:{local}");
                if named(ns, name, uri, key.as_bytes()) {
                    return Some(key);
                }
            }
        }
        None
    }
    let subject = crate::xmp_writer::keywords::scan(content)?.subject;
    let mut reader = NsReader::from_str(content);
    let mut version = XmlVersion::Implicit1_0;
    let mut depth = 0usize;
    let mut rdf_depth = None;
    let mut primary_depth = None;
    let mut description = None;
    let mut values = HashMap::new();
    let mut capture: Option<(usize, String, String)> = None;
    const RDF: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                let empty = matches!(event, Event::Empty(_));
                let level = depth + 1;
                let (ns, _) = reader.resolver().resolve_element(start.name());
                if !empty
                    && rdf_depth.is_none()
                    && named(&ns, start.name().as_ref(), RDF, b"rdf:RDF")
                {
                    rdf_depth = Some(level);
                }
                if rdf_depth == Some(depth)
                    && named(&ns, start.name().as_ref(), RDF, b"rdf:Description")
                {
                    let attributes = start
                        .attributes()
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    let mut primary = true;
                    for attr in &attributes {
                        let (ns, _) = reader.resolver().resolve_attribute(attr.key);
                        if named(&ns, attr.key.as_ref(), RDF, b"rdf:nodeID")
                            || named(&ns, attr.key.as_ref(), RDF, b"rdf:ID")
                            || (named(&ns, attr.key.as_ref(), RDF, b"rdf:about")
                                && attr
                                    .decoded_and_normalized_value(version, reader.decoder())
                                    .map_err(|e| e.to_string())?
                                    .as_ref()
                                    != subject.as_str())
                        {
                            primary = false;
                        }
                    }
                    if primary {
                        description.get_or_insert((
                            crate::xmp_writer::keywords::byte_order_mark(content)
                                + reader.buffer_position() as usize,
                            String::from_utf8_lossy(start.name().as_ref()).into_owned(),
                            empty,
                        ));
                        primary_depth = (!empty).then_some(level);
                        for attr in attributes {
                            let (ns, _) = reader.resolver().resolve_attribute(attr.key);
                            if let Some(key) = axis(&ns, attr.key.as_ref()) {
                                let value = attr
                                    .decoded_and_normalized_value(version, reader.decoder())
                                    .map_err(|e| e.to_string())?
                                    .into_owned();
                                values.entry(key).or_insert(value);
                            }
                        }
                    }
                } else if primary_depth == Some(depth) {
                    if let Some(key) = axis(&ns, start.name().as_ref())
                        && let Entry::Vacant(entry) = values.entry(key.clone())
                    {
                        entry.insert(String::new());
                        if !empty {
                            capture = Some((level, key, String::new()));
                        }
                    }
                } else if capture.is_some() {
                    capture = None;
                }
                if !empty {
                    depth = level;
                }
            }
            Event::Text(text) => {
                if let Some((_, _, value)) = capture.as_mut() {
                    value.push_str(
                        &quick_xml::escape::unescape(&text.decode().map_err(|e| e.to_string())?)
                            .map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::CData(text) => {
                if let Some((_, _, value)) = capture.as_mut() {
                    value.push_str(&text.decode().map_err(|e| e.to_string())?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, _, value)) = capture.as_mut() {
                    let name = reference.decode().map_err(|e| e.to_string())?;
                    value.push_str(
                        &quick_xml::escape::unescape(&format!("&{name};"))
                            .map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::End(_) => {
                if capture
                    .as_ref()
                    .is_some_and(|(level, _, _)| *level == depth)
                {
                    let (_, key, value) = capture.take().unwrap();
                    values.insert(key, value.trim().to_string());
                }
                if primary_depth == Some(depth) {
                    primary_depth = None;
                }
                if rdf_depth == Some(depth) {
                    rdf_depth = None;
                }
                depth -= 1;
            }
            Event::Decl(declaration) => {
                version = declaration.xml_version().map_err(|e| e.to_string())?
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let rating_present = values.contains_key("xmp:Rating");
    let label_present = values.contains_key("xmp:Label");
    let pick_present = values
        .keys()
        .any(|key| key.ends_with(":Pick") || key.ends_with(":PickStatus"));
    let metadata = metadata_from_doc(&XmpDoc::from_attrs(values));
    Ok(XmpImportGrading {
        pick_present: pick_present || metadata.rating == Some(-1),
        metadata,
        rating_present,
        label_present,
        description,
    })
}

pub fn parse_xmp_metadata_content(content: &str) -> XmpMetadata {
    metadata_from_doc(&XmpDoc::parse(content))
}

pub(crate) fn metadata_from_doc(content: &XmpDoc<'_>) -> XmpMetadata {
    let rating = extract_int_value(content, "xmp:Rating").map(normalize_xmp_rating);
    let label = extract_string_value(content, "xmp:Label")
        .or_else(|| extract_xml_element(content, "xmp:Label"))
        .and_then(normalize_optional_metadata_text);
    let pick_status =
        parse_xmp_pick_status(content).or_else(|| if rating == Some(-1) { Some(-1) } else { None });

    XmpMetadata {
        rating,
        label,
        pick_status,
    }
}

pub(crate) fn normalize_xmp_rating(value: i32) -> i8 {
    value.clamp(-1, 5) as i8
}

pub(crate) fn normalize_optional_metadata_text(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(crate) fn parse_xmp_pick_status(content: &XmpDoc<'_>) -> Option<i8> {
    [
        "xmp:Pick",
        "xmp:PickStatus",
        "crs:Pick",
        "crs:PickStatus",
        "lr:Pick",
        "lr:PickStatus",
    ]
    .iter()
    .find_map(|key| {
        extract_string_value(content, key)
            .or_else(|| extract_xml_element(content, key))
            .and_then(|value| normalize_pick_status_text(&value))
    })
}

pub(crate) fn normalize_pick_status_text(value: &str) -> Option<i8> {
    let normalized = value.trim().to_lowercase();
    match normalized.as_str() {
        "1" | "+1" | "true" | "pick" | "picked" | "flag" | "flagged" => Some(1),
        "-1" | "reject" | "rejected" => Some(-1),
        "0" | "false" | "none" | "unset" | "unflagged" | "unpicked" => Some(0),
        _ => None,
    }
}
