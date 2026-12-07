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
// Set-match statistics tap: read the scene-linear buffer at the
// pre-CAM-ODT / post-tonal-edit point of the render pipeline, downsample it
// deterministically to the oracle's working size (max side 384) and reduce
// it to [`SetPhotoStats`]. The render path is observed, never altered.
//
// Exposure (oracle contract, engine_model.py): the pipeline applies
// `adj.exposure` on the CAM curve's J-axis, not as a gain on the tapped
// buffer. The oracle models the current state as the exposure-multiplied
// buffer (a global gain commutes with the band model), so the tap applies
// `2^exposure_ev` before reducing.

use redlnx_common::DevelopSettings;
use redlnx_render::pipeline::resize_max_dim;
use redlnx_render::{
    LinearImage, RenderContext, prepare_fast_preview_base_adjusted_cancellable,
    render_post_tonal_from_base,
};

use super::SetPhotoStats;

/// Oracle working size: the Python reference computes every statistic at
/// max side 384; the stats are downsample-stable (gated by test).
pub const STATS_MAX_DIM: u32 = 384;

/// The long side of the base a tap renders: twice the stats' working size.
pub const TAP_BASE_DIM: u32 = STATS_MAX_DIM * 2;

/// Reduce a tapped scene-linear buffer to per-photo set-match statistics:
/// deterministic area/bilinear downsample to [`STATS_MAX_DIM`], the oracle's
/// exposure gain, then the quantile/vectorscope reduction. Same image →
/// byte-identical stats.
pub fn extract_setmatch_stats(
    photo: impl Into<String>,
    image: &LinearImage,
    exposure_ev: f32,
) -> SetPhotoStats {
    let mut small = image.clone();
    resize_max_dim(&mut small, STATS_MAX_DIM);
    stats_from_pixels(photo, &mut small.pixels, exposure_ev)
}

/// Stats without the downsample: the full-resolution reference for
/// [`extract_setmatch_stats`].
pub fn extract_setmatch_stats_full(
    photo: impl Into<String>,
    image: &LinearImage,
    exposure_ev: f32,
) -> SetPhotoStats {
    let mut pixels = image.pixels.clone();
    stats_from_pixels(photo, &mut pixels, exposure_ev)
}

fn stats_from_pixels(
    photo: impl Into<String>,
    pixels: &mut [[f32; 3]],
    exposure_ev: f32,
) -> SetPhotoStats {
    if exposure_ev != 0.0 {
        let gain = exposure_ev.exp2();
        for px in pixels.iter_mut() {
            px[0] *= gain;
            px[1] *= gain;
            px[2] *= gain;
        }
    }
    SetPhotoStats::from_scene_linear(photo.into(), pixels)
}

/// One photo's tap output: the stats plus the as-shot kelvin the WB delta
/// composes around (`SetMatchDelta::apply_to` needs the mired anchor).
#[derive(Debug, Clone)]
pub struct TapReading {
    pub stats: SetPhotoStats,
    /// As-shot CCT from the camera AWB (`RawLinearFrame::as_shot_neutral`);
    /// 6500 when the estimate is degenerate.
    pub as_shot_kelvin: f32,
}

/// Decode the photo, render its current adjustments up to the set-match tap
/// (pre-CAM-ODT, post-tonal) on the develop's fast preview base (the reduced
/// demosaic of its first preview), reduce to stats, plus the WB anchor, from a
/// single decode.
pub fn photo_tap_reading(
    raw_path: &std::path::Path,
    adjustments: &DevelopSettings,
) -> Result<TapReading, String> {
    let processor = redlnx_core::RawProcessor::new();
    let frame = redlnx_render::nonraw::decode_photo_frame(raw_path, None, Default::default())
        .map_err(|error| format!("decode {}: {error}", raw_path.display()))?;
    let exif = processor.extract_exif_metadata(raw_path);
    // The develop corrects the lens before its tonal stages: without the same
    // profile a Z8's vignette moved the EV quantiles by up to 0.39 EV.
    let aspect = frame.width as f64 / frame.height.max(1) as f64;
    let lens_profile = crate::lens_profile::resolve_for_source(
        raw_path,
        &exif,
        aspect,
        adjustments.lens_corrections.profile_override.as_deref(),
    )
    .map(|(_, correction)| correction);
    let ctx = RenderContext {
        exif_orientation: exif.orientation,
        iso: exif.iso,
        camera_make: exif.make.clone(),
        camera_model: exif.model.clone(),
        lens_profile,
        source_path: Some(raw_path.to_path_buf()),
        // The stats reduce to 384 px: a base of twice that reads them within
        // 0.03 EV and 0.01 log2 of the full develop chain's 2048 px render
        // (measured on reference renders).
        max_dimension: Some(TAP_BASE_DIM),
        ..Default::default()
    };
    let (cct, _, _) = frame.as_shot_neutral();
    let render_error = |error| format!("render tap {}: {error}", raw_path.display());
    let base = prepare_fast_preview_base_adjusted_cancellable(&frame, &ctx, adjustments, &|| false)
        .map_err(render_error)?
        .expect("never-abort predicate cannot supersede a base");
    let image = render_post_tonal_from_base(&base, adjustments).map_err(render_error)?;
    Ok(TapReading {
        stats: extract_setmatch_stats(raw_path.display().to_string(), &image, adjustments.exposure),
        as_shot_kelvin: if cct == 0 { 6500.0 } else { cct as f32 },
    })
}

#[cfg(test)]
#[path = "stats_tap_tests.rs"]
mod tests;
