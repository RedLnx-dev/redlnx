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
// Anti-banding dither for the terminal presenter.
// Static (no temporal reseed): identical frames dither identically and the
// pattern cannot swim on pan/zoom. Applied in code values after the sRGB OETF,
// the only domain where ±1 DN is what the display shows. Zero mean, under one
// code.
//
// The 8-bit export dithers with the same noise through
// `pipeline::to_output_u8_dithered`.

pub use crate::color::{ign, quantize_dithered};

/// Ordered 8×8 Bayer matrix, normalized to [0,1).
pub const BAYER8: [[f32; 8]; 8] = bayer_table();

const fn bayer_table() -> [[f32; 8]; 8] {
    // Recursive Bayer construction unrolled at compile time.
    let mut m = [[0.0_f32; 8]; 8];
    let mut y = 0;
    while y < 8 {
        let mut x = 0;
        while x < 8 {
            let mut index = 0_u32;
            let mut bit = 0;
            while bit < 3 {
                let bx = (x >> bit) & 1;
                let by = (y >> bit) & 1;
                index |= ((bx ^ by) << bit) | (by << (bit + 3));
                bit += 1;
            }
            m[y as usize][x as usize] = (index as f32 + 0.5) / 64.0;
            x += 1;
        }
        y += 1;
    }
    m
}

/// The noise sample of `mode` at one pixel, in [0,1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DitherMode {
    Off,
    InterleavedGradient,
    OrderedBayer8,
}

impl DitherMode {
    pub fn sample(&self, x: u32, y: u32) -> f32 {
        match self {
            Self::Off => 0.5,
            Self::InterleavedGradient => ign(x, y),
            Self::OrderedBayer8 => BAYER8[(y % 8) as usize][(x % 8) as usize],
        }
    }
}

/// False-contour metrics along one axis of an 8-bit plane: longest constant run,
/// number of level transitions, and transitions against the gradient
/// (reversals, read as contour edges on a ramp).
pub struct ContourMetrics {
    pub max_plateau: usize,
    pub transitions: usize,
    pub reversals: usize,
}

impl ContourMetrics {
    pub fn measure(plane: &[u8]) -> Self {
        let mut max_plateau = 1usize;
        let mut plateau = 1usize;
        let mut transitions = 0usize;
        let mut reversals = 0usize;
        let mut last_delta = 0i32;
        for pair in plane.windows(2) {
            let delta = pair[1] as i32 - pair[0] as i32;
            if delta == 0 {
                plateau += 1;
                continue;
            }
            max_plateau = max_plateau.max(plateau);
            plateau = 1;
            transitions += 1;
            if last_delta != 0 && delta.signum() != last_delta.signum() {
                reversals += 1;
            }
            last_delta = delta;
        }
        max_plateau = max_plateau.max(plateau);
        Self {
            max_plateau,
            transitions,
            reversals,
        }
    }
}
