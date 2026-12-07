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

use rayon::prelude::*;
use redlnx_common::utils::smoothstep;

use crate::operators::masks_semantic::{RasterRef, semantic_weight_map};

pub fn depth_range_weight_map(
    width: u32,
    height: u32,
    raster: RasterRef<'_>,
    near: f32,
    far: f32,
    feather: f32,
) -> Vec<f32> {
    let low = near.min(far).clamp(0.0, 1.0);
    let high = near.max(far).clamp(0.0, 1.0);
    let feather = feather.clamp(0.0, 1.0);
    semantic_weight_map(width, height, raster, 100.0, false)
        .into_par_iter()
        .map(|depth| soft_depth_band(depth, low, high, feather))
        .collect()
}

fn soft_depth_band(depth: f32, low: f32, high: f32, feather: f32) -> f32 {
    if depth < low {
        if feather == 0.0 {
            0.0
        } else {
            smoothstep(0.0, 1.0, (depth - (low - feather)) / feather)
        }
    } else if depth <= high {
        1.0
    } else if feather == 0.0 {
        0.0
    } else {
        1.0 - smoothstep(0.0, 1.0, (depth - high) / feather)
    }
}
