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
// The colour difference the solve minimises and the residual reports: CIE94
// (graphic arts weights) on CIELAB of the scene-linear colour after Exposure,
// the working space's white as reference white. Chroma and hue differences of
// a colourful sample weigh less, as they show less: an even weighting would
// trade the many pale colours of a photo for a few saturated ones.

use std::sync::OnceLock;

use crate::operators::colour::hsl_equalizer::rgb_to_xyz;

/// The working space's white in XYZ: its matrix applied to (1, 1, 1).
fn white() -> &'static [f32; 3] {
    static WHITE: OnceLock<[f32; 3]> = OnceLock::new();
    WHITE.get_or_init(|| rgb_to_xyz().map(|row| row.iter().sum()))
}

fn f(t: f32) -> f32 {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    if t > EPSILON {
        t.cbrt()
    } else {
        (KAPPA * t + 16.0) / 116.0
    }
}

/// CIELAB of linear Rec.2020 colours.
pub(super) fn lab(picture: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let (m, w) = (rgb_to_xyz(), white());
    picture
        .iter()
        .map(|rgb| {
            let xyz: [f32; 3] =
                std::array::from_fn(|r| m[r][0] * rgb[0] + m[r][1] * rgb[1] + m[r][2] * rgb[2]);
            let [fx, fy, fz] = std::array::from_fn(|c| f(xyz[c] / w[c]));
            [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
        })
        .collect()
}

/// Lightness, chroma and hue differences of `got` from `reference`, each over
/// its CIE94 weight: their squares add up to ΔE94 squared.
pub(super) fn components(reference: [f32; 3], got: [f32; 3]) -> [f32; 3] {
    let chroma = reference[1].hypot(reference[2]);
    let delta_chroma = got[1].hypot(got[2]) - chroma;
    let (da, db) = (got[1] - reference[1], got[2] - reference[2]);
    let hue_squared = (da * da + db * db - delta_chroma * delta_chroma).max(0.0);
    // The hue difference takes the sign of the turn from reference to got.
    let turn = reference[1] * got[2] - reference[2] * got[1];
    let delta_hue = hue_squared.sqrt().copysign(turn);
    [
        got[0] - reference[0],
        delta_chroma / (1.0 + 0.045 * chroma),
        delta_hue / (1.0 + 0.015 * chroma),
    ]
}

pub(super) fn distance(reference: [f32; 3], got: [f32; 3]) -> f32 {
    let [l, c, h] = components(reference, got);
    (l * l + c * c + h * h).sqrt()
}
