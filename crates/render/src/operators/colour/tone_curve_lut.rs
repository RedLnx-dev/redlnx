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
// Sampled LUT transport for the unified tonescale-J kernel
// (`tone_curve_unified.rs`): `parametric_tonescale` is sampled once per render
// and interpolated per pixel. The kernel math lives in that file.
//
// Monotonicity: the overlapping region bands can dip on extreme multi-lever
// combinations, so `SampledToneLut::build` clamps each display node to its
// predecessor (cumulative max): a plateau instead of an inversion.
//
// The LUT exists for speed: one `sqrt` + lerp per pixel instead of the `powf`
// pair (`tonescale_fwd` + `redlnx_mid_lift`), with sub-JND interpolation error.
// The kernel itself is validated against its oracle golden (~1e-5 rel).
//
// Neutral levers build no LUT: `eval` calls the scalar kernel, bit-identical to
// the default tonescale-J, so an untouched curve renders byte-for-byte as before
// the unified curve engages and the preview/export canary stays exact.

use super::tone_curve_unified::{ToneCurveParams, parametric_tonescale};

/// LUT sample count. The build is `LUT_N` scalar evals per render
/// (microseconds). 8192 sqrt-spaced samples put ~430 bins on the shadow band
/// [0, mid-grey], keeping interpolation error under a JND.
const LUT_N: usize = 8192;

/// Scene-linear domain cap, +6 EV over scene-white. Above it the tonescale is
/// within ~1 nit of display white (scene 64 → 99.4 nits, scene 1e6 → 100.6), so
/// clamping to the top sample costs a sub-nit error; a higher cap would thin the
/// sqrt index in the shadows.
const SCENE_MAX: f32 = 64.0;

/// sqrt index: denser near black, where the curve is steep.
/// `g = sqrt(linear/SCENE_MAX)`, inverted at build time as `linear = g²·SCENE_MAX`.
#[inline]
fn scene_to_g(linear: f32) -> f32 {
    (linear / SCENE_MAX).clamp(0.0, 1.0).sqrt()
}

/// Scene-linear → display LUT, built once per render for active levers. Stores
/// the display luminance and the path-to-white reference (`ptw`, the un-lifted
/// base curve), both sampled from the raw kernel; `disp` is then made monotone.
struct SampledToneLut {
    disp: Vec<f32>, // display nits, projected monotone after sampling
    ptw: Vec<f32>,  // path-to-white reference nits
}

impl SampledToneLut {
    fn build(params: &ToneCurveParams, mid_lift: bool) -> Self {
        let mut disp = Vec::with_capacity(LUT_N + 1);
        let mut ptw = Vec::with_capacity(LUT_N + 1);
        for i in 0..=LUT_N {
            let g = i as f32 / LUT_N as f32;
            let linear = g * g * SCENE_MAX; // inverse of `scene_to_g`
            let o = parametric_tonescale(linear, params, mid_lift);
            disp.push(o.display_nits);
            ptw.push(o.ptw_nits);
        }
        // Monotone projection (cumulative max). Only extreme multi-lever
        // combinations dip; lever authority is capped by the slider range, not in the
        // band shapes. `ptw` is the unshaped base curve, always monotone.
        for i in 1..disp.len() {
            if disp[i] < disp[i - 1] {
                disp[i] = disp[i - 1];
            }
        }
        Self { disp, ptw }
    }

    #[inline]
    fn sample(&self, linear: f32) -> (f32, f32) {
        let f = scene_to_g(linear) * LUT_N as f32;
        let idx = (f as usize).min(LUT_N - 1);
        let frac = f - idx as f32;
        let d = self.disp[idx] + frac * (self.disp[idx + 1] - self.disp[idx]);
        let p = self.ptw[idx] + frac * (self.ptw[idx + 1] - self.ptw[idx]);
        (d, p)
    }
}

/// The render-time tonescale-J evaluator the CAM ODT transport calls per pixel.
/// Built once per render from the six levers. Neutral: exact scalar kernel, no
/// LUT. Active: the sampled, monotone-projected LUT.
pub struct UnifiedToneCurve {
    rendered_source: bool,
    params: ToneCurveParams,
    mid_lift: bool,
    lut: Option<SampledToneLut>,
}

impl UnifiedToneCurve {
    /// Build for one render. `mid_lift` mirrors `cam_odt::OdtTuning.mid_lift`
    /// (`true` = RedLnx mid lift). Neutral params skip the LUT.
    pub fn build(params: &ToneCurveParams, mid_lift: bool) -> Self {
        let lut = if *params == ToneCurveParams::NEUTRAL {
            None
        } else {
            Some(SampledToneLut::build(params, mid_lift))
        };
        Self {
            rendered_source: false,
            params: *params,
            mid_lift,
            lut,
        }
    }

    /// `(display_nits, ptw_nits)` at one scene-linear luminance. Neutral → exact
    /// scalar kernel; active → interpolation of the projected LUT.
    #[inline]
    pub fn eval(&self, scene_linear: f32) -> (f32, f32) {
        match &self.lut {
            None => {
                let o = parametric_tonescale(scene_linear, &self.params, self.mid_lift);
                (o.display_nits, o.ptw_nits)
            }
            Some(lut) => lut.sample(scene_linear),
        }
    }

    /// Select the direct output transform for authoritative rendered RGB inputs.
    pub fn with_rendered_source(mut self, rendered: bool) -> Self {
        self.rendered_source = rendered;
        self
    }

    pub(crate) fn rendered_precurve(&self) -> Option<[f32; 2]> {
        self.rendered_source
            .then_some([self.params.exposure_ev, self.params.contrast])
    }

    /// True on the neutral fast-path (no LUT): the curve is bit-identical to the
    /// default tonescale-J, which keeps the canary/baseline exact.
    #[inline]
    pub fn is_neutral(&self) -> bool {
        self.lut.is_none()
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn gpu_samples(&self) -> Vec<[f32; 2]> {
        match &self.lut {
            Some(lut) => lut
                .disp
                .iter()
                .zip(&lut.ptw)
                .map(|(&display, &ptw)| [display, ptw])
                .collect(),
            None => (0..=LUT_N)
                .map(|i| {
                    let g = i as f32 / LUT_N as f32;
                    let (display, ptw) = self.eval(g * g * SCENE_MAX);
                    [display, ptw]
                })
                .collect(),
        }
    }
}
