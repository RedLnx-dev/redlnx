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

use crate::mask_distance::squared_distance_to_background;
use redlnx_common::utils::smoothstep;
use redlnx_ml::ForegroundMap;

const MATTING_SUPPORT_THRESHOLD: f32 = 0.02;
const COARSE_SUPPORT_THRESHOLD: f32 = 0.5;
const INTERIOR_BLEND_START: f32 = 3.0;
const INTERIOR_SOLID_RADIUS: f32 = 12.0;
/// Where the interior fill is allowed to act, read off the matting value
/// itself. Below `LOW` the matting states a real intermediate coverage (hair
/// between strands) and is left alone; from `HIGH` up the pixel is opaque and
/// the fill applies in full, ramping in between.
/// Measured on the two reference frames: 94.3% (curls) and 99.4% (skin and
/// fabric) of the deep interior sits at or above 0.90, and the dither the fill
/// exists to kill lives almost entirely in [0.99, 1.0].
const INTERIOR_FILL_GATE_LOW: f32 = 0.60;
const INTERIOR_FILL_GATE_HIGH: f32 = 0.90;

/// Refine the matting foreground map with the coarse (general BiRefNet)
/// foreground map. The union of both maps locates the subject, including
/// broad regions found only by matting. Exact Euclidean distance from that
/// support's boundary produces a continuous trimap: matting remains untouched
/// on thin structures and the outer edge, while broad opaque interiors ease
/// smoothly to solid so skin, fabric and limb texture cannot dither the alpha.
///
/// Distance alone does not mark the interior: curly hair is one blob of
/// support, since the matting reads above the support threshold between the
/// locks too, and would flatten to one silhouette. The fill is therefore gated
/// on the matting value as well: it only finishes a pixel the matting already
/// calls opaque, in full from [`INTERIOR_FILL_GATE_HIGH`].
///
/// Both maps must share the same letterbox geometry (same preprocessing on
/// the same source image): true by construction for the two BiRefNet passes
/// on the same preview RGB, and checked.
pub fn compose_refined_subject(
    coarse: &ForegroundMap,
    matting: &ForegroundMap,
) -> Result<ForegroundMap, String> {
    let coarse_len = validate_foreground_map(coarse, "coarse")?;
    let matting_len = validate_foreground_map(matting, "matting")?;
    if coarse.width != matting.width || coarse.height != matting.height || coarse_len != matting_len
    {
        return Err(format!(
            "coarse/matting foreground size mismatch: {}x{} vs {}x{}",
            coarse.width, coarse.height, matting.width, matting.height
        ));
    }

    let width = coarse.width as usize;
    let height = coarse.height as usize;
    let support = coarse
        .weights
        .iter()
        .zip(matting.weights.iter())
        .map(|(coarse_weight, matting_weight)| {
            *coarse_weight > COARSE_SUPPORT_THRESHOLD || *matting_weight > MATTING_SUPPORT_THRESHOLD
        })
        .collect::<Vec<_>>();
    let distance_to_background = squared_distance_to_background(&support, width, height);
    let weights = matting
        .weights
        .iter()
        .zip(distance_to_background)
        .map(|(matting_weight, distance_squared)| {
            let matting_weight = matting_weight.clamp(0.0, 1.0);
            let interior_mix = smoothstep(
                INTERIOR_BLEND_START,
                INTERIOR_SOLID_RADIUS,
                distance_squared.sqrt(),
            );
            let opacity_gate = smoothstep(
                INTERIOR_FILL_GATE_LOW,
                INTERIOR_FILL_GATE_HIGH,
                matting_weight,
            );
            matting_weight + (1.0 - matting_weight) * interior_mix * opacity_gate
        })
        .collect();

    Ok(ForegroundMap {
        width: coarse.width,
        height: coarse.height,
        weights,
    })
}

fn validate_foreground_map(map: &ForegroundMap, label: &str) -> Result<usize, String> {
    let expected = (map.width as usize)
        .checked_mul(map.height as usize)
        .ok_or_else(|| format!("{label} foreground dimensions overflow"))?;
    if map.weights.len() != expected {
        return Err(format!(
            "{label} foreground buffer mismatch: {} weights for {}x{}",
            map.weights.len(),
            map.width,
            map.height
        ));
    }
    Ok(expected)
}
