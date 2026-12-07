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

/// `entry` resampled bilinearly to `width` x `height`, pixel centres to pixel
/// centres.
pub(super) fn resampled_to(
    entry: &crate::raster_store::RasterEntry,
    width: u32,
    height: u32,
) -> Vec<f32> {
    if (entry.width, entry.height) == (width, height) {
        return entry.weights.clone();
    }
    let (sw, sh) = (entry.width as usize, entry.height as usize);
    let mut out = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height {
        let sy = ((y as f32 + 0.5) * sh as f32 / height as f32 - 0.5).clamp(0.0, sh as f32 - 1.0);
        let (y0, fy) = (sy.floor() as usize, sy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..width {
            let sx =
                ((x as f32 + 0.5) * sw as f32 / width as f32 - 0.5).clamp(0.0, sw as f32 - 1.0);
            let (x0, fx) = (sx.floor() as usize, sx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            let row = |r: usize| {
                entry.weights[r * sw + x0] * (1.0 - fx) + entry.weights[r * sw + x1] * fx
            };
            out.push(row(y0) * (1.0 - fy) + row(y1) * fy);
        }
    }
    out
}

/// Whether each pixel lies within `reach` pixels of a pixel of `plane` over
/// 0.5.
pub(super) fn within(plane: &[f32], width: usize, height: usize, reach: f32) -> Vec<bool> {
    let outside: Vec<bool> = plane.iter().map(|weight| *weight <= 0.5).collect();
    squared_distance_to_background(&outside, width, height)
        .into_iter()
        .map(|squared| squared <= reach * reach)
        .collect()
}
