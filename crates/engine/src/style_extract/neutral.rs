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
// The neutral reference the look signature is measured against, so the LUT
// encodes the edit (a delta) rather than the scene's absolute colours.
//
// A neutral RedLnx render is
// grey-balanced with a faithful full-range tone, so the reference is:
//   * chroma: per band, mean (a, b) = 0 (no cast), std = `sigma_ref` (a
//     canonical natural chroma spread).
//   * tone: a faithful full-range curve, median OkLab L at `mid_in`.
//
// Main approximation: without the RAW there is no real neutral render per
// photo, so `sigma_ref` and `mid_in` are canonical constants (set by eye,
// not measured). The transform reproduces the look's shape over an assumed
// neutral base; where a real neutral differs, the look scales approximately.

/// The canonical neutral anchor the look delta is measured against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NeutralReference {
    /// Assumed per-band OkLab chroma std of a neutral render. Saturation gain
    /// in the transform is `cluster_std / sigma_ref`: how much chroma counts
    /// as already present, not added by the look.
    pub sigma_ref: f32,
    /// Assumed median OkLab L of a neutral, full-range render (the tone curve's
    /// mid input anchor). 0.5 = the midpoint of a full-range probe.
    pub mid_in: f32,
}

impl Default for NeutralReference {
    fn default() -> Self {
        // sigma_ref 0.05: a moderate natural OkLab chroma spread (fully
        // saturated sRGB reaches |a|,|b| ~ 0.2-0.3; a neutral scene's spread is
        // far smaller). mid_in 0.5: midpoint of a [0,1] L ramp.
        Self {
            sigma_ref: 0.05,
            mid_in: 0.5,
        }
    }
}

impl NeutralReference {
    /// A deterministic, in-gamut probe whose signature is ~this neutral
    /// reference: a full-range grey ramp (covers the L axis for the tonal
    /// round-trip; pure grey is always in gamut) plus mid-luma chroma rings
    /// of radius matched to `sigma_ref` (so per-band chroma std ~= sigma_ref,
    /// with zero mean since a full ring cancels). Out-of-gamut ring samples
    /// are dropped. Used to verify a baked LUT reproduces a target signature.
    pub fn probe(&self) -> Vec<[f32; 3]> {
        use redlnx_render::oklab::oklab_to_linear_srgb;
        let mut out = Vec::new();

        // Grey ramp: 256 levels over the full L range.
        const RAMP: usize = 256;
        for i in 0..RAMP {
            let l = i as f32 / (RAMP - 1) as f32;
            let g = oklab_to_linear_srgb(l, 0.0, 0.0);
            out.push([
                g[0].clamp(0.0, 1.0),
                g[1].clamp(0.0, 1.0),
                g[2].clamp(0.0, 1.0),
            ]);
        }

        // Chroma rings at a few mid-L levels. A ring of M evenly-spaced angles
        // at radius r has component std = r / sqrt(2); pick r so std == sigma.
        const ANGLES: usize = 24;
        let r = self.sigma_ref * std::f32::consts::SQRT_2;
        for &l in &[0.35f32, 0.45, 0.55, 0.65] {
            for j in 0..ANGLES {
                let theta = j as f32 / ANGLES as f32 * std::f32::consts::TAU;
                let lin = oklab_to_linear_srgb(l, r * theta.cos(), r * theta.sin());
                // Keep only in-gamut samples so a later LUT apply (which clamps
                // its input domain) doesn't distort the measurement.
                if lin.iter().all(|&c| (0.0..=1.0).contains(&c)) {
                    out.push(lin);
                }
            }
        }
        out
    }
}
