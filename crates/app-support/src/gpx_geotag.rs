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

//! Explicit local GPS authoring: the catalog takes a geotag at once, the XMP
//! sidecars follow in the background with durable snapshots for undo.

use redlnx_common::geolocation::GpsLocation;
use redlnx_engine::gpx::{DisplayTrackSegment, MAX_GPX_BYTES, MatchKind};
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path};

mod apply;
mod cache;
mod preview;
mod sync;
mod tracks;
mod undo;
pub use apply::apply;
pub use preview::preview;
pub use sync::{SyncProgress, is_running, progress, sync};
pub use tracks::geometry;
pub use undo::undo;

pub const GPX_PACK_ID: &str = redlnx_catalog::geotag::GEOTAG_PACK_ID;
pub(super) static AUTHORING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeotagRequest {
    pub paths: Vec<String>,
    pub photo_ids: Vec<String>,
    pub camera_utc_offset_minutes: i32,
    pub clock_correction_seconds: i64,
    pub nearest_tolerance_seconds: i64,
    #[serde(default = "default_interpolation_gap")]
    pub max_interpolation_gap_seconds: i64,
    pub overwrite_existing_gps: bool,
    #[serde(default)]
    pub include_track_geometry: bool,
    /// A map placement: every photo takes this point and no GPX is read
    /// (`paths` stays empty). The rest of the authoring path is the same.
    #[serde(default)]
    pub point: Option<GpsLocation>,
}

fn default_interpolation_gap() -> i64 {
    300
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeotagTrackGeometry {
    pub track_revision: String,
    pub track_segments: Vec<DisplayTrackSegment>,
    pub track_geometry_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeotagPhoto {
    pub photo_id: String,
    pub path: String,
    pub file_name: String,
    pub capture_time: Option<String>,
    pub match_time: Option<String>,
    pub match_kind: MatchKind,
    pub coordinates: Option<GpsLocation>,
    pub existing_gps: bool,
    pub applicable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeotagPreview {
    pub request: GeotagRequest,
    pub revision: String,
    #[serde(default)]
    pub track_revision: String,
    pub photos: Vec<GeotagPhoto>,
    pub matched: usize,
    pub applicable: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_segments: Vec<DisplayTrackSegment>,
    #[serde(default)]
    pub track_geometry_truncated: bool,
    /// Photos left out: a JPEG whose sidecar a RAW beside it owns, a second
    /// photo on the same sidecar, an original that cannot be read when GPS
    /// is not indexed. One "path: reason" each; they never block the others.
    #[serde(default)]
    pub unavailable: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeotagReport {
    pub batch_id: String,
    pub applied: usize,
    pub skipped: usize,
    pub failed: usize,
    pub errors: Vec<String>,
}

pub(super) fn read_sidecar(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(format!("{} is not a regular sidecar file", path.display()));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot inspect {}: {error}", path.display())),
        _ => {}
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(MAX_GPX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_GPX_BYTES {
        return Err("XMP sidecar exceeds 32 MiB".into());
    }
    Ok(Some(bytes))
}

pub(super) fn content(bytes: &Option<Vec<u8>>) -> Result<Option<&str>, String> {
    bytes
        .as_deref()
        .map(std::str::from_utf8)
        .transpose()
        .map_err(|_| "XMP sidecar is not UTF-8".into())
}

pub(super) fn hash(bytes: &Option<Vec<u8>>) -> String {
    bytes
        .as_deref()
        .map(|bytes| blake3::hash(bytes).to_hex().to_string())
        .unwrap_or_else(|| "absent".into())
}

pub(super) fn photo_file_revision(metadata: &std::fs::Metadata) -> Result<String, String> {
    let modified = metadata
        .modified()
        .map_err(|e| e.to_string())?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let revision = format!(
        "{}:{}:{}",
        metadata.len(),
        modified.as_secs(),
        modified.subsec_nanos()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!(
            "{revision}:{}:{}:{}:{}",
            metadata.dev(),
            metadata.ino(),
            metadata.ctime(),
            metadata.ctime_nsec()
        ))
    }
    #[cfg(not(unix))]
    {
        let created = metadata
            .created()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        Ok(format!("{revision}:{created:?}"))
    }
}
