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

//! The one probe every ingress uses to describe a photo it registers: both the
//! import modal and in-place registration call `register_paths` with it, so a
//! photo gets the same row whichever way it comes in.
//!
//! It reads, and owns none of:
//! - the EXIF chain (kamadak, rawler, embedded APP1) for camera, lens and the
//!   capture date;
//! - the pixel dimensions, from headers only (`redlnx_core::image_dimensions`);
//! - rating, pick and colour label from the XMP sidecar, when one is beside the
//!   photo, else from the packet a DNG, TIFF or JPEG carries inside the file
//!   (`redlnx_xmp::embedded_packet`), plus its keywords (`dc:subject` /
//!   `lr:hierarchicalSubject`) and its IPTC fields;
//! - the GPS position from manually authored XMP, else EXIF, only while GPS
//!   indexing is on (`redlnx_app::privacy`). Off, the coordinates are dropped
//!   here, the single gate, before anything can persist them.
//!
//! The sidecar is the canonical home of rating/pick/label, keywords and IPTC
//! fields; `ratings_flags`, the `keyword` tree and `iptc` index it. Only a
//! photo the catalog has never seen takes them: over a photo since rated or
//! tagged in RedLnx the file would silently overwrite the app's state.
//!
//! Metadata only: no content read, no decode, no BLAKE3 (the fingerprint is
//! the backfill queue's job).

use std::{io::Read, path::Path};

use redlnx_catalog::PhotoMeta;
use redlnx_catalog::import::flags;
use redlnx_catalog::store::MetadataInput;
use redlnx_xmp::IptcFields;

/// The namespaces of the IPTC properties: a packet that names none of them is
/// not parsed for fields.
const IPTC_NAMESPACES: [&str; 4] = [
    "http://purl.org/dc/elements/1.1/",
    "http://ns.adobe.com/photoshop/1.0/",
    "http://ns.adobe.com/xap/1.0/rights/",
    "http://iptc.org/std/Iptc4xmp",
];

/// Everything the catalog can learn about `path` without reading its pixels.
pub(crate) fn probe_photo(path: &Path) -> PhotoMeta {
    probe_photo_with_gps(path, redlnx_app::privacy::gps_indexing_enabled())
}

/// [`probe_photo`] with the GPS decision made by the caller: off, no
/// coordinates leave this function.
fn probe_photo_with_gps(path: &Path, gps_allowed: bool) -> PhotoMeta {
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata_diagnostics(path);
    let dimensions = redlnx_core::image_dimensions::probe_dimensions(path);
    let sidecar = sidecar_content(path);
    let ratings_flags = sidecar.as_deref().and_then(ratings_flags_content);
    let keywords = sidecar
        .as_deref()
        .map(redlnx_xmp::parse_xmp_keywords_content)
        .map(|keywords| keywords.paths)
        .unwrap_or_default();
    let iptc = sidecar.as_deref().map(iptc_content).unwrap_or_default();
    let has_metadata = exif.has_any_data();
    let exif = exif.metadata;
    let sidecar_gps = if gps_allowed {
        sidecar
            .as_deref()
            .and_then(|content| redlnx_xmp::parse_xmp_gps_content(content).ok().flatten())
    } else {
        None
    };
    // A manually authored sidecar is the portable projection source; EXIF is the fallback.
    let gps = gps_allowed
        .then(|| {
            sidecar_gps
                .map(|location| [location.latitude, location.longitude])
                .or(exif.gps)
        })
        .flatten();
    let gps_altitude_meters = gps.and_then(|_| {
        sidecar_gps.map_or(exif.gps_altitude_meters, |location| {
            location.altitude_meters
        })
    });
    if !has_metadata && dimensions.is_none() {
        return PhotoMeta {
            ratings_flags,
            keywords,
            iptc,
            gps,
            gps_altitude_meters,
            ..PhotoMeta::default()
        };
    }
    PhotoMeta {
        capture_ts: exif
            .date_taken
            .as_deref()
            .and_then(redlnx_interop::lrcat::parse_capture_time),
        metadata: Some(MetadataInput {
            make: exif.make,
            model: exif.model,
            focal_length: exif.focal_length,
            iso: exif.iso.map(|iso| iso as i32),
            aperture: exif.aperture,
            shutter_speed: exif.shutter_speed,
            lens: exif.lens,
            width: dimensions.map(|(width, _)| width),
            height: dimensions.map(|(_, height)| height),
            orientation: exif.orientation.map(i32::from),
            exposure_compensation: exif.exposure_compensation,
            flash: exif.flash,
            metering_mode: exif.metering_mode,
            white_balance: exif.white_balance,
            software: exif.software,
            raw_format: exif.raw_format,
        }),
        content_fingerprint: None,
        ends_signature: None,
        ratings_flags,
        gps,
        gps_altitude_meters,
        keywords,
        iptc,
    }
}

/// Only the capture instant, read through the same EXIF chain and parser as
/// [`probe_photo`] so it compares with what registration stored.
pub(crate) fn probe_capture_ts(path: &Path) -> Option<chrono::DateTime<chrono::Utc>> {
    redlnx_core::RawProcessor::new()
        .extract_exif_metadata_diagnostics(path)
        .metadata
        .date_taken
        .as_deref()
        .and_then(redlnx_interop::lrcat::parse_capture_time)
}

/// Rating, pick and colour label from the photo's XMP sidecar, encoded with the
/// same bitfield the lrcat import writes: `0` when it carries none of them,
/// `None` when there is no readable sidecar.
pub(crate) fn sidecar_ratings_flags(path: &Path) -> Option<i32> {
    sidecar_content(path)
        .as_deref()
        .and_then(encoded_ratings_flags)
}

fn iptc_content(content: &str) -> IptcFields {
    if !IPTC_NAMESPACES.iter().any(|uri| content.contains(uri)) {
        return IptcFields::new();
    }
    redlnx_xmp::read_iptc(content).unwrap_or_default()
}

fn ratings_flags_content(content: &str) -> Option<i32> {
    encoded_ratings_flags(content).filter(|encoded| *encoded != 0)
}

fn encoded_ratings_flags(content: &str) -> Option<i32> {
    let grading = redlnx_xmp::xmp_parser::parse_import_grading(content)
        .ok()?
        .metadata;
    Some(flags::encode(
        grading.rating,
        grading.pick_status,
        grading.label.as_deref(),
    ))
}

fn sidecar_content(path: &Path) -> Option<String> {
    let Some(sidecar) = redlnx_xmp::existing_sidecar_path(path) else {
        return redlnx_xmp::embedded_packet(path);
    };
    if !std::fs::metadata(&sidecar).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(sidecar)
        .ok()?
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 32 * 1024 * 1024 {
        return None;
    }
    String::from_utf8(bytes).ok()
}
