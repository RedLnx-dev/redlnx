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
use crate::mask_orientation::to_sensor_frame;
use crate::raster_store::RasterStore;
use redlnx_ml::ForegroundMap;

/// Shared upload+bind tail for a resolved subject `ForegroundMap`, whichever
/// producer built it (single-pass coarse/matting or the refined compose),
/// computed upright and bound in the sensor frame.
pub(super) fn bind_subject_from_map(
    mut foreground: ForegroundMap,
    orientation: u16,
    inference_ms: u64,
    guide: Option<&crate::mask_edge_refine::EdgeGuide>,
    store: &RasterStore,
) -> ProducedSubjectMasks {
    use redlnx_render::operators::masks_semantic::{RasterRef, SemanticMaskKind};

    to_sensor_frame(
        &mut foreground.weights,
        &mut foreground.width,
        &mut foreground.height,
        orientation,
    );
    // A subject with no pixel over half has no edge to place.
    if let Some(guide) = guide
        && foreground.weights.iter().any(|weight| *weight > 0.5)
        && let Some(weights) = guide
            .refine(&[RasterRef {
                width: foreground.width,
                height: foreground.height,
                weights: &foreground.weights,
            }])
            .pop()
    {
        let (width, height) = guide.size();
        foreground = ForegroundMap {
            width,
            height,
            weights,
        };
    }

    let over_half = foreground.weights.iter().filter(|w| **w > 0.5).count();
    let subject_coverage = over_half as f32 / foreground.weights.len().max(1) as f32;
    foreground.weights = crate::mask_asset::quantize_u16(foreground.weights);
    let background_weights =
        crate::mask_asset::quantize_u16(foreground.weights.iter().map(|w| 1.0 - w).collect());

    let t_upload = std::time::Instant::now();
    let subject = store.upload(foreground.width, foreground.height, foreground.weights);
    let background = store.upload(foreground.width, foreground.height, background_weights);
    store.bind_kind(SemanticMaskKind::Subject, subject.clone());
    store.bind_kind(SemanticMaskKind::Background, background.clone());
    let upload_ms = t_upload.elapsed().as_millis() as u64;

    ProducedSubjectMasks {
        subject,
        background,
        raster_width: foreground.width,
        raster_height: foreground.height,
        subject_coverage,
        inference_ms,
        upload_ms,
    }
}
