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
// A colour's Density, adapted from the Film Density DCTL by Paul Dore
// (baldavenger), https://github.com/baldavenger/DCTLs,
// `DCTL_OFX/Film_Density_OFX_DR17.dctl`, GPL-3.0. That tool pulls each
// channel toward a luma by s = 1 / (1 + D), then multiplies the HSV saturation
// by 1 / s. HSV keeps the largest channel, so the two steps together take
// (1 - s)(max - luma) from every channel: the colour darkens, its max - min
// stays, so its saturation rises, and a grey keeps its value. Here the same
// light comes off a colour's moved AP1 vertex, with the tool's default
// equal-weight luma (the channel mean): max - mean is 2/3 of a primary's
// chroma and 1/3 of a secondary's, while a luminance-weighted luma would leave
// Yellow, at 94% of white, almost nothing to take. The Colorist interpolates
// the vertex as its other moves, so a colour's Density reaches the pixels its
// Range gives it, and the AP1 bound replaces the tool's unclamped negatives.
// The tool's luma weights and limiters are not carried.

/// 1 - s at +100: the tool's largest D, 2. The light taken is linear in the
/// control, D = 2x / (3 - 2x) for a fraction x: +50 is D = 0.5. Strongly
/// saturated colours meet the AP1 bound well before +100; pale ones, a sky,
/// use the whole travel.
const FULL: f32 = 2.0 / 3.0;

/// The light Density takes from each channel of `vertex`, for a density
/// fraction in [-1, 1]. Max - mean does not change along the grey axis, so a
/// negative fraction gives back exactly what the same positive one takes.
pub(super) fn shift(vertex: [f32; 3], density: f32) -> f32 {
    let max = vertex[0].max(vertex[1]).max(vertex[2]);
    let mean = (vertex[0] + vertex[1] + vertex[2]) / 3.0;
    FULL * density * (max - mean)
}
