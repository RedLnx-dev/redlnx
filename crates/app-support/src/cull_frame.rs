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
//! One photo into cull evidence: the decode, EXIF and measurement shared by
//! the cull session and the semantic stage, so both persist the same record.
//!
//! Pixels come from the preview contract at a fixed long side and never from
//! the preview store: sharpness is compared between frames of a series, and
//! a stored tier at another size would bias that comparison.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use redlnx_core::RawProcessor;
use redlnx_core::previews::{PreviewPixels, PreviewPurpose, PreviewSource, resolve};
use redlnx_engine::cull::{CullEvidence, CullModelIds, CullModels, analyze_cull_frame};

/// Long side of the analysed frame: faces in a group portrait still give
/// eye crops above the model's floor.
pub const CULL_ANALYSIS_DIM: u32 = 2048;

/// Wall time spent per stage across the workers of one pass.
#[derive(Default)]
pub struct CullStageTimes {
    decode_ns: AtomicU64,
    exif_ns: AtomicU64,
    measure_ns: AtomicU64,
}

impl CullStageTimes {
    fn add(counter: &AtomicU64, since: Instant) {
        counter.fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }

    /// Mean milliseconds per photo for decode, EXIF and measurement.
    pub fn per_photo_ms(&self, photos: usize) -> [f64; 3] {
        let photos = photos.max(1) as f64;
        [&self.decode_ns, &self.exif_ns, &self.measure_ns]
            .map(|counter| counter.load(Ordering::Relaxed) as f64 / 1e6 / photos)
    }
}

pub fn analyze_cull_photo(
    path: &Path,
    models: CullModels<'_>,
    ids: &CullModelIds,
    times: &CullStageTimes,
) -> Result<CullEvidence, String> {
    let started = Instant::now();
    let image = match resolve(
        PreviewSource::new(path),
        PreviewPurpose::Viewer {
            max_dim: CULL_ANALYSIS_DIM,
        },
    )
    .map_err(|error| error.to_string())?
    {
        PreviewPixels::DynamicImage(image) => image,
        // A store-less source never returns encoded bytes.
        PreviewPixels::Encoded { bytes, .. } => {
            image::load_from_memory(&bytes).map_err(|error| error.to_string())?
        }
    };
    CullStageTimes::add(&times.decode_ns, started);

    let started = Instant::now();
    let exif = RawProcessor::new().extract_exif_metadata(path);
    CullStageTimes::add(&times.exif_ns, started);

    let started = Instant::now();
    let timestamp = exif.date_taken.as_deref().and_then(parse_exif_timestamp);
    let evidence = analyze_cull_frame(&image, timestamp, exif.focal_length, models, ids);
    CullStageTimes::add(&times.measure_ns, started);
    Ok(evidence)
}

pub fn parse_exif_timestamp(date_taken: &str) -> Option<f64> {
    chrono::NaiveDateTime::parse_from_str(date_taken, "%Y:%m:%d %H:%M:%S")
        .ok()
        .map(|dt| dt.and_utc().timestamp() as f64)
}
