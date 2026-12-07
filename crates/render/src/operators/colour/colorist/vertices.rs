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
// Where each of the six colours goes: the displacement of its vertex of the
// AP1 cube.

use super::density;
use crate::color::{AP1_TO_LIN_REC2020, LUMA_B, LUMA_G, LUMA_R};

/// The chromatic vertices of the AP1 cube in hue order R, Y, G, C, B, M: the
/// primaries and secondaries of ACES AP1.
pub(crate) const VERTICES: [[f32; 3]; 6] = [
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 1.0, 1.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
];

/// The weights of the working space's Rec.2020 luminance read on an AP1
/// pixel: the luminance the rest of the chain sees once the pixel is back in
/// Rec.2020. They sum to one, as the AP1 white is the working white.
pub(crate) fn luminance_weights() -> [f32; 3] {
    std::array::from_fn(|j| {
        LUMA_R * AP1_TO_LIN_REC2020[0][j]
            + LUMA_G * AP1_TO_LIN_REC2020[1][j]
            + LUMA_B * AP1_TO_LIN_REC2020[2][j]
    })
}

/// Rec.2020 luminance of an AP1 pixel.
pub(super) fn luminance(c: [f32; 3]) -> f32 {
    let [r, g, b] = luminance_weights();
    r * c[0] + g * c[1] + b * c[2]
}

/// Rodrigues rotation about the unit grey axis.
fn rotate_about_grey(v: [f32; 3], angle: f32) -> [f32; 3] {
    let (sin, cos) = angle.sin_cos();
    let k = 1.0 / 3f32.sqrt();
    let along = (v[0] + v[1] + v[2]) / 3.0;
    let cross = [k * (v[2] - v[1]), k * (v[0] - v[2]), k * (v[1] - v[0])];
    std::array::from_fn(|c| v[c] * cos + cross[c] * sin + along * (1.0 - cos))
}

/// The moved vertex minus the original one, in AP1, for a hue turn in degrees
/// and a saturation and density as fractions. Saturation scales the distance
/// from the vertex's luminance; the hue turn is followed by a shift along the
/// grey axis that gives the luminance back, since a turn about the grey axis
/// keeps the channel mean, not the luminance. Hue and saturation therefore
/// keep the vertex's luminance; density then takes the same light from each
/// of its channels.
pub(super) fn displacement(index: usize, hue: f32, saturation: f32, density: f32) -> [f32; 3] {
    let base = VERTICES[index];
    let y = luminance(base);
    let saturated = base.map(|c| y + (c - y) * (1.0 + saturation));
    let turned = rotate_about_grey(saturated, hue.to_radians());
    let lift = y - luminance(turned);
    let moved = turned.map(|c| c + lift);
    let taken = density::shift(moved, density);
    std::array::from_fn(|c| moved[c] - taken - base[c])
}
