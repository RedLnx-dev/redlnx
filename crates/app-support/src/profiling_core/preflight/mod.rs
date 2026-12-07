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

//! Sampled-photo helpers of the CLIP scene probe: one embedded preview per
//! sample, and the report stylesheet. Read-only: never writes the style
//! library or the catalog.

pub mod clip_probe;
mod report_html;
pub mod semantic_index;

use std::path::Path;

use rayon::prelude::*;

use redlnx_core::previews::{PreviewPixels, PreviewPurpose, PreviewSource, resolve};

use crate::profiling_core::sample_dump::DumpedSample;

const THUMB_DIR: &str = "thumbs";

/// Embedded preview per sampled photo at the grid tier budget (t360); the
/// report never asks the RAW decoder for more.
fn extract_thumbs(dir: &Path, samples: &[DumpedSample], workers: usize) -> Vec<Option<String>> {
    let pool = match crate::job_runner::build_worker_pool("preflight-thumb", workers) {
        Ok(pool) => pool,
        Err(error) => {
            tracing::warn!("preflight thumbnail pool unavailable: {error}");
            return vec![None; samples.len()];
        }
    };
    pool.install(|| {
        samples
            .par_iter()
            .enumerate()
            .map(|(index, sample)| write_thumb(dir, index, sample))
            .collect()
    })
}

fn write_thumb(dir: &Path, index: usize, sample: &DumpedSample) -> Option<String> {
    let raw_path = Path::new(&sample.raw_path);
    let stem = raw_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "sample".to_string());
    let relative = format!("{THUMB_DIR}/{index:03}_{stem}.jpg");
    let pixels = match resolve(PreviewSource::new(raw_path), PreviewPurpose::Grid) {
        Ok(pixels) => pixels,
        Err(error) => {
            tracing::warn!("preflight thumb '{}' unavailable: {error}", sample.raw_path);
            return None;
        }
    };
    let image = match pixels {
        PreviewPixels::DynamicImage(image) => image,
        // A store-less source never returns encoded bytes; nothing to decode.
        PreviewPixels::Encoded { .. } => return None,
    };
    match image.to_rgb8().save(dir.join(&relative)) {
        Ok(()) => Some(relative),
        Err(error) => {
            tracing::warn!("preflight thumb write failed for '{relative}': {error}");
            None
        }
    }
}
