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

//! Track parsing is independent of photo selection and camera clock controls.
use super::{
    GeotagTrackGeometry,
    cache::{self, Value},
    photo_file_revision,
};
use redlnx_common::canonical_io::canonical_path_key;
use redlnx_engine::gpx::{MAX_GPX_BYTES, Track, TrackMatcher};
use std::{
    collections::HashSet,
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
};

static LOADING: Mutex<()> = Mutex::new(());

pub(super) fn validate_gap(seconds: i64) -> Result<(), String> {
    if !(1..=86_400).contains(&seconds) {
        return Err("maximum interpolation gap must be between one and 86,400 seconds".into());
    }
    Ok(())
}

pub(super) fn revision(digests: &[String]) -> String {
    let mut hasher = blake3::Hasher::new();
    for digest in digests {
        hasher.update(digest.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

pub(super) fn load(
    paths: &[String],
    authoritative: bool,
) -> Result<(Arc<Track>, Vec<String>), String> {
    if paths.is_empty() || paths.len() > 16 {
        return Err("select between one and sixteen GPX files".into());
    }
    // Preview and geometry can arrive together. A single first parse populates their shared cache.
    let _loading = LOADING.lock().map_err(|_| "GPX loader lock poisoned")?;
    let mut sources = HashSet::new();
    let mut identities = Vec::new();
    for path in paths {
        let path = Path::new(path);
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gpx"))
        {
            return Err("track file must have a .gpx extension".into());
        }
        let canonical = canonical_path_key(path).map_err(|e| e.to_string())?;
        if !sources.insert(canonical.clone()) {
            return Err("duplicate GPX file".into());
        }
        let metadata = std::fs::metadata(path)
            .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular GPX file", path.display()));
        }
        identities.push((canonical, photo_file_revision(&metadata)?));
    }
    let key = serde_json::to_string(&identities).map_err(|e| e.to_string())?;
    let cached = cache::get(&key, true);
    if !authoritative && let Some(Value::Track(track, digests)) = &cached {
        return Ok((track.clone(), digests.clone()));
    }
    let mut bytes = Vec::new();
    let mut digests = Vec::new();
    let mut total = 0;
    for path in paths {
        let mut source = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| format!("cannot open {path}: {e}"))?
            .take(MAX_GPX_BYTES + 1)
            .read_to_end(&mut source)
            .map_err(|e| e.to_string())?;
        if source.len() as u64 > MAX_GPX_BYTES {
            return Err("GPX file exceeds 32 MiB".into());
        }
        total += source.len();
        if total > 64 * 1024 * 1024 {
            return Err("GPX files exceed 64 MiB in total".into());
        }
        digests.push(blake3::hash(&source).to_hex().to_string());
        bytes.push(source);
    }
    if let Some(Value::Track(track, prior)) = cached
        && prior == digests
    {
        return Ok((track, digests));
    }
    let mut track = Track::default();
    for (path, source) in paths.iter().zip(&bytes) {
        track.append(source).map_err(|e| format!("{path}: {e}"))?;
    }
    if track.is_empty() {
        return Err("GPX files contain no timed track points".into());
    }
    let size = track.allocated_bytes()
        + digests.capacity() * std::mem::size_of::<String>()
        + digests.iter().map(String::capacity).sum::<usize>();
    let track = Arc::new(track);
    cache::put(key, Value::Track(track.clone(), digests.clone()), size);
    Ok((track, digests))
}

pub(super) fn matcher(
    track: Arc<Track>,
    revision: &str,
    max_gap_seconds: i64,
) -> Result<Arc<TrackMatcher>, String> {
    let _loading = LOADING.lock().map_err(|_| "GPX loader lock poisoned")?;
    let key = format!("match:{revision}:{max_gap_seconds}");
    if let Some(Value::Matcher(matcher)) = cache::get(&key, true) {
        return Ok(matcher);
    }
    let matcher = Arc::new(TrackMatcher::new(track, max_gap_seconds));
    let size = matcher.allocated_bytes();
    cache::put(key, Value::Matcher(matcher.clone()), size);
    Ok(matcher)
}

pub async fn geometry(
    paths: Vec<String>,
    max_interpolation_gap_seconds: i64,
) -> Result<GeotagTrackGeometry, String> {
    validate_gap(max_interpolation_gap_seconds)?;
    tokio::task::spawn_blocking(move || {
        let (track, digests) = load(&paths, false)?;
        let (track_segments, track_geometry_truncated) =
            track.display_segments(20_000, max_interpolation_gap_seconds);
        Ok(GeotagTrackGeometry {
            track_revision: revision(&digests),
            track_segments,
            track_geometry_truncated,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
