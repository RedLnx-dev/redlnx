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

//! Location properties of an XMP packet: the `exif:GPS*` coordinates.
//!
//! Exports embed the photo's sidecar packet verbatim. When the user has not
//! opted into location in exports, those properties are removed from the
//! embedded copy; author and rights stay. Matching is by namespace URI, not by
//! prefix, so a packet that binds the schema to an unusual prefix is still
//! cleaned. The same pass drops the `crs:` develop of a packet that is not
//! the photo's own.

use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{LocalName, ResolveResult};
use quick_xml::reader::NsReader;
use quick_xml::writer::Writer;

const NS_EXIF: &[u8] = b"http://ns.adobe.com/exif/1.0/";
const NS_CRS: &[u8] = b"http://ns.adobe.com/camera-raw-settings/1.0/";

fn is_location(namespace: &ResolveResult<'_>, local: LocalName<'_>) -> bool {
    matches!(namespace, ResolveResult::Bound(namespace) if namespace.as_ref() == NS_EXIF)
        && local.as_ref().starts_with(b"GPS")
}

fn is_develop(namespace: &ResolveResult<'_>, _: LocalName<'_>) -> bool {
    matches!(namespace, ResolveResult::Bound(namespace) if namespace.as_ref() == NS_CRS)
}

/// Copy `packet` without its GPS properties, whether they are written as
/// attributes of `rdf:Description` or as child elements.
/// A packet that does not parse is an error: callers must not embed it.
pub fn strip_location_properties(packet: &[u8]) -> Result<Vec<u8>, String> {
    strip_properties(packet, is_location)
}

/// Copy `packet` without its `crs:` develop properties.
pub(crate) fn strip_develop_properties(packet: &[u8]) -> Result<Vec<u8>, String> {
    strip_properties(packet, is_develop)
}

fn strip_properties(
    packet: &[u8],
    is_removed: impl Fn(&ResolveResult<'_>, LocalName<'_>) -> bool,
) -> Result<Vec<u8>, String> {
    let mut reader = NsReader::from_reader(packet);
    let mut writer = Writer::new(Vec::with_capacity(packet.len()));
    let mut buf = Vec::new();
    // Depth inside a removed element; its whole subtree is dropped.
    let mut skipping = 0usize;
    loop {
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|error| format!("XMP packet does not parse: {error}"))?;
        let removed = match &event {
            Event::Start(start) | Event::Empty(start) => {
                skipping > 0 || is_removed(&namespace, start.local_name())
            }
            _ => skipping > 0,
        };
        match event {
            Event::Eof => break,
            Event::Start(_) if removed => skipping += 1,
            Event::End(_) if skipping > 0 => skipping -= 1,
            _ if removed => {}
            Event::Start(start) => {
                let kept = without_attributes(&reader, &start, &is_removed)?;
                write(&mut writer, Event::Start(kept))?;
            }
            Event::Empty(start) => {
                let kept = without_attributes(&reader, &start, &is_removed)?;
                write(&mut writer, Event::Empty(kept))?;
            }
            other => write(&mut writer, other)?,
        }
        buf.clear();
    }
    Ok(writer.into_inner())
}

fn without_attributes<R>(
    reader: &NsReader<R>,
    start: &BytesStart<'_>,
    is_removed: impl Fn(&ResolveResult<'_>, LocalName<'_>) -> bool,
) -> Result<BytesStart<'static>, String> {
    let mut kept = start.to_owned();
    kept.clear_attributes();
    for attribute in start.attributes() {
        let attribute =
            attribute.map_err(|error| format!("XMP attribute does not parse: {error}"))?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if !is_removed(&namespace, local) {
            kept.push_attribute(attribute);
        }
    }
    Ok(kept)
}

fn write(writer: &mut Writer<Vec<u8>>, event: Event<'_>) -> Result<(), String> {
    writer
        .write_event(event)
        .map_err(|error| format!("XMP packet could not be rewritten: {error}"))
}
