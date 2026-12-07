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

// SPDX-License-Identifier: GPL-3.0-or-later
//! Working transfer used internally by the local-laplacian curve.

use super::util::{finite_nonnegative, sane_positive};

/// Working transfer used internally by the local-laplacian curve.
///
/// The original C path operates on display-referred Lab L* normalized to
/// [0, 1]. For RAW scene-linear luma, LogScene is usually the better default
/// because local contrast becomes exposure-like instead of absolute
/// linear-light subtraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorkingDomain {
    /// Process ln(1 + Y) / ln(1 + scene_white), then convert back to linear.
    ///
    /// scene_white is the linear luma value that should map to working value
    /// 1.0. Values above it are allowed and remain scene-linear on output.
    LogScene { scene_white: f32 },

    /// Process the cube root of Y, the perceptual lightness scale. Unlike
    /// ln(1 + Y), which stays linear where Y is small, it spreads the shadows,
    /// so structure weighs the same across the tonal range.
    CubeRoot,

    /// Process Y / scene_white directly.
    ///
    /// Use this when the host pipeline already gives you a normalized luma
    /// signal and you want behavior closest to the C implementation.
    Linear { scene_white: f32 },
}

impl Default for WorkingDomain {
    fn default() -> Self {
        Self::LogScene { scene_white: 1.0 }
    }
}

impl WorkingDomain {
    #[inline(always)]
    pub(super) fn encode(self, y: f32) -> f32 {
        let y = finite_nonnegative(y);
        match self {
            Self::Linear { scene_white } => y / sane_positive(scene_white),
            Self::CubeRoot => y.cbrt(),
            Self::LogScene { scene_white } => {
                let denom = sane_positive(scene_white).ln_1p().max(1.0e-12);
                y.ln_1p() / denom
            }
        }
    }

    #[inline(always)]
    pub(super) fn decode(self, x: f32) -> f32 {
        let x = if x.is_finite() { x } else { 0.0 };
        match self {
            // darktable does not clamp the local-laplacian output: the operator
            // over/undershoots by design (that is how it adds local contrast), so a
            // value can land slightly below the input range, and the gradient golden
            // expects it. Non-negativity belongs at the pipeline boundary; only
            // finite-sanitisation here.
            Self::Linear { scene_white } => x * sane_positive(scene_white),
            Self::CubeRoot => x * x * x,
            Self::LogScene { scene_white } => {
                let denom = sane_positive(scene_white).ln_1p().max(1.0e-12);
                // Keep exp bounded so a pathological working value cannot produce
                // an infinity.
                let z = (x * denom).clamp(-80.0, 80.0);
                z.exp_m1()
            }
        }
    }
}
