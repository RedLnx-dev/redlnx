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
// The Colorist settings as the operator reads them: finite and bounded, so no
// stored value can fold the cube, invert a pixel or divide by a zero range.

use redlnx_common::{COLORIST_DEFAULT_RANGE_DEG, ColoristSettings};

/// Narrowest and widest half-width of a colour's hue reach, degrees.
const RANGE_LIMITS_DEG: (f32, f32) = (5.0, 180.0);

pub(super) fn bound(value: f32, low: f32, high: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        0.0
    }
}

/// The settings in their own units, bounded.
pub(crate) fn sanitized(settings: &ColoristSettings) -> ColoristSettings {
    let mut out = *settings;
    for colour in out.colours_mut() {
        colour.hue = bound(colour.hue, -180.0, 180.0);
        colour.saturation = bound(colour.saturation, -100.0, 100.0);
        colour.density = bound(colour.density, -100.0, 100.0);
        colour.range = if colour.range.is_finite() {
            colour.range.clamp(RANGE_LIMITS_DEG.0, RANGE_LIMITS_DEG.1)
        } else {
            COLORIST_DEFAULT_RANGE_DEG
        };
    }
    out.saturation = bound(out.saturation, -100.0, 100.0);
    out.depth = bound(out.depth, 0.0, 100.0);
    out.skin = bound(out.skin, -100.0, 100.0);
    out
}

/// A percent control as the operator's fraction.
pub(super) fn fraction(percent: f32) -> f32 {
    percent / 100.0
}
