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

use super::ProducedClickMask;
use crate::mask_orientation::{to_sensor_frame, upright_rgb};
use crate::raster_store::RasterStore;
use redlnx_ml::{ClickSegmenter, SamPrompt};

/// Run the click-select model on one photo's preview RGB and bind the selected
/// raster to the exact user-mask id. Exact-id binding refines the editorial kind
/// fallback without creating a second render channel. `rgb` and `prompt`
/// (normalized) are in the sensor frame; the model sees both turned upright
/// by `orientation` (EXIF).
#[allow(clippy::too_many_arguments)] // the producer seam: model, image, orientation, prompt, binding
pub fn produce_click_selection(
    segmenter: &ClickSegmenter,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    prompt: &SamPrompt,
    mask_id: &str,
    store: &RasterStore,
) -> Result<ProducedClickMask, String> {
    if mask_id.trim().is_empty() {
        return Err("click selection mask id cannot be empty".to_string());
    }
    let t_infer = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let upright_prompt = upright_prompt(prompt, orientation);
    // The whole base's pass alone: ZIM's edge tiles re-encode the base tile by
    // tile, 35-60 s per new photo on a Radeon 780M or its CPU against about
    // 2 s for the whole pass, too slow for a click until they are optimised.
    let mut selection = segmenter
        .select_coarse(
            &upright.bytes,
            upright.width,
            upright.height,
            &upright_prompt,
        )
        .map_err(|error| format!("{} inference failed: {error}", segmenter.name()))?;
    drop(upright);
    to_sensor_frame(
        &mut selection.weights,
        &mut selection.width,
        &mut selection.height,
        orientation,
    );
    let inference_ms = t_infer.elapsed().as_millis() as u64;
    if segmenter.execution_provider() == "CPU" && !redlnx_ml::cpu_is_the_plan() {
        return Err(format!(
            "{} execution provider downgraded to CPU; refusing to bind a silently degraded \
             click mask",
            segmenter.name()
        ));
    }
    let over_half = selection
        .weights
        .iter()
        .filter(|weight| **weight > 0.5)
        .count();
    let coverage = over_half as f32 / selection.weights.len().max(1) as f32;

    let t_upload = std::time::Instant::now();
    // Snapped to the 8-bit grid the collateral asset stores BEFORE the upload,
    // so the content address the sidecar will reference is the one a reopen
    // reproduces (see `mask_asset`). A click selection is the one raster family
    // that outlives its session.
    let raster = store.upload(
        selection.width,
        selection.height,
        crate::mask_asset::quantize(selection.weights),
    );
    store.bind_mask(mask_id, raster.clone());
    store.require_exact_mask(mask_id);
    let upload_ms = t_upload.elapsed().as_millis() as u64;

    Ok(ProducedClickMask {
        raster,
        raster_width: selection.width,
        raster_height: selection.height,
        coverage,
        predicted_iou: selection.predicted_iou,
        inference_ms,
        upload_ms,
    })
}

/// What a click at `prompt` would select, at most `max_side` pixels on the
/// long side, upright: the first pass on the same upright image
/// [`produce_click_selection`] encodes, so a hover and the click after it
/// share one embedding. `None` for a model without a cheap first pass.
pub fn preview_click_selection(
    segmenter: &ClickSegmenter,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    prompt: &SamPrompt,
    max_side: u32,
) -> Result<Option<redlnx_ml::ClickSelectionMap>, String> {
    let ClickSegmenter::Zim(zim) = segmenter else {
        return Ok(None);
    };
    let upright = upright_rgb(rgb, width, height, orientation);
    zim.preview(
        &upright.bytes,
        upright.width,
        upright.height,
        &upright_prompt(prompt, orientation),
        max_side,
    )
    .map(Some)
    .map_err(|error| error.to_string())
}

/// `prompt` (normalized, sensor frame) turned upright by `orientation`.
fn upright_prompt(prompt: &SamPrompt, orientation: u16) -> SamPrompt {
    use redlnx_common::sensor_geometry::sensor_to_oriented;
    SamPrompt {
        points: prompt
            .points
            .iter()
            .map(|point| {
                let (x, y) = sensor_to_oriented(point.x, point.y, orientation);
                redlnx_ml::SamPromptPoint { x, y, ..*point }
            })
            .collect(),
        selection_box: prompt.selection_box.map(|corners| {
            let (x0, y0) = sensor_to_oriented(corners.left, corners.top, orientation);
            let (x1, y1) = sensor_to_oriented(corners.right, corners.bottom, orientation);
            redlnx_ml::SamPromptBox {
                left: x0.min(x1),
                top: y0.min(y1),
                right: x0.max(x1),
                bottom: y0.max(y1),
            }
        }),
    }
}
