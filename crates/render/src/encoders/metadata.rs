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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Export metadata: from the normalized EXIF fields (redlnx-core) and optional
// XMP sidecar bytes, decides which fields an export carries and embeds them.

use std::borrow::Cow;

use redlnx_common::ExifMetadata;

use crate::{ExportMetadata, RenderError, Result};

const TIFF_TYPE_BYTE: u16 = 1;
const TIFF_TYPE_ASCII: u16 = 2;
const TIFF_TYPE_SHORT: u16 = 3;
const TIFF_TYPE_LONG: u16 = 4;
const TIFF_TYPE_RATIONAL: u16 = 5;

/// Privacy opt-in for the GPS location in exports, projected from the runtime
/// settings. Unset (CLI, tests, unprojected process) means off. Artist and
/// copyright are not gated: an export that embeds metadata carries them.
pub const EXPORT_IDENTITY_ENV: &str = "REDLNX_EXPORT_IDENTITY";

pub(crate) fn export_location_enabled() -> bool {
    std::env::var(EXPORT_IDENTITY_ENV).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ExifValue {
    Byte(Vec<u8>),
    Ascii(String),
    Short(u16),
    Long(u32),
    Rational(Vec<(u32, u32)>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExifField {
    pub tag: u16,
    pub value: ExifValue,
}

/// The EXIF an export carries, grouped by directory. JPEG/PNG serialize it as
/// one APP1/eXIf blob; TIFF writes the same fields into its own directories.
#[derive(Default)]
pub(crate) struct ExifFields {
    pub ifd0: Vec<ExifField>,
    pub exif: Vec<ExifField>,
    pub gps: Vec<ExifField>,
}

/// Generated matrix profiles also identify the encoder in the ICC creator,
/// description and copyright. Keep the licence and all colour data in place.
pub(crate) fn export_icc(
    profile: Option<crate::color::OutputProfile>,
    metadata: Option<&ExportMetadata>,
) -> Cow<'static, [u8]> {
    let mut bytes = match profile {
        Some(profile) => crate::icc::icc_bytes(profile),
        None => Cow::Owned(crate::icc::linear_rec2020_icc()),
    };
    if metadata.is_some_and(|m| m.exif.is_none() && m.xmp.is_none()) {
        let data = bytes.to_mut();
        data[80..84].fill(0);
        // Only the generated v2 desc and text tags carry a product name.
        let count = u32::from_be_bytes(data[128..132].try_into().unwrap()) as usize;
        for at in (132..132 + 12 * count).step_by(12) {
            let header = match &data[at..at + 4] {
                b"desc" => 12,
                b"cprt" => 8,
                _ => continue,
            };
            let offset = u32::from_be_bytes(data[at + 4..at + 8].try_into().unwrap()) as usize;
            let text = &mut data[offset + header..];
            if text.starts_with(b"RedLnx ") {
                text[..7].fill(b' ');
            }
        }
    }
    bytes
}

/// The creator and the copyright of the photo's sidecar stand over the ones the
/// camera wrote, in EXIF as in the packet beside it.
pub(crate) fn credit_from_packet(exif: &mut ExifMetadata, packet: Option<&[u8]>) {
    let fields = packet
        .and_then(|packet| std::str::from_utf8(packet).ok())
        .and_then(|packet| redlnx_xmp::read_iptc(packet).ok());
    if let Some(mut fields) = fields {
        exif.artist = fields.remove("creator").or(exif.artist.take());
        exif.copyright = fields.remove("copyright").or(exif.copyright.take());
    }
}

/// Most a JPEG holds of a packet, less what an edit adds: it takes one segment.
const LARGEST_PACKET: usize = 60 * 1024;

/// The packet inside `photo`, for one that has no sidecar. An editor can leave in
/// it a history too long for an export to carry: of such a one go the IPTC fields.
fn embedded_xmp(photo: &std::path::Path) -> Option<String> {
    let packet = redlnx_xmp::embedded_packet(photo)?;
    if packet.len() <= LARGEST_PACKET {
        return Some(packet);
    }
    let fields = redlnx_xmp::read_iptc(&packet).ok()?;
    redlnx_xmp::apply_iptc_to_packet(None, &fields).ok()
}

/// Assemble export EXIF and XMP metadata from the source file, its sidecar (the
/// packet inside the file without one) and optional catalog-only IPTC fields
/// (`in_xmp = false`).
///
/// A field the sidecar holds wins; the catalog's fill in the ones it does not,
/// and stand over the packet inside the file, which the catalog has read.
/// Location privacy stripping runs downstream in [`xmp_packet`] and
/// [`exif_fields`], identically for sidecar and catalog-sourced fields.
pub fn build_export_metadata(
    raw_path: &std::path::Path,
    mut exif: ExifMetadata,
    catalog_iptc: Option<&redlnx_xmp::IptcFields>,
) -> ExportMetadata {
    let sidecar =
        redlnx_xmp::existing_sidecar_path(raw_path).and_then(|path| std::fs::read(path).ok());
    let xmp = match (sidecar, catalog_iptc.filter(|fields| !fields.is_empty())) {
        (None, None) => embedded_xmp(raw_path).map(String::into_bytes),
        (None, Some(fields)) => embedded_xmp(raw_path)
            .and_then(|packet| redlnx_xmp::apply_iptc_to_packet(Some(&packet), fields).ok())
            .or_else(|| redlnx_xmp::apply_iptc_to_packet(None, fields).ok())
            .map(String::into_bytes),
        (Some(bytes), Some(fields)) => {
            let merged = std::str::from_utf8(&bytes).ok().and_then(|text| {
                let mut missing = fields.clone();
                for key in redlnx_xmp::read_iptc(text).ok()?.keys() {
                    missing.remove(key);
                }
                (!missing.is_empty())
                    .then(|| redlnx_xmp::apply_iptc_to_packet(Some(text), &missing).ok())
                    .flatten()
                    .map(String::into_bytes)
            });
            Some(merged.unwrap_or(bytes))
        }
        (sidecar, None) => sidecar,
    };
    credit_from_packet(&mut exif, xmp.as_deref());
    complete_identity(&mut exif, raw_path);
    let has_exif = exif.has_any_data() || exif.artist.is_some() || exif.copyright.is_some();
    ExportMetadata {
        exif: has_exif.then_some(exif),
        xmp,
    }
}

/// Fill the artist, copyright and, with the location opt-in, GPS fields the
/// primary EXIF reader left empty. The camera preview APP1 sits in the
/// container's first kilobytes (RAF's header points at it), so this costs one
/// seek, and nothing is read when the export already has them.
pub(crate) fn complete_identity(exif: &mut ExifMetadata, path: &std::path::Path) {
    let location = export_location_enabled();
    let complete =
        (exif.gps.is_some() || !location) && exif.artist.is_some() && exif.copyright.is_some();
    if complete {
        return;
    }
    const HEAD_BYTES: u64 = 256 * 1024;
    let Some(embedded) =
        redlnx_core::preview_decoders::embedded_jpeg_exif_in_head(path, HEAD_BYTES)
    else {
        return;
    };
    if location && exif.gps.is_none() {
        exif.gps = embedded.gps;
        exif.gps_altitude_meters = embedded.gps_altitude_meters;
    }
    exif.artist = exif.artist.take().or(embedded.artist);
    exif.copyright = exif.copyright.take().or(embedded.copyright);
}

pub(crate) fn exif_fields(metadata: Option<&ExportMetadata>) -> Option<ExifFields> {
    metadata
        .and_then(|m| m.exif.as_ref())
        .and_then(|exif| build_exif_fields(exif, export_location_enabled()))
}

pub(crate) fn exif_payload(metadata: Option<&ExportMetadata>) -> Option<Vec<u8>> {
    exif_fields(metadata).map(|fields| serialize_exif_tiff(&fields))
}

/// The sidecar packet to embed, its develop and orientation marked as baked
/// into the pixels (`redlnx_xmp::xmp_writer::export_packet`). Without the
/// location opt-in its location properties are removed; a packet that cannot be
/// cleaned is dropped.
pub(crate) fn xmp_packet(metadata: Option<&ExportMetadata>) -> Option<Cow<'_, [u8]>> {
    let xmp = metadata
        .and_then(|m| m.xmp.as_deref())
        .filter(|xmp| !xmp.is_empty())?;
    let cleaned = redlnx_xmp::xmp_writer::export_packet(xmp).and_then(|packet| {
        if export_location_enabled() {
            Ok(packet)
        } else {
            redlnx_xmp::strip_location_properties(&packet)
        }
    });
    match cleaned {
        Ok(packet) => Some(Cow::Owned(packet)),
        Err(error) => {
            tracing::warn!(%error, "export XMP packet omitted: it could not be prepared for embedding");
            None
        }
    }
}

pub(crate) fn inject_jpeg_xmp(bytes: Vec<u8>, xmp: Option<&[u8]>) -> Vec<u8> {
    let Some(xmp) = xmp else {
        return bytes;
    };
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return bytes;
    }

    let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    payload.extend_from_slice(xmp);
    if payload.len() + 2 > u16::MAX as usize {
        return bytes;
    }

    let segment_len = (payload.len() + 2) as u16;
    let mut out = Vec::with_capacity(bytes.len() + payload.len() + 4);
    out.extend_from_slice(&bytes[..2]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&segment_len.to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&bytes[2..]);
    out
}

pub(crate) fn inject_png_xmp(bytes: Vec<u8>, xmp: Option<&[u8]>) -> Result<Vec<u8>> {
    let Some(xmp) = xmp else {
        return Ok(bytes);
    };
    let insert_at = png_ihdr_end(&bytes)?;

    let mut data = b"XML:com.adobe.xmp\0".to_vec();
    data.extend_from_slice(&[0, 0]); // uncompressed iTXt, compression method 0
    data.push(0); // empty language tag
    data.push(0); // empty translated keyword
    data.extend_from_slice(xmp);

    let chunk = png_chunk(*b"iTXt", &data);

    let mut out = Vec::with_capacity(bytes.len() + chunk.len());
    out.extend_from_slice(&bytes[..insert_at]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&bytes[insert_at..]);
    Ok(out)
}

pub(crate) fn inject_png_physical_resolution(
    bytes: Vec<u8>,
    resolution: crate::PhysicalResolutionDpi,
) -> Result<Vec<u8>> {
    let insert_at = png_ihdr_end(&bytes)?;
    let pixels_per_metre = resolution.pixels_per_metre();
    let mut data = Vec::with_capacity(9);
    data.extend_from_slice(&pixels_per_metre.to_be_bytes());
    data.extend_from_slice(&pixels_per_metre.to_be_bytes());
    data.push(1);
    let physical_chunk = png_chunk(*b"pHYs", &data);

    let mut out = Vec::with_capacity(bytes.len() + physical_chunk.len());
    out.extend_from_slice(&bytes[..insert_at]);
    out.extend_from_slice(&physical_chunk);
    let mut cursor = insert_at;
    while cursor < bytes.len() {
        let end = png_chunk_end(&bytes, cursor)?;
        if bytes.get(cursor + 4..cursor + 8) != Some(b"pHYs") {
            out.extend_from_slice(&bytes[cursor..end]);
        }
        cursor = end;
    }
    Ok(out)
}

fn png_ihdr_end(bytes: &[u8]) -> Result<usize> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 33 || &bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return Err(RenderError::Encode(
            "png metadata: invalid PNG stream".to_string(),
        ));
    }
    png_chunk_end(bytes, 8)
}

fn png_chunk_end(bytes: &[u8], at: usize) -> Result<usize> {
    let length_bytes = bytes
        .get(at..at + 4)
        .ok_or_else(|| RenderError::Encode("png metadata: truncated chunk length".to_string()))?;
    let length = u32::from_be_bytes(length_bytes.try_into().expect("slice length")) as usize;
    at.checked_add(12)
        .and_then(|base| base.checked_add(length))
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| RenderError::Encode("png metadata: truncated chunk".to_string()))
}

/// The extended WebP container (`VP8X`) around the image chunk of a
/// simple-format file, with the ICC profile, EXIF and XMP in the order the
/// format sets. A file with none of the three is returned as it is.
pub(crate) fn webp_container(
    simple: Vec<u8>,
    width: u32,
    height: u32,
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
    xmp: Option<&[u8]>,
) -> Result<Vec<u8>> {
    if icc.is_none() && exif.is_none() && xmp.is_none() {
        return Ok(simple);
    }
    if simple.len() < 20
        || &simple[..4] != b"RIFF"
        || &simple[8..12] != b"WEBP"
        || !matches!(&simple[12..16], b"VP8 " | b"VP8L")
    {
        return Err(RenderError::Encode("webp: not a simple-format file".into()));
    }
    let flags =
        u8::from(icc.is_some()) << 5 | u8::from(exif.is_some()) << 3 | u8::from(xmp.is_some()) << 2;
    let mut vp8x = vec![flags, 0, 0, 0];
    vp8x.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    vp8x.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    let mut body = b"WEBP".to_vec();
    body.extend(riff_chunk(*b"VP8X", &vp8x));
    if let Some(icc) = icc {
        body.extend(riff_chunk(*b"ICCP", icc));
    }
    body.extend_from_slice(&simple[12..]);
    if let Some(exif) = exif {
        body.extend(riff_chunk(*b"EXIF", exif));
    }
    if let Some(xmp) = xmp {
        body.extend(riff_chunk(*b"XMP ", xmp));
    }
    let size = u32::try_from(body.len())
        .map_err(|_| RenderError::Encode("webp: file over 4 GB".into()))?;
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&size.to_le_bytes());
    file.extend(body);
    Ok(file)
}

/// A RIFF chunk, padded to an even length.
fn riff_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = kind.to_vec();
    chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
    chunk.extend_from_slice(data);
    if data.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(12 + data.len());
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(&kind);
    chunk.extend_from_slice(data);
    let crc = crc32(&chunk[4..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    chunk
}

/// The `Software` stamp an export carries: the build and the render version
/// its pixels were made with ([`redlnx_common::RENDER_VERSION`]).
pub(crate) fn software() -> String {
    format!(
        "RedLnx {} (render {})",
        env!("CARGO_PKG_VERSION"),
        redlnx_common::RENDER_VERSION
    )
}

fn build_exif_fields(exif: &ExifMetadata, location: bool) -> Option<ExifFields> {
    if !exif.has_any_data() && exif.artist.is_none() && exif.copyright.is_none() {
        return None;
    }
    let mut fields = ExifFields::default();
    let ifd0 = &mut fields.ifd0;
    push_ascii(ifd0, 0x010F, exif.make.as_deref()); // Make
    push_ascii(ifd0, 0x0110, exif.model.as_deref()); // Model
    // The render bakes the source orientation into the pixels; repeating the
    // camera tag would make viewers rotate the exported image a second time.
    ifd0.push(field(0x0112, ExifValue::Short(1))); // Orientation
    push_ascii(ifd0, 0x0131, Some(&software())); // Software
    push_ascii(ifd0, 0x0132, exif.date_taken.as_deref()); // DateTime
    push_ascii(ifd0, 0x013B, exif.artist.as_deref()); // Artist
    push_ascii(ifd0, 0x8298, exif.copyright.as_deref()); // Copyright

    let exif_ifd = &mut fields.exif;
    if let Some(iso) = exif.iso {
        exif_ifd.push(match u16::try_from(iso) {
            Ok(iso) => field(0x8827, ExifValue::Short(iso)), // ISOSpeedRatings
            Err(_) => field(0x8827, ExifValue::Long(iso)),
        });
    }
    push_rational(exif_ifd, 0x829A, exif.shutter_speed); // ExposureTime
    push_rational(exif_ifd, 0x829D, exif.aperture); // FNumber
    push_ascii(exif_ifd, 0x9003, exif.date_taken.as_deref()); // DateTimeOriginal
    push_ascii(exif_ifd, 0x9004, exif.date_taken.as_deref()); // CreateDate
    push_rational(exif_ifd, 0x920A, exif.focal_length); // FocalLength
    push_ascii(exif_ifd, 0xA434, exif.lens.as_deref()); // LensModel

    if location
        && let Some([lat, lon]) = exif
            .gps
            .filter(|[lat, lon]| lat.is_finite() && lon.is_finite())
    {
        let gps = &mut fields.gps;
        gps.push(field(0x0000, ExifValue::Byte(vec![2, 3, 0, 0]))); // GPSVersionID
        gps.push(field(
            0x0001,
            ExifValue::Ascii(if lat < 0.0 { "S" } else { "N" }.into()),
        ));
        gps.push(field(
            0x0002,
            ExifValue::Rational(degrees_minutes_seconds(lat.abs())),
        ));
        gps.push(field(
            0x0003,
            ExifValue::Ascii(if lon < 0.0 { "W" } else { "E" }.into()),
        ));
        gps.push(field(
            0x0004,
            ExifValue::Rational(degrees_minutes_seconds(lon.abs())),
        ));
        if let Some(altitude) = exif.gps_altitude_meters.filter(|a| a.is_finite()) {
            gps.push(field(
                0x0005,
                ExifValue::Byte(vec![u8::from(altitude < 0.0)]),
            )); // AltitudeRef
            if let Some(meters) = rational_from_f32(altitude.abs() as f32) {
                gps.push(field(0x0006, ExifValue::Rational(vec![meters])));
            }
        }
    }
    for directory in [&mut fields.ifd0, &mut fields.exif, &mut fields.gps] {
        directory.sort_by_key(|entry| entry.tag);
    }
    Some(fields)
}

/// Degrees, minutes and seconds with the seconds kept to 1/10000.
fn degrees_minutes_seconds(value: f64) -> Vec<(u32, u32)> {
    let total_seconds = (value * 3600.0 * 10_000.0).round() as u64;
    let degrees = total_seconds / (3600 * 10_000);
    let minutes = (total_seconds / (60 * 10_000)) % 60;
    let seconds = total_seconds % (60 * 10_000);
    vec![
        (degrees as u32, 1),
        (minutes as u32, 1),
        (seconds as u32, 10_000),
    ]
}

/// One little-endian TIFF blob: IFD0, then the Exif and GPS sub-IFDs it
/// points to, then the out-of-line values.
fn serialize_exif_tiff(fields: &ExifFields) -> Vec<u8> {
    let ifd_len = |entries: usize| 2 + entries * 12 + 4;
    let mut ifd0: Vec<IfdEntry> = fields.ifd0.iter().map(IfdEntry::from).collect();
    let exif: Vec<IfdEntry> = fields.exif.iter().map(IfdEntry::from).collect();
    let gps: Vec<IfdEntry> = fields.gps.iter().map(IfdEntry::from).collect();
    let pointers = usize::from(!exif.is_empty()) + usize::from(!gps.is_empty());
    let ifd0_len = ifd_len(ifd0.len() + pointers);
    let exif_start = 8 + ifd0_len;
    let exif_len = if exif.is_empty() {
        0
    } else {
        ifd_len(exif.len())
    };
    let gps_start = exif_start + exif_len;
    let gps_len = if gps.is_empty() {
        0
    } else {
        ifd_len(gps.len())
    };
    if !exif.is_empty() {
        ifd0.push(IfdEntry::from(&field(
            0x8769,
            ExifValue::Long(exif_start as u32),
        )));
    }
    if !gps.is_empty() {
        ifd0.push(IfdEntry::from(&field(
            0x8825,
            ExifValue::Long(gps_start as u32),
        )));
    }
    ifd0.sort_by_key(|entry| entry.tag);

    let data_start = (gps_start + gps_len) as u32;
    let mut data_area = Vec::new();
    let mut out = Vec::new();
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&8u32.to_le_bytes());
    for directory in [&ifd0, &exif, &gps] {
        if !directory.is_empty() {
            write_ifd(&mut out, directory, 0, data_start, &mut data_area);
        }
    }
    out.extend_from_slice(&data_area);
    out
}

#[derive(Clone)]
struct IfdEntry {
    tag: u16,
    field_type: u16,
    count: u32,
    data: Vec<u8>,
}

impl From<&ExifField> for IfdEntry {
    fn from(field: &ExifField) -> Self {
        let (field_type, count, data) = match &field.value {
            ExifValue::Byte(bytes) => (TIFF_TYPE_BYTE, bytes.len(), bytes.clone()),
            ExifValue::Ascii(text) => {
                let mut data = text.as_bytes().to_vec();
                data.push(0);
                (TIFF_TYPE_ASCII, data.len(), data)
            }
            ExifValue::Short(value) => (TIFF_TYPE_SHORT, 1, value.to_le_bytes().to_vec()),
            ExifValue::Long(value) => (TIFF_TYPE_LONG, 1, value.to_le_bytes().to_vec()),
            ExifValue::Rational(values) => (
                TIFF_TYPE_RATIONAL,
                values.len(),
                values
                    .iter()
                    .flat_map(|(num, den)| num.to_le_bytes().into_iter().chain(den.to_le_bytes()))
                    .collect(),
            ),
        };
        Self {
            tag: field.tag,
            field_type,
            count: count as u32,
            data,
        }
    }
}

fn field(tag: u16, value: ExifValue) -> ExifField {
    ExifField { tag, value }
}

/// ASCII fields are trimmed, NUL-free and non-empty; everything else is left
/// out rather than written as an empty string.
fn push_ascii(entries: &mut Vec<ExifField>, tag: u16, value: Option<&str>) {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return;
    };
    let text: String = value.chars().filter(|c| *c != '\0').collect();
    entries.push(field(tag, ExifValue::Ascii(text)));
}

fn push_rational(entries: &mut Vec<ExifField>, tag: u16, value: Option<f32>) {
    if let Some(rational) = value.and_then(rational_from_f32) {
        entries.push(field(tag, ExifValue::Rational(vec![rational])));
    }
}

fn rational_from_f32(value: f32) -> Option<(u32, u32)> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let den = 1_000_000u32;
    let num = (value as f64 * den as f64)
        .round()
        .clamp(1.0, u32::MAX as f64) as u32;
    let gcd = gcd(num, den);
    Some((num / gcd, den / gcd))
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

fn write_ifd(
    out: &mut Vec<u8>,
    entries: &[IfdEntry],
    next_ifd: u32,
    data_start: u32,
    data_area: &mut Vec<u8>,
) {
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for entry in entries {
        out.extend_from_slice(&entry.tag.to_le_bytes());
        out.extend_from_slice(&entry.field_type.to_le_bytes());
        out.extend_from_slice(&entry.count.to_le_bytes());
        if entry.data.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..entry.data.len()].copy_from_slice(&entry.data);
            out.extend_from_slice(&inline);
        } else {
            if !data_area.len().is_multiple_of(2) {
                data_area.push(0);
            }
            let offset = data_start + data_area.len() as u32;
            out.extend_from_slice(&offset.to_le_bytes());
            data_area.extend_from_slice(&entry.data);
        }
    }
    out.extend_from_slice(&next_ifd.to_le_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
