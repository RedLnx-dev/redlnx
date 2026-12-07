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

//! Primary-resource EXIF GPS in attribute and simple-element XMP forms.
use quick_xml::{Reader, events::Event};
use redlnx_common::geolocation::GpsLocation;

fn number(text: &str) -> Result<f64, String> {
    let value = if let Some((numerator, denominator)) = text.trim().split_once('/') {
        let numerator: f64 = numerator
            .trim()
            .parse()
            .map_err(|_| "invalid GPS rational")?;
        let denominator: f64 = denominator
            .trim()
            .parse()
            .map_err(|_| "invalid GPS rational")?;
        if denominator == 0.0 {
            return Err("zero GPS denominator".into());
        }
        numerator / denominator
    } else {
        text.trim().parse().map_err(|_| "invalid GPS number")?
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err("non-finite GPS number".into())
    }
}

fn coordinate(text: &str, latitude: bool) -> Result<f64, String> {
    let text = text.trim();
    let hemisphere = text
        .chars()
        .last()
        .filter(char::is_ascii_alphabetic)
        .map(|value| value.to_ascii_uppercase());
    if hemisphere.is_some_and(|value| {
        if latitude {
            !matches!(value, 'N' | 'S')
        } else {
            !matches!(value, 'E' | 'W')
        }
    }) {
        return Err("invalid GPS hemisphere".into());
    }
    let numeric = if hemisphere.is_some() {
        &text[..text.len() - 1]
    } else {
        text
    };
    let parts = numeric
        .split(',')
        .map(number)
        .collect::<Result<Vec<_>, _>>()?;
    if parts.is_empty()
        || parts.len() > 3
        || parts
            .iter()
            .skip(1)
            .any(|value| !(0.0..60.0).contains(value))
        || (hemisphere.is_some() && parts[0] < 0.0)
    {
        return Err("invalid GPS coordinate".into());
    }
    let negative = matches!(hemisphere, Some('S' | 'W'))
        || (hemisphere.is_none() && parts[0].is_sign_negative());
    let value = parts[0].abs()
        + parts
            .iter()
            .skip(1)
            .zip([60.0, 3600.0])
            .map(|(value, divisor)| value / divisor)
            .sum::<f64>();
    Ok(if negative { -value } else { value })
}

fn property(span: &str) -> Result<(String, String), String> {
    if !span.starts_with('<') {
        let (key, value) = span.split_once('=').ok_or("invalid GPS attribute")?;
        let value = value.trim();
        if value.len() < 2 {
            return Err("invalid GPS attribute value".into());
        }
        return Ok((
            key.trim().rsplit(':').next().unwrap_or(key).into(),
            quick_xml::escape::unescape(&value[1..value.len() - 1])
                .map_err(|e| e.to_string())?
                .into_owned(),
        ));
    }
    let mut reader = Reader::from_str(span);
    let mut name = String::new();
    let mut value = String::new();
    let mut depth = 0;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(start) | Event::Empty(start) if name.is_empty() => {
                name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                depth += 1;
            }
            Event::Start(_) | Event::Empty(_) => {
                return Err("structured GPS property is unsupported".into());
            }
            Event::Text(text) => value.push_str(&text.decode().map_err(|e| e.to_string())?),
            Event::CData(text) => value.push_str(&text.decode().map_err(|e| e.to_string())?),
            Event::GeneralRef(reference) => {
                let reference = reference.decode().map_err(|e| e.to_string())?;
                value.push_str(
                    &quick_xml::escape::unescape(&format!("&{reference};"))
                        .map_err(|e| e.to_string())?,
                );
            }
            Event::End(_) => {
                depth -= 1;
            }
            Event::Eof => break,
            _ => {}
        }
        if depth > 1 || value.len() > 4096 {
            return Err("GPS property is too large".into());
        }
    }
    Ok((name, value))
}

pub fn parse_xmp_gps_content(content: &str) -> Result<Option<GpsLocation>, String> {
    if content.len() > 32 * 1024 * 1024 {
        return Err("XMP sidecar exceeds 32 MiB".into());
    }
    let packet = crate::xmp_writer::keywords::scan_gps(content)?;
    let mut fields = std::collections::HashMap::new();
    for span in packet.properties {
        let text = &content[span];
        let property_name = if let Some(text) = text.strip_prefix('<') {
            text.split(|value: char| value.is_whitespace() || value == '>' || value == '/')
                .next()
                .unwrap_or_default()
        } else {
            text.split('=').next().unwrap_or_default()
        };
        let property_name = property_name.trim().rsplit(':').next().unwrap_or_default();
        if !matches!(
            property_name,
            "GPSLatitude" | "GPSLongitude" | "GPSAltitude" | "GPSAltitudeRef"
        ) {
            continue;
        }
        if text.len() > 8192 {
            return Err("GPS property is too large".into());
        }
        let (name, value) = property(text)?;
        if let Some(prior) = fields.insert(name, value.clone())
            && prior != value
        {
            return Err("conflicting XMP GPS properties".into());
        }
    }
    let (Some(latitude), Some(longitude)) = (fields.get("GPSLatitude"), fields.get("GPSLongitude"))
    else {
        return Ok(None);
    };
    let reference = fields
        .get("GPSAltitudeRef")
        .map(|value| number(value))
        .transpose()?
        .unwrap_or(0.0);
    if reference != 0.0 && reference != 1.0 {
        return Err("invalid GPS altitude reference".into());
    }
    let altitude_meters = fields
        .get("GPSAltitude")
        .map(|value| number(value))
        .transpose()?
        .map(|value| {
            if reference == 1.0 {
                -value.abs()
            } else {
                value
            }
        });
    let location = GpsLocation {
        latitude: coordinate(latitude, true)?,
        longitude: coordinate(longitude, false)?,
        altitude_meters,
    };
    if location.is_valid() {
        Ok(Some(location))
    } else {
        Err("XMP GPS coordinates are out of range".into())
    }
}
