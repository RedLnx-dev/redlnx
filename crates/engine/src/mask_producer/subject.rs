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

use super::ProducedSubjectMasks;
use super::binding::bind_subject_from_map;
use crate::mask_orientation::upright_rgb;
use crate::raster_store::RasterStore;
use redlnx_ml::{ForegroundMap, ForegroundSegmenter};

/// Run BiRefNet foreground segmentation on one photo's preview RGB and bind
/// the results as the photo's Subject + Background editorial layers.
///
/// Background is DERIVED, not inferred: the complement `1 - w` of the subject
/// weight map (the BackgroundMask type has no invert control, so the
/// complement is materialized as its own raster). Sky is bound by its own
/// producer, [`crate::mask_producer::produce_sky`].
pub fn produce_subject_background<S: ForegroundSegmenter>(
    segmenter: &S,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
) -> Result<ProducedSubjectMasks, String> {
    produce_subject_placed(segmenter, rgb, width, height, orientation, None, store)
}

/// [`crate::mask_producer::produce_subject_background`] with the subject's edge placed on `frame`,
/// the sensor-frame scene-linear frame `rgb` renders, as the sky's is.
pub fn produce_subject_placed<S: ForegroundSegmenter>(
    segmenter: &S,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    frame: Option<&redlnx_render::LinearImage>,
    store: &RasterStore,
) -> Result<ProducedSubjectMasks, String> {
    let t_infer = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let mut foreground = segmenter
        .predict_foreground(&upright.bytes, upright.width, upright.height)
        .map_err(|e| format!("BiRefNet inference failed: {e}"))?;
    // A graph smaller than the 1024 side the subject was qualified at finds the
    // subject on the whole frame, then draws it again on its own box alone.
    if segmenter.input_size() < redlnx_ml::BIREFNET_INPUT_SIZE
        && let Some(cut) = recut_subject(
            segmenter,
            &upright.bytes,
            upright.width,
            upright.height,
            &foreground,
        )?
    {
        foreground = cut;
    }
    drop(upright);
    let inference_ms = t_infer.elapsed().as_millis() as u64;
    let guide = frame.and_then(crate::mask_edge_refine::EdgeGuide::new);
    Ok(bind_subject_from_map(
        foreground,
        orientation,
        inference_ms,
        guide.as_ref(),
        store,
    ))
}

/// Margin around the subject's box for the second pass: context for the
/// model, and room for an edge the whole-frame pass cut short.
const SUBJECT_BOX_MARGIN: f32 = 0.08;

/// The subject of `whole` (the whole-frame pass over the `upright` RGB8)
/// drawn again on its box alone, at the frame's resolution; empty outside the
/// box. `None` when `whole` holds no subject.
fn recut_subject<S: ForegroundSegmenter>(
    segmenter: &S,
    upright: &[u8],
    width: u32,
    height: u32,
    whole: &ForegroundMap,
) -> Result<Option<ForegroundMap>, String> {
    let Some((x0, y0, x1, y1)) = subject_box(whole, width, height) else {
        return Ok(None);
    };
    let (box_width, box_height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut crop = Vec::with_capacity(box_width * box_height * 3);
    for row in y0 as usize..y1 as usize {
        let start = (row * width as usize + x0 as usize) * 3;
        crop.extend_from_slice(&upright[start..start + box_width * 3]);
    }
    let cut = segmenter
        .predict_foreground(&crop, box_width as u32, box_height as u32)
        .map_err(|e| format!("BiRefNet inference failed on the subject's box: {e}"))?
        .resampled(box_width as u32, box_height as u32);
    let mut weights = vec![0.0_f32; width as usize * height as usize];
    for (row, line) in cut.weights.chunks_exact(box_width).enumerate() {
        let start = (y0 as usize + row) * width as usize + x0 as usize;
        weights[start..start + box_width].copy_from_slice(line);
    }
    Ok(Some(ForegroundMap {
        width,
        height,
        weights,
    }))
}

/// The box of `map`'s pixels over half, in `width x height` frame pixels and
/// grown by [`SUBJECT_BOX_MARGIN`]; `None` when there are none.
fn subject_box(map: &ForegroundMap, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let map_width = map.width.max(1) as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (index, _) in map.weights.iter().enumerate().filter(|(_, w)| **w > 0.5) {
        let (x, y) = (index % map_width, index / map_width);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
    }
    if x0 == usize::MAX {
        return None;
    }
    let scale_x = width as f32 / map_width as f32;
    let scale_y = height as f32 / map.height.max(1) as f32;
    let margin_x = (x1 - x0) as f32 * scale_x * SUBJECT_BOX_MARGIN + scale_x;
    let margin_y = (y1 - y0) as f32 * scale_y * SUBJECT_BOX_MARGIN + scale_y;
    let clamp = |value: f32, limit: u32| value.round().clamp(0.0, limit as f32) as u32;
    let found = (
        clamp(x0 as f32 * scale_x - margin_x, width),
        clamp(y0 as f32 * scale_y - margin_y, height),
        clamp(x1 as f32 * scale_x + margin_x, width),
        clamp(y1 as f32 * scale_y + margin_y, height),
    );
    (found.2 > found.0 && found.3 > found.1).then_some(found)
}
