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
// Scalar kernels for the dual-demosaic detail mask — faithful port of
// darktable src/common/math.h (`scharr_gradient` :405-412, `dt_fast_hypotf`
// :391-397 __FAST_MATH__ branch, `dt_fast_expf` :417-431), Copyright (C)
// darktable developers, GPL-3.0-or-later; GPL-3 use from an AGPL-3.0 work is
// licence-compatible (AGPL-3.0 §13). Idea/formula transcription, not a copy.

/// math.h:391-397 — sqrt(x²+y²) without hypotf's overflow guards.
#[inline]
pub fn fast_hypotf(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// math.h:405-412 — Scharr gradient magnitude at `p[idx]` (coeffs 47/255 and
/// 162/255). Caller guarantees the full 3x3 around `idx` is in bounds.
#[inline]
pub fn scharr_gradient(p: &[f32], idx: usize, width: usize) -> f32 {
    let w = width as isize;
    let g = |o: isize| p[(idx as isize + o) as usize];
    let gx = 47.0 / 255.0 * (g(-w - 1) - g(-w + 1) + g(w - 1) - g(w + 1))
        + 162.0 / 255.0 * (g(-1) - g(1));
    let gy = 47.0 / 255.0 * (g(-w - 1) - g(w - 1) + g(-w + 1) - g(w + 1))
        + 162.0 / 255.0 * (g(-w) - g(w));
    fast_hypotf(gx, gy)
}

/// math.h:417-431 — bit-hack expf approximation, meant for [-100, 0]; the
/// int truncation and the `k0 > 0` clamp are required for mask parity.
#[inline]
pub fn fast_expf(x: f32) -> f32 {
    const I1: i32 = 0x3f80_0000;
    const I2: i32 = 0x402d_f854;
    let k0 = (I1 as f32 + x * (I2 - I1) as f32) as i32;
    f32::from_bits(if k0 > 0 { k0 as u32 } else { 0 })
}
