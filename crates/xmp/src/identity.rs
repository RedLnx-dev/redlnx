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

//! Location properties of an XMP packet: the coordinates, in `exif:GPS*` and in
//! the camera makers' own schemas, and the IPTC names of the place shown.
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

const NS_CRS: &[u8] = b"http://ns.adobe.com/camera-raw-settings/1.0/";

fn is_location(namespace: &ResolveResult<'_>, local: LocalName<'_>) -> bool {
    // Private schemas use their own spellings, including GpsLongtitude.
    let name = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
    matches!(namespace, ResolveResult::Bound(ns)
        if ns.as_ref() == b"http://www.w3.org/2003/01/geo/wgs84_pos#")
        || [
            "gps",
            "latitude",
            "longitude",
            "longtitude",
            "altitude",
            "location",
        ]
        .iter()
        .any(|part| name.contains(part))
        || matches!(
            name.as_str(),
            "lat"
                | "lon"
                | "long"
                | "lng"
                | "coordinates"
                | "geotag"
                | "geohash"
                | "city"
                | "state"
                | "province"
                | "provincestate"
                | "country"
                | "countryname"
                | "countrycode"
                | "countryprimarylocationname"
                | "worldregion"
                | "regionname"
                | "place"
                | "placename"
                | "address"
                | "postalcode"
                | "ciadrextadr"
                | "ciadrcity"
                | "ciadrregion"
                | "ciadrpcode"
                | "ciadrctry"
                | "iptc"
                | "iptciim"
                | "makernote"
                | "thumbnails"
        )
}

fn is_develop(namespace: &ResolveResult<'_>, _: LocalName<'_>) -> bool {
    matches!(namespace, ResolveResult::Bound(namespace) if namespace.as_ref() == NS_CRS)
}

/// Copy `packet` without its location properties, whether they are written as
/// attributes of `rdf:Description` or as child elements.
/// A packet that does not parse is an error: callers must not embed it.
pub fn strip_location_properties(packet: &[u8]) -> Result<Vec<u8>, String> {
    strip_properties(packet, is_location, true)
}

/// Copy `packet` without its `crs:` develop properties.
pub(crate) fn strip_develop_properties(packet: &[u8]) -> Result<Vec<u8>, String> {
    strip_properties(packet, is_develop, false)
}

fn strip_properties(
    packet: &[u8],
    is_removed: impl Fn(&ResolveResult<'_>, LocalName<'_>) -> bool,
    private: bool,
) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(packet).map_err(|error| error.to_string())?;
    if text.contains('\0') {
        return Err("invalid XMP encoding".into());
    }
    let mut depth = 0usize;
    let mut roots = 0;
    let mut reader = NsReader::from_reader(packet);
    let mut writer = Writer::new(Vec::with_capacity(packet.len()));
    let mut buf = Vec::new();
    // Depth inside a removed element; its whole subtree is dropped.
    let mut skipping = 0usize;
    loop {
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|error| format!("XMP packet does not parse: {error}"))?;
        match &event {
            Event::Start(_) | Event::Empty(_) => {
                if depth == 0 {
                    roots += 1;
                }
                depth += usize::from(matches!(&event, Event::Start(_)));
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or("unexpected XMP end")?,
            Event::DocType(_) => return Err("unsupported XMP document type".into()),
            Event::Comment(_) | Event::PI(_) if private => {
                buf.clear();
                continue;
            }
            _ => {}
        }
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
    if depth != 0 || roots != 1 {
        return Err("incomplete XMP document".into());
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
        let mut attribute =
            attribute.map_err(|error| format!("XMP attribute does not parse: {error}"))?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if attribute.key.as_ref().starts_with(b"xmlns:") || !is_removed(&namespace, local) {
            // The writer always uses double quotes, even for single-quoted input.
            if attribute.value.contains(&b'"') {
                let value = std::str::from_utf8(&attribute.value).map_err(|e| e.to_string())?;
                attribute.value = value.replace('"', "&quot;").into_bytes().into();
            }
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
