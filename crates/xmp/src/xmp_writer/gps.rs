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

//! GPS-only edits preserve all other packet bytes, including develop state.

use redlnx_common::geolocation::GpsLocation;

pub fn has_gps(content: &str) -> Result<bool, String> {
    Ok(!super::keywords::scan_gps(content)?.properties.is_empty())
}

/// The packet without its GPS properties.
pub fn remove_gps(content: &str) -> Result<String, String> {
    let mut spans = super::keywords::scan_gps(content)?.properties;
    spans.sort_by_key(|span| std::cmp::Reverse(span.start));
    let mut updated = content.to_string();
    for span in spans {
        updated.replace_range(span, "");
    }
    super::keywords::scan_gps(&updated)?;
    Ok(updated)
}

pub fn replace_gps(content: Option<&str>, location: GpsLocation) -> Result<String, String> {
    if !location.is_valid() {
        return Err("GPS coordinates are out of range".into());
    }
    let content = content.unwrap_or(super::keywords::EMPTY_METADATA_PACKET);
    let packet = super::keywords::scan_gps(content)?;
    let (_, end, name, empty) = packet
        .description
        .ok_or("XMP has no primary RDF description")?;
    let coordinate = |value: f64, positive: &str, negative: &str| {
        let absolute = value.abs();
        let mut degrees = absolute.floor();
        let mut minutes = ((absolute - degrees) * 60.0 * 1e10).round() / 1e10;
        if minutes >= 60.0 {
            degrees += 1.0;
            minutes = 0.0;
        }
        format!(
            "{degrees:.0},{:.10}{}",
            minutes,
            if value >= 0.0 { positive } else { negative }
        )
    };
    let property = |name: &str, value: String| {
        format!("<exif:{name} xmlns:exif=\"http://ns.adobe.com/exif/1.0/\">{value}</exif:{name}>")
    };
    let mut blocks = property("GPSLatitude", coordinate(location.latitude, "N", "S"));
    blocks.push_str(&property(
        "GPSLongitude",
        coordinate(location.longitude, "E", "W"),
    ));
    if let Some(altitude) = location.altitude_meters {
        if !(altitude * 1000.0).is_finite() {
            return Err("GPS elevation is too large to serialize".into());
        }
        blocks.push_str(&property(
            "GPSAltitude",
            format!("{:.0}/1000", altitude.abs() * 1000.0),
        ));
        blocks.push_str(&property(
            "GPSAltitudeRef",
            if altitude < 0.0 { "1" } else { "0" }.into(),
        ));
    }
    let mut edits: Vec<_> = packet
        .properties
        .into_iter()
        .map(|span| (span, String::new()))
        .collect();
    if empty {
        if &content[end - 2..end] != "/>" {
            return Err("invalid empty XMP description".into());
        }
        edits.push((end - 2..end, format!(">{blocks}</{name}>")));
    } else {
        edits.push((end..end, blocks));
    }
    edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    let mut updated = content.to_string();
    for (span, replacement) in edits {
        updated.replace_range(span, &replacement);
    }
    super::keywords::scan_gps(&updated)?;
    Ok(updated)
}
