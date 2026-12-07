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

//! Bounded GPX 1.0/1.1 track matching. Segments remain independent.

use chrono::{DateTime, NaiveDateTime, Utc};
use quick_xml::{XmlVersion, events::Event, name::ResolveResult, reader::NsReader};
use redlnx_common::geolocation::GpsLocation;

#[path = "gpx_matching.rs"]
mod matching;
pub use matching::TrackMatcher;

pub const MAX_GPX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_POINTS: usize = 1_000_000;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone)]
struct Point {
    time: DateTime<Utc>,
    location: GpsLocation,
}

#[derive(Default)]
pub struct Track {
    segments: Vec<Vec<Point>>,
    points: usize,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MatchKind {
    Interpolated,
    Nearest,
    OutsideTrack,
    MissingTime,
    /// The user put the photo on a map point; no track was read.
    Placed,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DisplayTrackSegment {
    pub coordinates: Vec<[f64; 2]>,
}

impl Track {
    pub fn allocated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.segments.capacity() * std::mem::size_of::<Vec<Point>>()
            + self
                .segments
                .iter()
                .map(|points| points.capacity() * std::mem::size_of::<Point>())
                .sum::<usize>()
    }

    /// Display sampling never changes the points used for time matching and
    /// never joins separate receiver segments or timestamp discontinuities.
    pub fn display_segments(
        &self,
        max_vertices: usize,
        max_gap_seconds: i64,
    ) -> (Vec<DisplayTrackSegment>, bool) {
        let total: usize = self.segments.iter().map(Vec::len).sum();
        let mut segments = Vec::new();
        let mut remaining = max_vertices;
        let stride = total.div_ceil(max_vertices.max(1)).max(1);
        let mut used = 0;
        let runs = self.segments.iter().flat_map(|points| {
            let mut start = 0;
            std::iter::from_fn(move || {
                if start >= points.len() {
                    return None;
                }
                let end = (start + 1..points.len())
                    .find(|&index| {
                        (points[index].time - points[index - 1].time).as_seconds_f64()
                            > max_gap_seconds as f64
                    })
                    .unwrap_or(points.len());
                let run = &points[start..end];
                start = end;
                Some(run)
            })
        });
        for points in runs {
            let minimum = points.len().min(2);
            if remaining < minimum {
                break;
            }
            let target = points
                .len()
                .div_ceil(stride)
                .saturating_add(1)
                .min(remaining)
                .max(minimum);
            let mut coordinates = Vec::with_capacity(target);
            let samples = target.min(points.len());
            for index in 0..samples {
                let position = if samples == 1 {
                    0
                } else {
                    ((index as u64) * ((points.len() - 1) as u64) / ((samples - 1) as u64)) as usize
                };
                let point = &points[position];
                coordinates.push([point.location.longitude, point.location.latitude]);
            }
            remaining -= coordinates.len();
            used += coordinates.len();
            segments.push(DisplayTrackSegment { coordinates });
        }
        (segments, used < total)
    }
}

fn timestamp(text: &str) -> Result<DateTime<Utc>, String> {
    let text = text.trim();
    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Ok(time.with_timezone(&Utc));
    }
    // xsd:dateTime permits an omitted timezone. GPX interprets it as UTC.
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
        .map(|time| time.and_utc())
        .map_err(|_| format!("invalid GPX date: {text}"))
}

fn validate_root_version(
    start: &quick_xml::events::BytesStart<'_>,
    namespace: &[u8],
) -> Result<(), String> {
    let mut version = None;
    for attr in start.attributes() {
        let attr = attr.map_err(|e| format!("invalid GPX attribute: {e}"))?;
        if attr.key.as_ref() == b"version" {
            version = Some(
                attr.normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|e| e.to_string())?
                    .into_owned(),
            );
        }
    }
    let expected = if namespace.ends_with(b"1/0") {
        "1.0"
    } else {
        "1.1"
    };
    if version.as_deref() != Some(expected) {
        return Err("GPX version does not match its namespace".into());
    }
    Ok(())
}

fn parse_location(start: &quick_xml::events::BytesStart<'_>) -> Result<GpsLocation, String> {
    let mut latitude = None;
    let mut longitude = None;
    for attr in start.attributes() {
        let attr = attr.map_err(|e| format!("invalid GPX attribute: {e}"))?;
        let number = match attr.key.as_ref() {
            b"lat" => &mut latitude,
            b"lon" => &mut longitude,
            _ => continue,
        };
        *number = Some(
            attr.normalized_value(XmlVersion::Implicit1_0)
                .map_err(|e| e.to_string())?
                .parse::<f64>()
                .map_err(|_| "invalid GPX coordinate")?,
        );
    }
    let location = GpsLocation {
        latitude: latitude.ok_or("GPX track point has no latitude")?,
        longitude: longitude.ok_or("GPX track point has no longitude")?,
        altitude_meters: None,
    };
    if !location.is_valid() {
        return Err("GPX coordinate is out of range".into());
    }
    Ok(location)
}

fn parse_field(
    field: &[u8],
    text: &str,
    location: &mut GpsLocation,
    time: &mut Option<DateTime<Utc>>,
) -> Result<(), String> {
    if field == b"time" {
        if time.is_some() {
            return Err("duplicate GPX timestamp".into());
        }
        *time = Some(timestamp(text)?);
    } else {
        let altitude = text.parse::<f64>().map_err(|_| "invalid GPX elevation")?;
        if !(altitude * 1000.0).is_finite() {
            return Err("GPX elevation is not finite or is too large".into());
        }
        if location.altitude_meters.is_some() {
            return Err("duplicate GPX elevation".into());
        }
        location.altitude_meters = Some(altitude);
    }
    Ok(())
}

impl Track {
    pub fn append(&mut self, content: &[u8]) -> Result<(), String> {
        if content.len() as u64 > MAX_GPX_BYTES {
            return Err("GPX file exceeds 32 MiB".into());
        }
        let mut reader = NsReader::from_reader(content);
        reader.config_mut().trim_text(true);
        let mut buf = Vec::new();
        let mut names: Vec<Vec<u8>> = Vec::new();
        let mut native = Vec::new();
        let mut namespace = Vec::new();
        let mut roots = 0;
        let mut events = 0usize;
        let mut segment: Option<Vec<Point>> = None;
        let mut point: Option<(GpsLocation, Option<DateTime<Utc>>)> = None;
        let mut value: Option<(Vec<u8>, String)> = None;
        let mut counted_points = self.points;
        loop {
            let (ns, event) = reader
                .read_resolved_event_into(&mut buf)
                .map_err(|e| format!("invalid GPX XML: {e}"))?;
            events += 1;
            if events > 8_000_000 {
                return Err("GPX contains too many XML elements".into());
            }
            match event {
                Event::Start(ref start) | Event::Empty(ref start) => {
                    let empty = matches!(event, Event::Empty(_));
                    let local = start.local_name();
                    let name = local.as_ref();
                    let depth = names.len();
                    if depth >= MAX_DEPTH {
                        return Err("GPX XML nesting exceeds 32 levels".into());
                    }
                    if depth == 0 {
                        roots += 1;
                        let ResolveResult::Bound(ref root_ns) = ns else {
                            return Err("GPX root requires its GPX namespace".into());
                        };
                        namespace = root_ns.as_ref().to_vec();
                        if roots != 1
                            || name != b"gpx"
                            || !matches!(
                                namespace.as_slice(),
                                b"http://www.topografix.com/GPX/1/0"
                                    | b"http://www.topografix.com/GPX/1/1"
                            )
                        {
                            return Err("expected a GPX 1.0 or 1.1 document".into());
                        }
                        validate_root_version(start, &namespace)?;
                    }
                    let gpx = matches!(&ns, ResolveResult::Bound(ns) if ns.as_ref() == namespace);
                    let track_parent = native.iter().all(|value| *value);
                    if gpx
                        && track_parent
                        && depth == 2
                        && names.get(1).is_some_and(|n| n == b"trk")
                        && name == b"trkseg"
                    {
                        segment = Some(Vec::new());
                    }
                    if gpx
                        && track_parent
                        && depth == 3
                        && names.get(2).is_some_and(|n| n == b"trkseg")
                        && name == b"trkpt"
                    {
                        counted_points += 1;
                        if counted_points > MAX_POINTS {
                            return Err("GPX tracks exceed one million points".into());
                        }
                        let location = parse_location(start)?;
                        point = Some((location, None));
                    }
                    if gpx
                        && track_parent
                        && depth == 4
                        && point.is_some()
                        && matches!(name, b"time" | b"ele")
                    {
                        value = Some((name.to_vec(), String::new()));
                        if empty {
                            return Err("GPX time/elevation is empty".into());
                        }
                    } else if value.is_some() {
                        return Err("GPX time/elevation must contain text only".into());
                    }
                    if !empty {
                        names.push(name.to_vec());
                        native.push(gpx);
                    } else if gpx
                        && track_parent
                        && depth == 3
                        && name == b"trkpt"
                        && point.is_some()
                    {
                        // A point without a timestamp interrupts interpolation.
                        point = None;
                        self.finish_segment(&mut segment);
                        segment = Some(Vec::new());
                    } else if gpx
                        && track_parent
                        && depth == 2
                        && name == b"trkseg"
                        && segment.is_some()
                    {
                        self.finish_segment(&mut segment);
                    }
                }
                Event::Text(text) => {
                    let decoded = text.decode().map_err(|e| e.to_string())?;
                    if names.is_empty() && !decoded.trim().is_empty() {
                        return Err("text outside GPX root".into());
                    }
                    if let Some((_, value)) = value.as_mut() {
                        value.push_str(
                            &quick_xml::escape::unescape(&decoded).map_err(|e| e.to_string())?,
                        );
                        if value.len() > 128 {
                            return Err("GPX time/elevation text is too long".into());
                        }
                    }
                }
                Event::End(end) => {
                    let name = names.pop().ok_or("unexpected GPX closing tag")?;
                    let own = native.pop().ok_or("unexpected GPX closing tag")?;
                    let track_parent = native.iter().all(|value| *value);
                    if name.as_slice() != end.local_name().as_ref() {
                        return Err("mismatched GPX closing tag".into());
                    }
                    if own
                        && track_parent
                        && names.len() == 4
                        && let Some((field, _)) = value.as_ref()
                        && *field == name
                    {
                        let (field, text) = value.take().ok_or("missing GPX value")?;
                        let (location, time) =
                            point.as_mut().ok_or("GPX value outside track point")?;
                        parse_field(&field, &text, location, time)?;
                    }
                    if own
                        && track_parent
                        && names.len() == 3
                        && name == b"trkpt"
                        && let Some((location, time)) = point.take()
                    {
                        if let Some(time) = time {
                            // A receiver clock reset or repeated timestamp starts a
                            // new matching run; retain the samples without crossing it.
                            if segment
                                .as_ref()
                                .and_then(|points| points.last())
                                .is_some_and(|p| p.time >= time)
                            {
                                self.finish_segment(&mut segment);
                                segment = Some(Vec::new());
                            }
                            segment
                                .as_mut()
                                .ok_or("GPX point outside segment")?
                                .push(Point { location, time });
                        } else {
                            self.finish_segment(&mut segment);
                            segment = Some(Vec::new());
                        }
                    }
                    if own && track_parent && names.len() == 2 && name == b"trkseg" {
                        self.finish_segment(&mut segment);
                    }
                }
                Event::GeneralRef(reference) => {
                    if names.is_empty() {
                        return Err("entity reference outside GPX root".into());
                    }
                    let reference = reference.decode().map_err(|e| e.to_string())?;
                    let encoded = format!("&{reference};");
                    let decoded = quick_xml::escape::unescape(&encoded)
                        .map_err(|e| format!("invalid GPX entity reference: {e}"))?;
                    if let Some((_, value)) = value.as_mut() {
                        value.push_str(&decoded);
                        if value.len() > 128 {
                            return Err("GPX time/elevation text is too long".into());
                        }
                    }
                }
                Event::DocType(_) => {
                    return Err("GPX DTD declarations are not supported".into());
                }
                Event::CData(_) if value.is_some() || names.is_empty() => {
                    return Err("GPX time/elevation must contain plain text".into());
                }
                Event::Eof => break,
                _ => {}
            }
            buf.clear();
        }
        if !names.is_empty() || roots != 1 {
            return Err("incomplete GPX document".into());
        }
        self.points = counted_points;
        Ok(())
    }

    fn finish_segment(&mut self, segment: &mut Option<Vec<Point>>) {
        if let Some(points) = segment.take()
            && !points.is_empty()
        {
            self.segments.push(points);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}
