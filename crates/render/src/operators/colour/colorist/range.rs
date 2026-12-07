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
// How much of each colour's move a pixel takes, read on its AP1 channels.
//
// In the sextant R >= G >= B the tetrahedral weights are r - g for red and
// g - b for yellow, that is C (1 - h/60) and C h/60 with C = max - min and h
// the hexagonal hue: two triangles 60 degrees wide scaled by chroma. A colour's
// range is the half-width of its triangle. At 60 degrees the weights are the
// tetrahedral ones; narrower, the colour reaches fewer hues; wider, it reaches
// into its neighbours and the two moves add. Weights scale with chroma, so
// greys take no move and exposure scales the move with the pixel. Between a
// colour's centre and its range edge the weight is linear in RGB, so the map
// is piecewise linear: each range edge adds one cut plane through the grey
// axis to the six of the tetrahedra.

/// Hexagonal hue in degrees in [0, 360) and chroma `max - min`; signed RGB
/// is accepted. A grey returns zero chroma and an arbitrary hue.
pub(super) fn hue_chroma(c: [f32; 3]) -> (f32, f32) {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let chroma = max - min;
    if chroma <= 0.0 {
        return (0.0, 0.0);
    }
    let sector = if max == c[0] {
        ((c[1] - c[2]) / chroma).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / chroma + 2.0
    } else {
        (c[0] - c[1]) / chroma + 4.0
    };
    (sector * 60.0, chroma)
}

/// Weight of the colour centred at `centre` degrees with half-width `range`.
pub(super) fn weight(hue: f32, chroma: f32, centre: f32, range: f32) -> f32 {
    let distance = (hue - centre).rem_euclid(360.0);
    let distance = distance.min(360.0 - distance);
    chroma * (1.0 - distance / range).max(0.0)
}
