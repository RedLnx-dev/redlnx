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

use super::binding::bind_subject_from_map;
use super::composition::compose_refined_subject;
use super::{ProducedSubjectMasks, SUBJECT_PRODUCER_CANCELLED};
use crate::mask_orientation::upright_rgb;
use crate::raster_store::RasterStore;
use redlnx_ml::{ForegroundSegmenter, LightMattingSegmenter, prepare_birefnet_input};

/// Run BOTH the coarse and matting BiRefNet passes on the same preview RGB
/// and bind the composed result — see [`crate::mask_producer::compose_refined_subject`] for why a
/// single matting pass dithers the subject interior on skin/limbs.
pub fn produce_subject_refined<C: ForegroundSegmenter, M: ForegroundSegmenter>(
    coarse: &C,
    matting: &M,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
) -> Result<ProducedSubjectMasks, String> {
    produce_subject_refined_with_cancel(
        coarse,
        matting,
        rgb,
        width,
        height,
        orientation,
        store,
        || false,
    )
}

/// Cancellable twin used by the interactive app. ONNX kernels themselves are
/// not preemptible, but the seam between coarse and matting is: closing the
/// photo or removing the mask after pass one avoids the second expensive pass.
#[allow(clippy::too_many_arguments)] // the producer seam: models, image, orientation, store, cancel
pub fn produce_subject_refined_with_cancel<
    C: ForegroundSegmenter,
    M: ForegroundSegmenter,
    F: Fn() -> bool,
>(
    coarse: &C,
    matting: &M,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
    is_cancelled: F,
) -> Result<ProducedSubjectMasks, String> {
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let t_infer = std::time::Instant::now();
    let t_prepare = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let prepared = prepare_birefnet_input(&upright.bytes, upright.width, upright.height)
        .map_err(|e| format!("BiRefNet preprocessing failed: {e}"))?;
    let prepare_ms = t_prepare.elapsed().as_millis() as u64;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }

    let t_coarse = std::time::Instant::now();
    // The dynamic coarse graph takes 512: it prepares its own input, and its
    // map is brought to the matting geometry before the two compose.
    let coarse_map = if coarse.input_size() == matting.input_size() {
        coarse.predict_prepared(&prepared)
    } else {
        coarse.predict_foreground(&upright.bytes, upright.width, upright.height)
    }
    .map_err(|e| format!("coarse BiRefNet inference failed: {e}"))?;
    let coarse_ms = t_coarse.elapsed().as_millis() as u64;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }

    let t_matting = std::time::Instant::now();
    let matting_map = matting
        .predict_prepared(&prepared)
        .map_err(|e| format!("matting BiRefNet inference failed: {e}"))?;
    let matting_ms = t_matting.elapsed().as_millis() as u64;
    let inference_ms = t_infer.elapsed().as_millis() as u64;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }

    let t_compose = std::time::Instant::now();
    let coarse_map =
        if (coarse_map.width, coarse_map.height) == (matting_map.width, matting_map.height) {
            coarse_map
        } else {
            coarse_map.resampled(matting_map.width, matting_map.height)
        };
    let composed = compose_refined_subject(&coarse_map, &matting_map)?;
    redlnx_common::trace_event!(
        "birefnet_refined_subject_stages",
        "prepare_ms={} coarse_ms={} matting_ms={} compose_ms={} coarse_provider={} matting_provider={}",
        prepare_ms,
        coarse_ms,
        matting_ms,
        t_compose.elapsed().as_millis() as u64,
        redlnx_common::trace::quoted(&(coarse.execution_provider()).to_string()),
        redlnx_common::trace::quoted(&(matting.execution_provider()).to_string())
    );
    Ok(bind_subject_from_map(
        composed,
        orientation,
        inference_ms,
        None,
        store,
    ))
}

/// LIGHT-tier twin of [`crate::mask_producer::produce_subject_refined_with_cancel`]: the matting
/// pass runs a light model (RVM / MODNet) whose preprocessing geometry is its
/// own, so the two maps land on different grids — the light alpha is
/// resampled onto the coarse map's letterboxed grid before
/// [`crate::mask_producer::compose_refined_subject`]. Without a coarse segmenter the light alpha
/// binds full-frame, the same fallback shape the quality tier uses.
#[allow(clippy::too_many_arguments)] // the producer seam: models, image, orientation, store, cancel
pub fn produce_subject_light_with_cancel<
    C: ForegroundSegmenter,
    L: LightMattingSegmenter,
    F: Fn() -> bool,
>(
    coarse: Option<&C>,
    light: &L,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
    is_cancelled: F,
) -> Result<ProducedSubjectMasks, String> {
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let t_infer = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let (rgb, width, height) = (&upright.bytes[..], upright.width, upright.height);
    let coarse_map = match coarse {
        Some(coarse) => {
            let t_coarse = std::time::Instant::now();
            let map = coarse
                .predict_foreground(rgb, width, height)
                .map_err(|e| format!("coarse BiRefNet inference failed: {e}"))?;
            Some((map, t_coarse.elapsed().as_millis() as u64))
        }
        None => None,
    };
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }

    let t_light = std::time::Instant::now();
    let light_map = light
        .predict_alpha(rgb, width, height)
        .map_err(|e| format!("light matting inference failed: {e}"))?;
    let light_ms = t_light.elapsed().as_millis() as u64;
    let inference_ms = t_infer.elapsed().as_millis() as u64;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }

    let (composed, coarse_ms) = match coarse_map {
        Some((coarse_map, coarse_ms)) => {
            // At the finer of the two maps: a 512 coarse graph would take the
            // light matting's hair down to its own grid.
            let (width, height) = (
                coarse_map.width.max(light_map.width),
                coarse_map.height.max(light_map.height),
            );
            (
                compose_refined_subject(
                    &coarse_map.resampled(width, height),
                    &light_map.resampled(width, height),
                )?,
                coarse_ms,
            )
        }
        None => (light_map, 0),
    };
    redlnx_common::trace_event!(
        "light_tier_subject_stages",
        "coarse_ms={} light_ms={} coarse_provider={} light_provider={}",
        coarse_ms,
        light_ms,
        coarse.map(|c| c.execution_provider()).unwrap_or_default(),
        redlnx_common::trace::quoted(&(light.execution_provider()).to_string())
    );
    Ok(bind_subject_from_map(
        composed,
        orientation,
        inference_ms,
        None,
        store,
    ))
}
