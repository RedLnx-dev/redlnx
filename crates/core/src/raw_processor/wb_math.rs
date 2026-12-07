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

//! Shared white-balance math primitives.
//!
//! The RGB tint estimate here is the legacy channel-balance heuristic. It is
//! intentionally distinct from the Planckian-locus tint model used for
//! camera-neutral estimates in `wb_color`.

/// McCamy's cubic approximation from CIE 1931 chromaticity to CCT in Kelvin.
///
/// Returns `None` at the degenerate epicentre where the denominator vanishes.
pub fn mccamy_cct(x: f32, y: f32) -> Option<f32> {
    let denom = 0.1858 - y;
    if denom.abs() < 1e-9 {
        return None;
    }
    let n = (x - 0.3320) / denom;
    Some(449.0 * n.powi(3) + 3525.0 * n.powi(2) + 6823.3 * n + 5520.33)
}

/// Legacy RGB channel-balance tint heuristic on the `[-100, 100]` scale.
///
/// This is not the Planckian-locus/Delta-v-prime tint model.
/// Normalize by mean intensity so the units do not depend on exposure.
pub fn rgb_tint_estimate(r: f32, g: f32, b: f32) -> f32 {
    let mean = (r + g + b) / 3.0;
    if !mean.is_finite() || mean <= 0.0 {
        return 0.0;
    }
    ((g - (r + b) * 0.5) / mean * 100.0).clamp(-100.0, 100.0)
}
