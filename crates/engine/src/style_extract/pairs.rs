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
// Per-image (neutral, target) pixel pairs for the LUT fit (lut_fit), in its
// domain: display-linear sRGB [0,1].
//   neutral = the RedLnx render of the raw with neutral adjustments (post
//             tone-map + output transform, where the runtime LUT applies);
//   target  = the same raw rendered through the XMP, or the finished JPEG
//             decoded + linearised.
//
// The two sides must be pixel-aligned. Same-frame renders share demosaic +
// downscale (PreviewBase), so XMP targets align unless the XMP crops or
// warps; then the dims differ and the image is skipped, never re-aligned. A
// JPEG target must match the neutral's aspect within ASPECT_TOLERANCE or it
// is skipped too.

use std::path::{Path, PathBuf};

use image::DynamicImage;
use redlnx_common::DevelopSettings;
use redlnx_core::RawProcessor;
use redlnx_render::color::srgb_decode;
use redlnx_render::{LinearImage, RenderContext, prepare_fast_preview_base, render_from_base};
use redlnx_xmp::parse_xmp;

use super::lut_fit::{PixelPair, clamp01};

/// Relative aspect-ratio mismatch beyond which a JPEG target counts as
/// cropped/rotated and is skipped. 1% absorbs thumbnail scaling rounding,
/// not real crops.
pub const ASPECT_TOLERANCE: f32 = 0.01;

/// Where an image's edited target comes from. XMP wins over a sibling
/// JPEG: a same-frame render is pixel-aligned by construction, the
/// JPEG only by aspect heuristic.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetSource {
    /// Render the raw through this sidecar's adjustments.
    Xmp(PathBuf),
    /// Decode this finished JPEG as the target.
    Jpeg(PathBuf),
}

/// Locate the target source next to `raw`: its XMP sidecar if present,
/// else a same-stem .jpg/.jpeg sibling (case-insensitive extensions).
pub fn find_target_source(raw: &Path) -> Option<TargetSource> {
    let xmp = redlnx_core::files::get_xmp_path(raw);
    if xmp.exists() {
        return Some(TargetSource::Xmp(xmp));
    }
    for ext in ["jpg", "JPG", "jpeg", "JPEG"] {
        let jpeg = raw.with_extension(ext);
        if jpeg.exists() {
            return Some(TargetSource::Jpeg(jpeg));
        }
    }
    None
}

/// Pixel-aligned pairs from two same-geometry renders of one frame.
/// `None` when the dimensions differ (the XMP cropped/warped — skip).
pub fn pairs_from_renders(neutral: &LinearImage, target: &LinearImage) -> Option<Vec<PixelPair>> {
    if neutral.width != target.width
        || neutral.height != target.height
        || neutral.pixels.len() != target.pixels.len()
    {
        return None;
    }
    Some(
        neutral
            .pixels
            .iter()
            .zip(&target.pixels)
            .map(|(n, t)| (clamp01(*n), clamp01(*t)))
            .collect(),
    )
}

/// Pairs against a finished-JPEG target: aspect-check against the
/// neutral render, resize to its exact dims, linearise (inverse sRGB
/// OETF — the same ingest as pixels.rs). `None` on aspect mismatch
/// (cropped / differently-rotated JPEG — skip).
pub fn pairs_from_jpeg(neutral: &LinearImage, jpeg: &DynamicImage) -> Option<Vec<PixelPair>> {
    let (w, h) = (neutral.width, neutral.height);
    if w == 0 || h == 0 || jpeg.width() == 0 || jpeg.height() == 0 {
        return None;
    }
    let ar_neutral = w as f32 / h as f32;
    let ar_jpeg = jpeg.width() as f32 / jpeg.height() as f32;
    if (ar_neutral - ar_jpeg).abs() / ar_neutral > ASPECT_TOLERANCE {
        return None;
    }
    let small =
        image::imageops::resize(&jpeg.to_rgb8(), w, h, image::imageops::FilterType::Triangle);
    Some(
        neutral
            .pixels
            .iter()
            .zip(small.pixels())
            .map(|(n, p)| {
                (
                    clamp01(*n),
                    [
                        srgb_decode(p[0] as f32 / 255.0),
                        srgb_decode(p[1] as f32 / 255.0),
                        srgb_decode(p[2] as f32 / 255.0),
                    ],
                )
            })
            .collect(),
    )
}

/// Downscale an sRGB-encoded image to `max_dim` on the long side and
/// linearise it (inverse sRGB OETF), keeping geometry (unlike
/// `pixels::linear_pixels`). Brings the C2 SOOC side into the fit's domain.
pub fn linear_image_from_srgb(img: &DynamicImage, max_dim: u32) -> LinearImage {
    let (w, h) = (img.width(), img.height());
    let scale = (max_dim as f32 / w.max(h).max(1) as f32).min(1.0);
    let (tw, th) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    let small = image::imageops::resize(
        &img.to_rgb8(),
        tw,
        th,
        image::imageops::FilterType::Triangle,
    );
    LinearImage {
        width: tw,
        height: th,
        pixels: small
            .pixels()
            .map(|p| {
                [
                    srgb_decode(p[0] as f32 / 255.0),
                    srgb_decode(p[1] as f32 / 255.0),
                    srgb_decode(p[2] as f32 / 255.0),
                ]
            })
            .collect(),
    }
}

/// Per-pair generation for the C2 (SOOC→edited JPEG) material: both
/// sides decoded + linearised into the fit's display-linear sRGB
/// domain, the edit aspect-checked against the SOOC geometry (crops skip).
/// Returns the linearised edit, which the caller classifies and signs, as
/// [`image_pairs_for_raw`]'s JPEG branch does.
pub fn image_pairs_for_jpeg_pair(
    sooc: &Path,
    edit: &Path,
    max_dim: u32,
) -> Result<(LinearImage, Vec<PixelPair>), PairSkip> {
    let sooc_img = image::open(sooc)
        .map_err(|e| PairSkip::Failed(format!("sooc open {}: {e}", sooc.display())))?;
    let edit_img = image::open(edit)
        .map_err(|e| PairSkip::Failed(format!("edit open {}: {e}", edit.display())))?;
    let neutral = linear_image_from_srgb(&sooc_img, max_dim);
    let pairs = pairs_from_jpeg(&neutral, &edit_img).ok_or(PairSkip::Geometry)?;
    let target = LinearImage {
        width: neutral.width,
        height: neutral.height,
        pixels: pairs.iter().map(|p| p.1).collect(),
    };
    Ok((target, pairs))
}

/// Why a raw produced no pairs; the caller counts these in the skip report.
#[derive(Debug)]
pub enum PairSkip {
    /// No XMP sidecar and no same-stem JPEG next to the raw.
    NoTarget,
    /// Neutral and target are not pixel-aligned (XMP crop/warp, or a
    /// cropped / differently-rotated JPEG); skipped, never aligned.
    Geometry,
    /// Decode / render / parse failure, with the reason.
    Failed(String),
}

/// Per-raw pair generation: one demosaic (`PreviewBase`), then the neutral
/// render and the target: the same base through the XMP's adjustments
/// (pixel-aligned) or the sibling JPEG (aspect-checked). Also returns the
/// target as a `LinearImage`, which the caller classifies and signs.
pub fn image_pairs_for_raw(
    raw: &Path,
    max_dim: u32,
) -> Result<(LinearImage, Vec<PixelPair>), PairSkip> {
    let source = find_target_source(raw).ok_or(PairSkip::NoTarget)?;

    let processor = RawProcessor::new();
    let frame = processor
        .extract_raw_linear_frame(raw)
        .map_err(|e| PairSkip::Failed(format!("decode: {e}")))?;
    let exif = processor.extract_exif_metadata(raw);
    let ctx = RenderContext {
        nr_plan: None,
        nr_model: None,
        source_path: None,
        exif_orientation: exif.orientation,
        iso: exif.iso,
        // Style extraction trains on a neutral-vs-adjusted develop delta; the NR
        // auto-seed is irrelevant to it, so the measured-profile lookup is skipped.
        camera_make: None,
        camera_model: None,
        max_dimension: Some(max_dim),
        denoise: false,
        // Neutral and adjusted share the base: lens correction would cancel.
        lens_profile: None,
        denoise_plane: None,
    };
    let base = prepare_fast_preview_base(&frame, &ctx)
        .map_err(|e| PairSkip::Failed(format!("base render: {e}")))?;
    // The neutral reference must be flat: `AdobeNeutral` maps to
    // `CameraProfileBaseline::Neutral`. The default profile, `AdobeStandard`,
    // is shaped.
    let neutral_adjustments = DevelopSettings {
        camera_profile: redlnx_common::CameraProfile::AdobeNeutral,
        ..Default::default()
    };
    let neutral = render_from_base(&base, &neutral_adjustments)
        .map_err(|e| PairSkip::Failed(format!("neutral render: {e}")))?;

    match source {
        TargetSource::Xmp(path) => {
            let adjustments =
                parse_xmp(&path).map_err(|e| PairSkip::Failed(format!("xmp parse: {e}")))?;
            let target = render_from_base(&base, &adjustments)
                .map_err(|e| PairSkip::Failed(format!("target render: {e}")))?;
            let pairs = pairs_from_renders(&neutral, &target).ok_or(PairSkip::Geometry)?;
            Ok((target, pairs))
        }
        TargetSource::Jpeg(path) => {
            let jpeg = image::open(&path)
                .map_err(|e| PairSkip::Failed(format!("jpeg open {}: {e}", path.display())))?;
            let pairs = pairs_from_jpeg(&neutral, &jpeg).ok_or(PairSkip::Geometry)?;
            // Rebuild the target from the aligned pair targets so signature
            // and classification see what the fit sees.
            let target = LinearImage {
                width: neutral.width,
                height: neutral.height,
                pixels: pairs.iter().map(|p| p.1).collect(),
            };
            Ok((target, pairs))
        }
    }
}

#[cfg(test)]
#[path = "pairs_tests.rs"]
mod tests;
