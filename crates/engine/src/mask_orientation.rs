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
// Mask models are trained on upright photos, while masks apply BEFORE
// orientation in the render chain: every model producer feeds the model the
// EXIF-oriented RGB and turns its planes back into the sensor frame.

use redlnx_render::operators::orientation::{apply_to_grid, display_dimensions};
use std::borrow::Cow;

pub(crate) struct UprightRgb<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub width: u32,
    pub height: u32,
}

/// The sensor-frame RGB8 `rgb` as the photo is displayed. Borrowed for
/// EXIF 1 or an unknown orientation.
pub(crate) fn upright_rgb(rgb: &[u8], width: u32, height: u32, orientation: u16) -> UprightRgb<'_> {
    if !(2..=8).contains(&orientation) {
        return UprightRgb {
            bytes: Cow::Borrowed(rgb),
            width,
            height,
        };
    }
    let mut pixels: Vec<[u8; 3]> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let (mut w, mut h) = (width, height);
    apply_to_grid(&mut pixels, &mut w, &mut h, orientation);
    debug_assert_eq!((w, h), display_dimensions(width, height, orientation));
    UprightRgb {
        bytes: Cow::Owned(pixels.into_iter().flatten().collect()),
        width: w,
        height: h,
    }
}

/// Turn a plane computed on [`upright_rgb`]'s grid back into the sensor frame.
pub(crate) fn to_sensor_frame(
    weights: &mut Vec<f32>,
    width: &mut u32,
    height: &mut u32,
    orientation: u16,
) {
    // 5 and 7 are transpositions, self-inverse like the flips and 3.
    let inverse = match orientation {
        6 => 8,
        8 => 6,
        other => other,
    };
    apply_to_grid(weights, width, height, inverse);
}
