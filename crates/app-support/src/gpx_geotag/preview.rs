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

//! A geotag's plan, from the catalog: which photos take which point. The
//! catalog indexed every photo's GPS at import, so no photo is opened, except
//! when GPS indexing is off: the one case the catalog cannot answer.
use super::{
    GeotagPhoto, GeotagPreview, GeotagRequest,
    cache::{self, Value},
    content, photo_file_revision, read_sidecar, tracks,
};
use chrono::{Duration, SecondsFormat};
use rayon::prelude::*;
use redlnx_catalog::{PgPool, Store, geotag::GeotagTarget};
use redlnx_core::photo_files::RawSidecarOwners;
use redlnx_engine::gpx::MatchKind;
use std::{collections::HashSet, path::Path};

/// Whether the original carries GPS the catalog was told not to index.
fn original_gps(photo: &Path) -> Result<bool, String> {
    let metadata = std::fs::metadata(photo).map_err(|e| format!("{}: {e}", photo.display()))?;
    let sidecar = read_sidecar(&redlnx_xmp::resolve_sidecar_path(photo))?;
    if content(&sidecar)?
        .map(redlnx_xmp::xmp_writer::gps::has_gps)
        .transpose()?
        .unwrap_or(false)
    {
        return Ok(true);
    }
    let key = format!(
        "exif:{}:{}",
        photo.display(),
        photo_file_revision(&metadata)?
    );
    let (gps, altitude) = match cache::get(&key, false) {
        Some(Value::Exif(gps, altitude)) => (gps, altitude),
        _ => {
            let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(photo);
            cache::put(key, Value::Exif(exif.gps, exif.gps_altitude_meters), 0);
            (exif.gps, exif.gps_altitude_meters)
        }
    };
    Ok(gps.is_some() || altitude.is_some())
}

fn validate(request: &GeotagRequest) -> Result<Vec<uuid::Uuid>, String> {
    if let Some(point) = request.point {
        if !request.paths.is_empty() {
            return Err("a map placement reads no GPX files".into());
        }
        if !point.latitude.is_finite()
            || !(-90.0..=90.0).contains(&point.latitude)
            || !point.longitude.is_finite()
            || !(-180.0..=180.0).contains(&point.longitude)
            || point
                .altitude_meters
                .is_some_and(|value| !value.is_finite())
        {
            return Err("map point is out of range".into());
        }
    } else if request.paths.is_empty() || request.paths.len() > 16 {
        return Err("select between one and sixteen GPX files".into());
    }
    if request.photo_ids.is_empty() || request.photo_ids.len() > 10_000 {
        return Err("select between one and 10,000 photos".into());
    }
    if !(-840..=840).contains(&request.camera_utc_offset_minutes) {
        return Err("camera UTC offset must be within ±14 hours".into());
    }
    if request.clock_correction_seconds.unsigned_abs() > 31_536_000 {
        return Err("camera clock correction must be within one year".into());
    }
    if !(0..=86_400).contains(&request.nearest_tolerance_seconds) {
        return Err("nearest-point tolerance must be between zero and 86,400 seconds".into());
    }
    tracks::validate_gap(request.max_interpolation_gap_seconds)?;
    let ids = request
        .photo_ids
        .iter()
        .map(|id| {
            id.parse::<uuid::Uuid>()
                .map_err(|e| format!("invalid photo id: {e}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err("photo selection contains duplicates".into());
    }
    Ok(ids)
}

/// The plan, and the catalog state of each planned photo (`photos` order).
/// `authoritative` re-reads the GPX files instead of the session's parse.
pub(super) async fn plan(
    pool: PgPool,
    request: GeotagRequest,
    authoritative: bool,
) -> Result<(GeotagPreview, Vec<GeotagTarget>), String> {
    let ids = validate(&request)?;
    let mut targets = Store::new(pool)
        .geotag_targets(&ids)
        .await
        .map_err(|e| e.to_string())?;
    // A photo without a file left in the catalog stays out, not the geotag.
    let found: HashSet<uuid::Uuid> = targets.iter().map(|target| target.asset_id).collect();
    let mut unavailable: Vec<String> = ids
        .iter()
        .filter(|id| !found.contains(id))
        .map(|id| format!("{id}: no file in the catalog"))
        .collect();
    // The sidecars are written in this order: on a spinning disk it walks
    // each folder instead of seeking across the volume.
    targets.sort_by(|a, b| a.path.cmp(&b.path).then(a.asset_id.cmp(&b.asset_id)));
    tokio::task::spawn_blocking(move || {
        let placed = request.point;
        let (track, digests) = if placed.is_some() {
            Default::default()
        } else {
            tracks::load(&request.paths, authoritative)?
        };
        let track_revision = tracks::revision(&digests);
        let mut revision = blake3::Hasher::new();
        revision.update(&serde_json::to_vec(&request).map_err(|e| e.to_string())?);
        for digest in digests {
            revision.update(digest.as_bytes());
        }
        for missing in &unavailable {
            revision.update(missing.as_bytes());
        }
        let (track_segments, track_geometry_truncated) = if request.include_track_geometry {
            track.display_segments(20_000, request.max_interpolation_gap_seconds)
        } else {
            (Vec::new(), false)
        };
        let matcher = if placed.is_some() {
            None
        } else {
            Some(tracks::matcher(
                track,
                &track_revision,
                request.max_interpolation_gap_seconds,
            )?)
        };
        // A JPEG beside a RAW of the same name would write into the RAW's
        // sidecar, two photos of one name into the same one. A folder is
        // listed only when it holds a JPEG.
        let mut owners = RawSidecarOwners::default();
        let mut sidecars = HashSet::new();
        let indexed = crate::privacy::gps_indexing_enabled();
        let checked: Vec<_> = targets
            .into_iter()
            .map(|target| {
                let photo = Path::new(&target.path);
                let reason = if owners.owns_sidecar_of(photo) {
                    Some("a RAW beside it owns its XMP sidecar")
                } else if !sidecars.insert(
                    redlnx_xmp::writable_sidecar_path(photo)
                        .to_string_lossy()
                        .to_lowercase(),
                ) {
                    Some("another selected photo writes the same XMP sidecar")
                } else {
                    None
                };
                (target, reason)
            })
            .collect::<Vec<_>>()
            .into_par_iter()
            .map(|(target, reason)| {
                let existing = match reason {
                    Some(reason) => Err(format!("{}: {reason}", target.path)),
                    None if indexed || target.gps_exists => Ok(target.gps_exists),
                    None => original_gps(Path::new(&target.path)),
                };
                (target, existing)
            })
            .collect();
        let mut photos = Vec::with_capacity(checked.len());
        let mut planned = Vec::with_capacity(checked.len());
        for (target, existing) in checked {
            revision.update(&serde_json::to_vec(&target).map_err(|e| e.to_string())?);
            // A photo left out never blocks the others; the revision records
            // it, so apply leaves out the same set.
            let existing_gps = match existing {
                Ok(existing) => existing,
                Err(error) => {
                    revision.update(error.as_bytes());
                    unavailable.push(error);
                    continue;
                }
            };
            revision.update(&[u8::from(existing_gps)]);
            // Catalog capture times preserve existing user corrections. The
            // explicit offset interprets their camera wall clock for GPX only.
            let capture = target.capture_ts;
            let adjusted = capture
                .map(|time| {
                    time.checked_add_signed(Duration::seconds(
                        request.clock_correction_seconds
                            - i64::from(request.camera_utc_offset_minutes) * 60,
                    ))
                    .ok_or("corrected capture time is out of range")
                })
                .transpose()?;
            let (match_kind, coordinates) = match (&matcher, placed) {
                (_, Some(point)) => (MatchKind::Placed, Some(point)),
                (Some(matcher), None) => adjusted
                    .map(|time| matcher.match_time(time, request.nearest_tolerance_seconds))
                    .unwrap_or((MatchKind::MissingTime, None)),
                (None, None) => (MatchKind::MissingTime, None),
            };
            photos.push(GeotagPhoto {
                photo_id: target.asset_id.to_string(),
                path: target.path.clone(),
                file_name: Path::new(&target.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                capture_time: capture
                    .map(|time| time.naive_utc().format("%Y-%m-%d %H:%M:%S").to_string()),
                match_time: adjusted.map(|time| time.to_rfc3339_opts(SecondsFormat::AutoSi, true)),
                match_kind,
                coordinates,
                existing_gps,
                applicable: coordinates.is_some()
                    && (!existing_gps || request.overwrite_existing_gps),
            });
            planned.push(target);
        }
        Ok((
            GeotagPreview {
                track_revision,
                matched: photos
                    .iter()
                    .filter(|photo| photo.coordinates.is_some())
                    .count(),
                applicable: photos.iter().filter(|photo| photo.applicable).count(),
                request,
                revision: revision.finalize().to_hex().to_string(),
                photos,
                track_segments,
                track_geometry_truncated,
                unavailable,
            },
            planned,
        ))
    })
    .await
    .map_err(|e| format!("GPX preview task failed: {e}"))?
}

pub async fn preview(pool: PgPool, request: GeotagRequest) -> Result<GeotagPreview, String> {
    Ok(plan(pool, request, false).await?.0)
}
