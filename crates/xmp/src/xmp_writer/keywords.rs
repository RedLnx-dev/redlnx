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

use super::{XmpWriter, embedded_seed, read_sidecar};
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
    pub(super) description: Option<PrimaryDescription>,
    /// The `rdf:about` of the primary description.
    pub(crate) subject: String,
}

/// The primary description's opening tag: its start and end, its name, and
/// whether it is an empty element.
pub(super) type PrimaryDescription = (usize, usize, String, bool);

/// One property of the primary description a scan was asked for.
pub(super) struct FoundProperty {
    /// The name the scan was asked for it under.
    pub name: &'static str,
    pub span: Range<usize>,
    /// The items of its array, or the value it has as an attribute.
    pub items: Vec<String>,
    /// The `xml:lang` of each item; empty for one that has none.
    pub languages: Vec<String>,
    /// Its text when it is a simple value.
    pub plain: String,
    pub fields: Vec<(String, String, Range<usize>)>,
    pub structure: Option<PrimaryDescription>,
    pub compact: bool,
    pub item_spans: Vec<Range<usize>>,
}

pub(super) struct PropertyScan {
    pub found: Vec<FoundProperty>,
    pub description: Option<PrimaryDescription>,
    /// The `rdf:about` of the primary description.
    pub subject: String,
}

/// The length of the byte order mark `content` opens with. The XML reader skips
/// the mark and leaves it out of its positions.
pub(crate) fn byte_order_mark(content: &str) -> usize {
    if content.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    }
}

pub(crate) fn scan(content: &str) -> std::result::Result<KeywordPacket, String> {
    let scan = scan_properties(content, &|ns, name| {
        if matches(ns, name, LR, b"lr:hierarchicalSubject") {
            Some("lr:hierarchicalSubject")
        } else {
            matches(ns, name, DC, b"dc:subject").then_some("dc:subject")
        }
    })?;
    let values = |name: &'static str| {
        scan.found
            .iter()
            .filter(move |property| property.name == name)
            .flat_map(|property| &property.items)
    };
    let mut paths = Vec::new();
    for value in values("lr:hierarchicalSubject") {
        let path = crate::xmp_parser::keywords::split_hierarchy(value);
        if !path.is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    for value in values("dc:subject") {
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
        properties: scan.found.into_iter().map(|found| found.span).collect(),
        description: scan.description,
        subject: scan.subject,
    })
}

pub(crate) fn scan_gps(content: &str) -> std::result::Result<KeywordPacket, String> {
    let scan = scan_properties(content, &|ns, name| {
        (matches!(ns, ResolveResult::Bound(ns) if ns.as_ref() == b"http://ns.adobe.com/exif/1.0/")
            && name
                .rsplit(|b| *b == b':')
                .next()
                .is_some_and(|local| local.starts_with(b"GPS")))
        .then_some("exif:GPS")
    })?;
    Ok(KeywordPacket {
        keywords: XmpKeywords::default(),
        properties: scan.found.into_iter().map(|found| found.span).collect(),
        description: scan.description,
        subject: scan.subject,
    })
}

/// Where the text at `depth` goes: the array item, the structure field or the
/// simple property that is open there.
fn open_text<'a>(
    item: &'a mut Option<(usize, String)>,
    field: &'a mut Option<(usize, String, String)>,
    property: &'a mut Option<(usize, FoundProperty)>,
    depth: usize,
) -> Option<&'a mut String> {
    if let Some((_, value)) = item {
        return Some(value);
    }
    if let Some((_, _, value)) = field {
        return Some(value);
    }
    match property {
        Some((level, found)) if *level == depth => Some(&mut found.plain),
        _ => None,
    }
}

fn attribute_span(
    content: &str,
    attr: &quick_xml::events::attributes::Attribute<'_>,
    tag: Range<usize>,
) -> std::result::Result<Range<usize>, String> {
    // The slice reader borrows the key and the unescaped source bytes.
    let offset = |bytes: &[u8]| {
        (bytes.as_ptr() as usize)
            .checked_sub(content.as_ptr() as usize)
            .ok_or("unborrowed XMP attribute")
    };
    let start = offset(attr.key.as_ref())?;
    let end = offset(&attr.value)? + attr.value.len() + 1;
    if start < tag.start || end > tag.end {
        return Err("invalid XMP attribute span".into());
    }
    Ok(start..end)
}

fn local_name(name: &[u8]) -> String {
    let local = name.rsplit(|b| *b == b':').next().unwrap_or(name);
    String::from_utf8_lossy(local).into_owned()
}

/// The properties of the primary description `name_of` names, wherever the
/// packet spells them: as elements or as attributes. A packet whose every
/// description is named (`rdf:about="uuid:…"`) speaks of the first one's subject.
pub(super) fn scan_properties(
    content: &str,
    name_of: &dyn Fn(&ResolveResult<'_>, &[u8]) -> Option<&'static str>,
) -> std::result::Result<PropertyScan, String> {
    match scan_subject(content, name_of, "")? {
        (scan, Some(named)) if scan.description.is_none() => {
            Ok(scan_subject(content, name_of, &named)?.0)
        }
        (scan, _) => Ok(scan),
    }
}

/// [`scan_properties`] of the descriptions of `subject`, and the first other
/// subject the packet names.
fn scan_subject(
    content: &str,
    name_of: &dyn Fn(&ResolveResult<'_>, &[u8]) -> Option<&'static str>,
    subject: &str,
) -> std::result::Result<(PropertyScan, Option<String>), String> {
    let mark = byte_order_mark(content);
    let mut named: Option<String> = None;
    let mut reader = NsReader::from_str(content);
    let mut version = XmlVersion::Implicit1_0;
    let mut depth = 0;
    let mut roots = 0;
    let mut rdf_depth = None;
    let mut description_depth = None;
    let mut description = None;
    let mut property: Option<(usize, FoundProperty)> = None;
    let mut item: Option<(usize, String)> = None;
    let mut language = String::new();
    let mut field: Option<(usize, String, String)> = None;
    let mut field_start = 0;
    let mut item_start = 0;
    let mut found = Vec::new();
    loop {
        let before = mark + reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|e| e.to_string())?;
        let after = mark + reader.buffer_position() as usize;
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
                if !empty && matches(&ns, name, RDF, b"rdf:RDF") && rdf_depth.is_none() {
                    rdf_depth = Some(level);
                }
                if rdf_depth == Some(depth) && matches(&ns, name, RDF, b"rdf:Description") {
                    // XMP's primary resource is the description with empty (or
                    // omitted) rdf:about. Resources of another name and
                    // blank-node ones belong to other subjects and are never
                    // changed by this editor.
                    let mut blank = false;
                    let mut about = String::new();
                    let mut attributes = Vec::new();
                    let attrs = start
                        .attributes()
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    for attr in &attrs {
                        let (attr_ns, _) = reader.resolver().resolve_attribute(attr.key);
                        if matches(&attr_ns, attr.key.as_ref(), RDF, b"rdf:nodeID")
                            || matches(&attr_ns, attr.key.as_ref(), RDF, b"rdf:ID")
                        {
                            blank = true;
                        }
                        if matches(&attr_ns, attr.key.as_ref(), RDF, b"rdf:about") {
                            about = attr
                                .decoded_and_normalized_value(version, reader.decoder())
                                .map_err(|e| e.to_string())?
                                .into_owned();
                        }
                    }
                    let primary = !blank && about == subject;
                    if !blank && !primary && named.is_none() {
                        named = Some(about);
                    }
                    for attr in attrs.iter().filter(|_| primary) {
                        let (attr_ns, _) = reader.resolver().resolve_attribute(attr.key);
                        if let Some(asked) = name_of(&attr_ns, attr.key.as_ref()) {
                            let value = attr
                                .decoded_and_normalized_value(version, reader.decoder())
                                .map_err(|e| e.to_string())?;
                            let span = attribute_span(content, attr, before..after)?;
                            attributes.push(FoundProperty {
                                name: asked,
                                span,
                                items: vec![value.into_owned()],
                                languages: vec![String::new()],
                                plain: String::new(),
                                fields: Vec::new(),
                                structure: None,
                                compact: false,
                                item_spans: Vec::new(),
                            });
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
                        found.append(&mut attributes);
                    }
                }
                let opens = description_depth == Some(depth) && property.is_none();
                let asked = opens.then(|| name_of(&ns, name)).flatten();
                if let Some(asked) = asked {
                    property = Some((
                        level,
                        FoundProperty {
                            name: asked,
                            span: before..after,
                            items: Vec::new(),
                            languages: Vec::new(),
                            plain: String::new(),
                            fields: Vec::new(),
                            structure: None,
                            compact: false,
                            item_spans: Vec::new(),
                        },
                    ));
                }
                if let Some((_, open)) = property.as_mut() {
                    let nested = asked.is_none();
                    if open.name == super::iptc::CONTACT {
                        let core = super::iptc::CORE.as_bytes();
                        if !nested || matches(&ns, name, RDF, b"rdf:Description") {
                            open.structure = Some((
                                before,
                                after,
                                String::from_utf8_lossy(name).into_owned(),
                                empty,
                            ));
                            open.compact = !nested && empty;
                            for attr in start.attributes() {
                                let attr = attr.map_err(|e| e.to_string())?;
                                let (uri, _) = reader.resolver().resolve_attribute(attr.key);
                                if matches(&uri, attr.key.as_ref(), RDF, b"rdf:parseType") {
                                    open.compact = false;
                                }
                                if matches!(uri, ResolveResult::Bound(ns) if ns.as_ref() == core) {
                                    open.compact |= !nested;
                                    let value = attr
                                        .decoded_and_normalized_value(version, reader.decoder())
                                        .map_err(|e| e.to_string())?;
                                    open.fields.push((
                                        local_name(attr.key.as_ref()),
                                        value.into_owned(),
                                        attribute_span(content, &attr, before..after)?,
                                    ));
                                }
                            }
                        } else if field.is_none()
                            && matches!(&ns, ResolveResult::Bound(ns) if ns.as_ref() == core)
                        {
                            if empty {
                                open.fields
                                    .push((local_name(name), String::new(), before..after));
                            } else {
                                field_start = before;
                                field = Some((level, local_name(name), String::new()));
                            }
                        }
                    } else if matches(&ns, name, RDF, b"rdf:li") && item.is_none() {
                        language.clear();
                        for attr in start.attributes() {
                            let attr = attr.map_err(|e| e.to_string())?;
                            if attr.key.as_ref() == b"xml:lang" {
                                language = attr
                                    .decoded_and_normalized_value(version, reader.decoder())
                                    .map_err(|e| e.to_string())?
                                    .into_owned();
                            }
                        }
                        if empty {
                            open.items.push(String::new());
                            open.languages.push(std::mem::take(&mut language));
                            open.item_spans.push(before..after);
                        } else {
                            item_start = before;
                            item = Some((level, String::new()));
                        }
                    }
                }
                if empty {
                    if asked.is_some()
                        && let Some((_, closed)) = property.take()
                    {
                        found.push(closed);
                    }
                } else {
                    depth = level;
                }
            }
            Event::Text(text) => {
                if depth == 0 && !text.decode().map_err(|e| e.to_string())?.trim().is_empty() {
                    return Err("text outside XMP root".into());
                }
                if let Some(value) = open_text(&mut item, &mut field, &mut property, depth) {
                    let decoded = text.decode().map_err(|e| e.to_string())?;
                    value.push_str(
                        &quick_xml::escape::unescape(&decoded).map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::CData(text) => {
                if let Some(value) = open_text(&mut item, &mut field, &mut property, depth) {
                    value.push_str(&text.decode().map_err(|e| e.to_string())?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(value) = open_text(&mut item, &mut field, &mut property, depth) {
                    let reference = reference.decode().map_err(|e| e.to_string())?;
                    value.push_str(
                        &quick_xml::escape::unescape(&format!("&{reference};"))
                            .map_err(|e| e.to_string())?,
                    );
                }
            }
            Event::End(_) => {
                if item.as_ref().is_some_and(|(level, _)| *level == depth)
                    && let (Some((_, value)), Some((_, open))) = (item.take(), property.as_mut())
                {
                    open.items.push(value);
                    open.item_spans.push(item_start..after);
                    open.languages.push(std::mem::take(&mut language));
                }
                if field.as_ref().is_some_and(|(level, _, _)| *level == depth)
                    && let (Some((_, name, value)), Some((_, open))) =
                        (field.take(), property.as_mut())
                {
                    open.fields.push((name, value, field_start..after));
                }
                if property.as_ref().is_some_and(|(level, _)| *level == depth)
                    && let Some((_, mut closed)) = property.take()
                {
                    closed.span.end = after;
                    found.push(closed);
                }
                if rdf_depth == Some(depth) {
                    rdf_depth = None;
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
    let scan = PropertyScan {
        found,
        description,
        subject: subject.to_string(),
    };
    Ok((scan, named))
}

/// `content` with the requested edits and `blocks` first in its
/// primary description; every other byte stays.
pub(super) fn splice(
    content: &str,
    description: Option<PrimaryDescription>,
    mut edits: Vec<(Range<usize>, String)>,
    blocks: &str,
) -> std::result::Result<String, String> {
    let (_, end, name, empty) = description.ok_or("XMP has no primary RDF description")?;
    if empty && !blocks.is_empty() {
        if content.get(end - 2..end) != Some("/>") {
            return Err("invalid empty description".into());
        }
        edits.push((end - 2..end, format!(">{blocks}</{name}>")));
    } else if !blocks.is_empty() {
        edits.push((end..end, blocks.to_string()));
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut out = content.to_string();
    let mut limit = content.len();
    for (range, replacement) in edits {
        if range.end > limit || content.get(range.clone()).is_none() {
            return Err("overlapping or invalid XMP properties".into());
        }
        limit = range.start;
        out.replace_range(range, &replacement);
    }
    Ok(out)
}

fn replace(content: &str, keywords: &XmpKeywords) -> std::result::Result<String, String> {
    let packet = scan(content)?;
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
    let edits = packet
        .properties
        .into_iter()
        .map(|span| (span, String::new()))
        .collect();
    let out = splice(content, packet.description, edits, &blocks)?;
    scan(&out)?;
    Ok(out)
}

/// Every character an XML 1.0 document can hold.
pub(super) fn is_xml_text(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
    })
}

/// Rewrites the locked sidecar, read as `original`, with `edit`. A first
/// sidecar starts from the packet embedded in its photo.
pub(super) fn edit_locked(
    guard: &redlnx_common::canonical_io::CanonicalWriteGuard,
    original: Option<String>,
    seed: Option<String>,
    edit: impl FnOnce(&str) -> std::result::Result<String, String>,
) -> Result<()> {
    let content = original
        .as_deref()
        .or(seed.as_deref())
        .unwrap_or(EMPTY_METADATA_PACKET);
    let updated = edit(content).map_err(PhotoStyleError::XmpParse)?;
    if guard.path().is_symlink() {
        return Err(PhotoStyleError::Validation(
            "cannot replace an XMP symlink".into(),
        ));
    }
    // External editors do not share the process-local canonical lock.
    if read_sidecar(guard.path())? != original {
        return Err(PhotoStyleError::Validation("stale XMP sidecar".into()));
    }
    redlnx_common::canonical_io::atomic_write_canonical(guard.path(), updated.as_bytes())
        .map_err(PhotoStyleError::Io)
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
        let original = read_sidecar(guard.path())?;
        if original.as_deref() != expected_content {
            return Err(PhotoStyleError::Validation("stale keyword sidecar".into()));
        }
        let keywords = keywords.normalized();
        if !keywords
            .paths
            .iter()
            .flatten()
            .all(|segment| is_xml_text(segment))
        {
            return Err(PhotoStyleError::XmpParse(
                "keyword contains an invalid XML character".into(),
            ));
        }
        let seed = original
            .is_none()
            .then(|| embedded_seed(guard.path()))
            .flatten();
        edit_locked(guard, original, seed, |content| replace(content, &keywords))
    }
}
