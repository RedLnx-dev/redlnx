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

//! Keyword-only edits keep every byte outside the managed RDF properties.

use std::ops::Range;

use quick_xml::{XmlVersion, events::Event, name::ResolveResult, reader::NsReader};
use redlnx_common::{PhotoStyleError, Result};

use super::{XmpWriter, embedded_seed, read_existing_xmp};
use crate::xmp_parser::XmpKeywords;

const RDF: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &[u8] = b"http://purl.org/dc/elements/1.1/";
const LR: &[u8] = b"http://ns.adobe.com/lightroom/1.0/";
pub(super) const EMPTY_METADATA_PACKET: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\"/></rdf:RDF></x:xmpmeta>";

fn matches(ns: &ResolveResult<'_>, name: &[u8], uri: &[u8], qualified: &[u8]) -> bool {
    match ns {
        ResolveResult::Bound(ns) => {
            ns.as_ref() == uri
                && name.rsplit(|b| *b == b':').next() == qualified.rsplit(|b| *b == b':').next()
        }
        // Historical packets without declarations are still readable.
        ResolveResult::Unknown(_) => name == qualified,
        _ => false,
    }
}

pub(crate) struct KeywordPacket {
    pub keywords: XmpKeywords,
    pub(crate) properties: Vec<Range<usize>>,
    pub(super) description: Option<(usize, usize, String, bool)>,
}

pub(crate) fn scan(content: &str) -> std::result::Result<KeywordPacket, String> {
    scan_metadata(content, false)
}

pub(crate) fn scan_gps(content: &str) -> std::result::Result<KeywordPacket, String> {
    scan_metadata(content, true)
}

fn scan_metadata(content: &str, gps: bool) -> std::result::Result<KeywordPacket, String> {
    let managed = |ns: &ResolveResult<'_>, name: &[u8]| {
        if gps {
            matches!(ns, ResolveResult::Bound(ns) if ns.as_ref() == b"http://ns.adobe.com/exif/1.0/")
                && name
                    .rsplit(|b| *b == b':')
                    .next()
                    .is_some_and(|local| local.starts_with(b"GPS"))
        } else {
            matches(ns, name, LR, b"lr:hierarchicalSubject") || matches(ns, name, DC, b"dc:subject")
        }
    };
    let mut reader = NsReader::from_str(content);
    let mut version = XmlVersion::Implicit1_0;
    let mut depth = 0;
    let mut roots = 0;
    let mut rdf_depth = None;
    let mut description_depth = None;
    let mut description = None;
    let mut property: Option<(usize, usize, bool)> = None;
    let mut item: Option<(usize, String)> = None;
    let mut properties = Vec::new();
    let mut hierarchical = Vec::new();
    let mut flat = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|e| e.to_string())?;
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                let (ns, _) = reader.resolver().resolve_element(start.name());
                let empty = matches!(event, Event::Empty(_));
                let name = start.name();
                let name = name.as_ref();
                let level = depth + 1;
                if depth == 0 {
                    roots += 1;
                }
                if matches(&ns, name, RDF, b"rdf:RDF") && rdf_depth.is_none() {
                    rdf_depth = Some(level);
                }
                if rdf_depth == Some(depth) && matches(&ns, name, RDF, b"rdf:Description") {
                    // XMP's primary resource is the description with empty (or
                    // omitted) rdf:about. Named and blank-node resources belong
                    // to other subjects and are never changed by this editor.
                    let mut primary = true;
                    let mut attributes = Vec::new();
                    let attrs = start
                        .attributes()
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    for attr in &attrs {
                        let (attr_ns, _) = reader.resolver().resolve_attribute(attr.key);
                        if matches(&attr_ns, attr.key.as_ref(), RDF, b"rdf:nodeID") {
                            primary = false;
                        }
                        if matches(&attr_ns, attr.key.as_ref(), RDF, b"rdf:about")
                            && !attr
                                .decoded_and_normalized_value(version, reader.decoder())
                                .map_err(|e| e.to_string())?
                                .is_empty()
                        {
                            primary = false;
                        }
                    }
                    for attr in attrs.iter().filter(|_| primary) {
                        let (attr_ns, _) = reader.resolver().resolve_attribute(attr.key);
                        let hierarchy =
                            matches(&attr_ns, attr.key.as_ref(), LR, b"lr:hierarchicalSubject");
                        if managed(&attr_ns, attr.key.as_ref()) {
                            let value = attr
                                .decoded_and_normalized_value(version, reader.decoder())
                                .map_err(|e| e.to_string())?;
                            // Slice-reader attributes borrow the original UTF-8
                            // packet. Keep bounded offsets so all other opening
                            // tag bytes, including quoting and spacing, survive.
                            let key_start = (attr.key.as_ref().as_ptr() as usize)
                                .checked_sub(content.as_ptr() as usize)
                                .ok_or("unborrowed XMP attribute")?;
                            let value_end = (attr.value.as_ptr() as usize)
                                .checked_sub(content.as_ptr() as usize)
                                .ok_or("unborrowed XMP attribute")?
                                + attr.value.len()
                                + 1;
                            if key_start < before || value_end > after {
                                return Err("invalid XMP attribute span".into());
                            }
                            attributes.push((key_start..value_end, hierarchy, value.into_owned()));
                        }
                    }
                    if primary {
                        if description.is_none() {
                            description = Some((
                                before,
                                after,
                                String::from_utf8_lossy(name).into_owned(),
                                empty,
                            ));
                        }
                        if !empty {
                            description_depth = Some(level);
                        }
                        for (range, hierarchy, value) in attributes {
                            properties.push(range);
                            if hierarchy {
                                hierarchical.push(value);
                            } else {
                                flat.push(value);
                            }
                        }
                    }
                }
                if description_depth == Some(depth) && property.is_none() {
                    let hierarchy = matches(&ns, name, LR, b"lr:hierarchicalSubject");
                    if managed(&ns, name) {
                        if empty {
                            properties.push(before..after);
                        } else {
                            property = Some((level, before, hierarchy));
                        }
                    }
                }
                if property.is_some() && matches(&ns, name, RDF, b"rdf:li") && !empty {
                    item = Some((level, String::new()));
                }
                if !empty {
                    depth = level;
                }
            }
            Event::Text(text) => {
                if depth == 0 && !text.decode().map_err(|e| e.to_string())?.trim().is_empty() {
                    return Err("text outside XMP root".into());
                }
                if let Some((_, value)) = item.as_mut() {
                    let decoded = text.decode().map_err(|e| e.to_string())?;
                    value.push_str(
                        &quick_xml::escape::unescape(&decoded).map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::CData(text) => {
                if let Some((_, value)) = item.as_mut() {
                    value.push_str(&text.decode().map_err(|e| e.to_string())?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, value)) = item.as_mut() {
                    let reference = reference.decode().map_err(|e| e.to_string())?;
                    value.push_str(
                        &quick_xml::escape::unescape(&format!("&{reference};"))
                            .map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::End(_) => {
                if item.as_ref().is_some_and(|(level, _)| *level == depth) {
                    let (_, value) = item.take().unwrap();
                    if property.is_some_and(|(_, _, hierarchical)| hierarchical) {
                        hierarchical.push(value);
                    } else {
                        flat.push(value);
                    }
                }
                if property.is_some_and(|(level, _, _)| level == depth) {
                    let (_, start, _) = property.take().unwrap();
                    properties.push(start..after);
                }
                if description_depth == Some(depth) {
                    description_depth = None;
                }
                depth = depth.checked_sub(1).ok_or("unexpected closing tag")?;
            }
            Event::Decl(declaration) => {
                version = declaration.xml_version().map_err(|e| e.to_string())?
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 {
        return Err("unclosed XMP element".into());
    }
    if roots != 1 {
        return Err("XMP requires one document root".into());
    }
    let mut paths = Vec::new();
    for value in hierarchical {
        let path = crate::xmp_parser::keywords::split_hierarchy(&value);
        if !path.is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    for value in flat {
        let value = value.trim();
        if !value.is_empty()
            && !paths
                .iter()
                .any(|path| path.last().is_some_and(|leaf| leaf == value))
        {
            paths.push(vec![value.to_string()]);
        }
    }
    Ok(KeywordPacket {
        keywords: XmpKeywords { paths },
        properties,
        description,
    })
}

fn replace(content: &str, keywords: &XmpKeywords) -> std::result::Result<String, String> {
    let packet = scan(content)?;
    let (_, end, name, empty) = packet
        .description
        .ok_or("XMP has no primary RDF description")?;
    let mut blocks = String::new();
    for (prefix, local, uri, values) in [
        (
            "dc",
            "subject",
            DC,
            keywords
                .leaves()
                .map(str::to_string)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
        ),
        (
            "lr",
            "hierarchicalSubject",
            LR,
            keywords.paths.iter().map(|path| path.join("|")).collect(),
        ),
    ] {
        blocks.push_str(&format!(
            "<{prefix}:{local} xmlns:{prefix}=\"{}\"><rdf:Bag xmlns:rdf=\"{}\">",
            String::from_utf8_lossy(uri),
            String::from_utf8_lossy(RDF)
        ));
        for value in values {
            blocks.push_str(&format!(
                "<rdf:li>{}</rdf:li>",
                quick_xml::escape::escape(&value)
            ));
        }
        blocks.push_str(&format!("</rdf:Bag></{prefix}:{local}>"));
    }
    let mut edits: Vec<(Range<usize>, String)> = packet
        .properties
        .into_iter()
        .map(|range| (range, String::new()))
        .collect();
    if empty {
        if &content[end - 2..end] != "/>" {
            return Err("invalid empty description".into());
        }
        edits.push((end - 2..end, format!(">{blocks}</{name}>")));
    } else {
        edits.push((end..end, blocks));
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut out = content.to_string();
    for (range, replacement) in edits {
        out.replace_range(range, &replacement);
    }
    scan(&out)?;
    Ok(out)
}

impl XmpWriter {
    /// Caller holds the canonical lock through revision checks and index repair.
    /// No develop fields or unknown XML are rewritten by a keyword-only edit.
    pub fn write_keywords_locked(
        &self,
        guard: &redlnx_common::canonical_io::CanonicalWriteGuard,
        keywords: &XmpKeywords,
        expected_content: Option<&str>,
    ) -> Result<()> {
        let original = read_existing_xmp(guard.path())?;
        if original.as_deref() != expected_content {
            return Err(PhotoStyleError::Validation("stale keyword sidecar".into()));
        }
        let seed = original
            .is_none()
            .then(|| embedded_seed(guard.path()))
            .flatten();
        let content = original
            .as_deref()
            .or(seed.as_deref())
            .unwrap_or(EMPTY_METADATA_PACKET);
        let keywords = keywords.normalized();
        if keywords.paths.iter().flatten().flat_map(|segment| segment.chars()).any(|c| !matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')) {
            return Err(PhotoStyleError::XmpParse("keyword contains an invalid XML character".into()));
        }
        let updated = replace(content, &keywords).map_err(PhotoStyleError::XmpParse)?;
        // External editors do not share the process-local canonical lock.
        if read_existing_xmp(guard.path())? != original {
            return Err(PhotoStyleError::Validation("stale keyword sidecar".into()));
        }
        redlnx_common::canonical_io::atomic_write_canonical(guard.path(), updated.as_bytes())
            .map_err(PhotoStyleError::Io)
    }
}
