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
// The transfer: given a neutral reference and a
// target look signature, build the per-pixel OkLab map that carries a
// neutral-rendered pixel toward the cluster's look. Baking this map over the
// identity lattice (lut.rs) is the 3D LUT.
//
// Two coupled moves, both "delta from neutral":
//
//   1. Tone: a monotone curve on OkLab L mapping the neutral anchors
//      (black_in 0, mid_in, white_in 1) to the cluster's measured tonal
//      anchors (black, mid, white). A single power exponent reproduces the
//      mid, so lifted blacks / exposure / highlight roll all come through.
//      The anchors are robust percentiles of the luma distribution.
//
//   2. Chroma: a per-luma-band affine in (a, b), i.e. per-band Reinhard
//      colour transfer. With the neutral's per-band mean = 0 and std =
//      sigma_ref:
//          out = mean_cluster(L') + in * (std_cluster(L') / sigma_ref)
//      The shift adds the cast / split-tone (band-dependent), the gain scales
//      saturation. Read at the output luma L' so a pixel gets the colour
//      character of the band it tonally lands in.
//
// Limits: a single-power tone curve (no multi-knot spline), per-luma-band
// chroma (no per-hue selectivity), mean+std matching (no optimal transport on
// the (a,b) covariance).

use redlnx_render::oklab::{linear_srgb_to_oklab, oklab_to_linear_srgb};

use super::neutral::NeutralReference;
use super::signature::LookSignature;

/// Monotone OkLab-L tone curve: `black + (white - black) * L^gamma`, with
/// gamma solved so the neutral mid input lands on the cluster mid.
#[derive(Clone, Copy, Debug)]
pub struct ToneCurve {
    black: f32,
    white: f32,
    gamma: f32,
}

impl ToneCurve {
    pub fn fit(neutral: &NeutralReference, sig: &LookSignature) -> Self {
        let black = sig.black;
        let white = sig.white.max(sig.black + 1e-3);
        // gamma: black + (white-black) * mid_in^gamma = mid
        //   => mid_in^gamma = (mid - black) / (white - black)
        let frac = ((sig.mid - black) / (white - black)).clamp(1e-3, 1.0 - 1e-3);
        let mid_in = neutral.mid_in.clamp(1e-3, 1.0 - 1e-3);
        let gamma = (frac.ln() / mid_in.ln()).clamp(0.2, 5.0);
        Self {
            black,
            white,
            gamma,
        }
    }

    #[inline]
    pub fn map(&self, l: f32) -> f32 {
        let t = l.clamp(0.0, 1.0).powf(self.gamma);
        self.black + (self.white - self.black) * t
    }
}

/// Build the per-pixel scene-linear -> scene-linear look map. The returned
/// closure is `Sync` (it owns Copy data), so the bake can run it in parallel.
pub fn look_transform(
    neutral: &NeutralReference,
    sig: &LookSignature,
) -> impl Fn([f32; 3]) -> [f32; 3] + Sync + Send {
    let tone = ToneCurve::fit(neutral, sig);
    let sig = sig.clone(); // owned (Send + Sync) so band_at is reused, not re-derived
    let inv_sigma = 1.0 / neutral.sigma_ref.max(1e-4);

    move |rgb| {
        let lab = linear_srgb_to_oklab(rgb[0], rgb[1], rgb[2]);
        let l_out = tone.map(lab[0]);
        let band = sig.band_at(l_out);
        let a_out = band.mean_a + lab[1] * (band.std_a * inv_sigma);
        let b_out = band.mean_b + lab[2] * (band.std_b * inv_sigma);
        oklab_to_linear_srgb(l_out, a_out, b_out)
    }
}
