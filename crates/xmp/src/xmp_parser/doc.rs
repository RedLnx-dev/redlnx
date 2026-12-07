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

//! Tokenized XMP document view.
//!
//! One quick-xml pass over the sidecar builds two scoped maps:
//! - `attrs`: attributes of every `rdf:Description` element (any depth),
//!   first occurrence in document order wins;
//! - `elements`: text-only direct children of an `rdf:Description`
//!   (e.g. `<tiff:Make>FUJIFILM</tiff:Make>`), first occurrence wins.
//!
//! The whole-document `extract_*` lookups here serve top-level parsing:
//! values inside mask `rdf:li` blocks never enter the maps, so they cannot
//! leak into global fields. The `&str` scanners in `extract.rs` serve
//! block-scoped use (mask `rdf:li` slices, preset name lookup).
//!
//! Values are stored raw (still XML-escaped); callers decode with
//! `unescape_xml_attr`.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use redlnx_common::utils::parse_bool_str;

use super::extract::{extract_curve_block, parse_rational_or_float};
pub(crate) use super::extract::{parse_curve_string, unescape_xml_attr};

pub(crate) struct XmpDoc<'a> {
    /// Full raw document, for the block-scoped scanners (masks, curve
    /// blocks, `rdf:Seq` sequences) that anchor to a specific tag.
    pub(crate) raw: &'a str,
    attrs: HashMap<String, String>,
    elements: HashMap<String, String>,
}

/// An open element while tokenizing: its qualified name plus the text
/// accumulated so far when it is still a "simple" (text-only) child of an
/// `rdf:Description`. A nested child element cancels the capture.
struct Frame {
    name: String,
    capture: Option<String>,
}

fn collect_description_attrs(e: &BytesStart<'_>, attrs: &mut HashMap<String, String>) {
    for attr in e.attributes().with_checks(false).flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = String::from_utf8_lossy(&attr.value).into_owned();
        attrs.entry(key).or_insert(value);
    }
}

impl<'a> XmpDoc<'a> {
    /// Tokenize `raw` in a single pass. Lenient: a malformed tail stops the
    /// scan but keeps everything mapped up to that point.
    pub(crate) fn parse(raw: &'a str) -> Self {
        let mut attrs = HashMap::new();
        let mut elements = HashMap::new();
        let mut reader = Reader::from_str(raw);
        reader.config_mut().check_end_names = false;
        let mut stack: Vec<Frame> = Vec::new();

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                    let parent_is_desc = stack
                        .last()
                        .is_some_and(|frame| frame.name == "rdf:Description");
                    if let Some(parent) = stack.last_mut() {
                        parent.capture = None;
                    }
                    let is_desc = name == "rdf:Description";
                    // Attributes are Description-scoped: the Description's own
                    // attrs plus those of its direct property-element children
                    // (e.g. `<crs:LensBlur crs:BlurAmount="80"/>`). Anything
                    // deeper — mask `rdf:li` content in particular — stays out.
                    if is_desc || parent_is_desc {
                        collect_description_attrs(&e, &mut attrs);
                    }
                    let capture = (parent_is_desc && !is_desc).then(String::new);
                    stack.push(Frame { name, capture });
                }
                Ok(Event::Empty(e)) => {
                    let parent_is_desc = stack
                        .last()
                        .is_some_and(|frame| frame.name == "rdf:Description");
                    if e.name().as_ref() == b"rdf:Description" || parent_is_desc {
                        collect_description_attrs(&e, &mut attrs);
                    }
                    // An empty child still cancels the parent's simple-text
                    // capture (`<tag/>` is not a text value).
                    if let Some(parent) = stack.last_mut() {
                        parent.capture = None;
                    }
                }
                Ok(Event::Text(t)) => {
                    if let Some(frame) = stack.last_mut()
                        && let Some(capture) = frame.capture.as_mut()
                    {
                        capture.push_str(&String::from_utf8_lossy(&t));
                    }
                }
                Ok(Event::CData(t)) => {
                    if let Some(frame) = stack.last_mut()
                        && let Some(capture) = frame.capture.as_mut()
                    {
                        capture.push_str(&String::from_utf8_lossy(&t));
                    }
                }
                Ok(Event::End(_)) => {
                    if let Some(frame) = stack.pop()
                        && let Some(text) = frame.capture
                    {
                        elements.entry(frame.name).or_insert(text);
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                Ok(_) => {}
            }
        }

        XmpDoc {
            raw,
            attrs,
            elements,
        }
    }

    /// Build a doc directly from an attribute map (non-XML sources: lrcat
    /// Lua blobs, `.lrtemplate` presets). No raw document: the block-anchored
    /// scanners (masks, curve blocks, sequences) see nothing.
    pub(crate) fn from_attrs(attrs: HashMap<String, String>) -> XmpDoc<'static> {
        XmpDoc {
            raw: "",
            attrs,
            elements: HashMap::new(),
        }
    }

    pub(crate) fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    pub(crate) fn elem(&self, tag: &str) -> Option<&str> {
        self.elements.get(tag).map(String::as_str)
    }
}

// ---- whole-document lookups: the names and semantics of the `extract.rs`
// ---- scanners, as map lookups on the tokenized doc.

/// A field in BOTH serialization forms: the compact attribute (`key="v"`,
/// the usual sidecar form) and the element form
/// (`<key>v</key>`) of non-compact RDF, which exported files embed
/// and a conformant XMP processor may re-serialize to — including inside an
/// `rdf:Description` separate from the principal one (all Descriptions feed
/// the maps). The attribute wins.
pub(crate) fn extract_string_value(doc: &XmpDoc, key: &str) -> Option<String> {
    doc.attr(key)
        .map(str::to_string)
        .or_else(|| doc.elem(key).map(|v| v.trim().to_string()))
}

pub(crate) fn extract_float_value(doc: &XmpDoc, key: &str) -> Option<f32> {
    extract_string_value(doc, key)?.parse().ok()
}

pub(crate) fn extract_int_value(doc: &XmpDoc, key: &str) -> Option<i32> {
    extract_float_value(doc, key).map(|f| f as i32)
}

pub(crate) fn extract_bool_value(doc: &XmpDoc, key: &str) -> Option<bool> {
    parse_bool_str(&extract_string_value(doc, key)?)
}

/// Element form only: `<tiff:Make>FUJIFILM</tiff:Make>` → "FUJIFILM" (raw,
/// untrimmed, still escaped).
pub(crate) fn extract_xml_element(doc: &XmpDoc, tag: &str) -> Option<String> {
    doc.elem(tag).map(str::to_string)
}

pub(crate) fn parse_rational_or_float_value(doc: &XmpDoc, key: &str) -> Option<f32> {
    parse_rational_or_float(&extract_string_value(doc, key)?)
}

pub(crate) fn parse_rational_or_float_element(doc: &XmpDoc, tag: &str) -> Option<f32> {
    parse_rational_or_float(doc.elem(tag)?)
}

/// Tone curve for `tag`: attribute form first, then the `rdf:Seq` block form
/// (block-anchored scan on the raw document — curve tags never occur inside
/// mask blocks).
pub(crate) fn extract_tone_curve_for_tag(doc: &XmpDoc, tag: &str) -> Option<Vec<(f32, f32)>> {
    if let Some(curve_str) = doc.attr(&format!("crs:{tag}")) {
        return parse_curve_string(curve_str);
    }
    extract_curve_block(doc.raw, tag)
}

pub(crate) fn extract_xml_sequence_first_value(doc: &XmpDoc, tag: &str) -> Option<String> {
    super::extract::extract_xml_sequence_first_value(doc.raw, tag)
}

pub(crate) fn extract_xml_sequence_values(doc: &XmpDoc, tag: &str) -> Vec<String> {
    super::extract::extract_xml_sequence_values(doc.raw, tag)
}
