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
// Depth: darker where the colour is denser, greys untouched. The pixel is
// scaled by `1 - depth g`, with g = min(s / FULL, 1)^2 and s the Oklab C/L of
// the pixel as it enters the tool, so the other moves do not change how much
// Depth a pixel takes. C/L does not change with exposure; hue and the channel
// ratios stay; the darkening grows with the square of perceptual saturation,
// so pale colours (skin, a hazy horizon) move far less than dense ones, at
// every hue alike. A mix of two colours of different saturation is bent. A
// colour's own Density acts first; Depth then scales what it left. Near-white
// highlights carry little colour and barely move; a saturated light source
// darkens like any saturated colour. Black and a pixel of non-positive
// lightness take no Depth, and the factor stays within [1 - depth, 1].

use crate::oklab::linear_rgb_to_oklab;

/// Oklab C/L at which Depth reaches its full amount: the red of a dyed fabric
/// in scene-linear Rec.2020, measured on reference renders.
pub(crate) const FULL_SATURATION: f32 = 0.2;

pub(super) fn apply(moved: [f32; 3], input: [f32; 3], depth: f32) -> [f32; 3] {
    let [lightness, a, b] = linear_rgb_to_oklab(input[0], input[1], input[2]);
    let content = if lightness > 1e-6 {
        (a.hypot(b) / lightness / FULL_SATURATION).min(1.0)
    } else {
        0.0
    };
    moved.map(|c| c * (1.0 - depth * content * content))
}
