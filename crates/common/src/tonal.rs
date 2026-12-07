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

//! Shared tonal model coefficients; algorithms remain in render and engine.

/// Locked per-lever EV bands, least-squares fit to the golden `g_#1`.
/// `BANDS[lever][sign] = [on, p1, p2, out, rp, fp, a, b]`:
///   lever 0=highlights 1=shadows 2=whites 3=blacks ; sign 0=plus(v≥0) 1=minus(v<0).
/// Base shape = `smoothstep_up(ev, on, p1)^rp · raised_cos_down(ev, p2, out)^fp`
/// (compact support `[on, out]`, peak ≈ 1). Amplitude `S(v) = a·v + b·v²`
/// (per sign; `S(0)=0`). Lift vs crush get separate bands because #1's
/// soft-headroom/soft-cap warp the two signs differently.
///
/// Shared f64 coefficients preserve the solver's oracle fixed point. Rendering
/// rounds each coefficient once to f32; golden fixtures independently pin them.
#[rustfmt::skip]
#[allow(clippy::approx_constant, clippy::unreadable_literal)]
pub const BANDS: [[[f64; 8]; 2]; 4] = [
    // highlights: the plus row's rise and amplitude are anchored to the
    // measured reference zone response (`retarget_lr` in the oracle), not the
    // g_#1 fit. The amplitude sits at the output-monotonicity ceiling, past
    // which g·2^EV goes backwards near white. The minus row is the ratified fit;
    // the bounded tail composes below.
    [[-4.06263, -1.37525, -0.443012, 2.34214, 4.58586, 10.9226, 0.588834, -0.025761], [-6.73676, 0.116118, -0.283882, 1.45842, 12.0, 0.310269, 0.609156, 0.05171]],
    // shadows: the plus row is anchored to the measured reference zone
    // response, its fall fitted too, out to the anchor's highest probe (the
    // anchor has probes past the edge here, unlike the top levers). `on` is a
    // contract, not a calibration. The minus row is the g_#1 fit: no reference
    // ladder has a negative Shadows to anchor it to.
    [[-7.97227, -7.92227, -7.92227, -0.9164, 0.55, 1.15056, 1.75117, 0.138253], [-7.79803, -5.2343, -3.84687, -2.17616, 0.638721, 0.565733, 1.0319, 0.327984]],
    // whites: plus row anchored the same way, headroom support out=1.2. The
    // taper above `p2` is not re-fitted: the anchor's highest probe is near
    // EV -0.9, and a free fall would retreat from the tones the lever moves.
    [[-3.69779, -1.66385, -0.6, 1.2, 0.970897, 1.0, 0.144286, 1.0258], [-2.98892, -0.2, -0.6, 1.2, 0.55, 1.0, 0.573456, 0.0352091]],
    // blacks: plus row anchored as shadows, but `out` stops 1.6 EV below the
    // reference's reach, to keep the levers orthogonal: a Blacks band reaching
    // EV -0.4 overlaps Whites and Highlights, and the set-match solver then
    // returns Highlights with the wrong sign on a Highlights-only difference.
    // `fp` sits on its fit floor 0.55: the raised cosine leaves `out` like
    // (out-e)², and its powered slope decays to zero only for fp > 0.5 (C¹).
    [[-14.8553, -8.88094, -3.77907, -2.0, 1.47954, 0.55, 0.65047, 0.0480657], [-14.9447, -5.24, -4.95745, -2.71443, 1.29751, 0.531529, 0.818864, 0.212362]],
];

/// Rendering coefficients, rounded once from the solver precision.
pub const BANDS_F32: [[[f32; 8]; 2]; 4] = {
    let mut result = [[[0.0; 8]; 2]; 4];
    let mut lever = 0;
    while lever < 4 {
        let mut sign = 0;
        while sign < 2 {
            let mut parameter = 0;
            while parameter < 8 {
                result[lever][sign][parameter] = BANDS[lever][sign][parameter] as f32;
                parameter += 1;
            }
            sign += 1;
        }
        lever += 1;
    }
    result
};

/// The band model's scalar kernels and Highlights-minus constants, one source
/// for both precisions: the set-match solver runs them in f64 (the oracle's
/// fixed point), the render in f32 (the precision its goldens pin).
macro_rules! band_kernels {
    ($module:ident, $float:ident) => {
        pub mod $module {
            pub const HIGHLIGHTS_MINUS_TAIL_ON: $float = 0.75;
            pub const HIGHLIGHTS_MINUS_TAIL_FULL: $float = 1.5;
            pub const HIGHLIGHTS_MINUS_TAIL_WEIGHT: $float = 0.88;
            pub const HIGHLIGHTS_MINUS_CHANNEL_TAIL_ON: $float = 0.0;
            pub const HIGHLIGHTS_MINUS_CHANNEL_TAIL_FULL: $float = 2.5;
            pub const HIGHLIGHTS_MINUS_SHOULDER_PIVOT_EV: $float = 0.0;
            pub const HIGHLIGHTS_MINUS_SHOULDER_KNEE_EV: $float = 0.5;
            pub const HIGHLIGHTS_MINUS_SHOULDER_STRENGTH: $float = 0.75;

            /// C¹ smoothstep 0→1 on [lo, hi] (slope 0 at both ends).
            /// `oracle_bands.smoothstep_up`.
            #[inline]
            pub fn smoothstep_up(e: $float, lo: $float, hi: $float) -> $float {
                let t = ((e - lo) / (hi - lo)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }

            /// C¹ raised-cosine 1→0 on [flat, end] (slope 0 at both ends), 0
            /// beyond. `oracle_bands.raised_cos_down`.
            #[inline]
            pub fn raised_cos_down(e: $float, flat: $float, end: $float) -> $float {
                if e <= flat {
                    1.0
                } else if e >= end {
                    0.0
                } else {
                    let t = (e - flat) / (end - flat);
                    0.5 * (1.0 + (core::$float::consts::PI * t).cos())
                }
            }

            /// Band weight at `ev` for one band row = `rise^rp · fall^fp`, peak
            /// ≈ 1, compact support `[on, out]`. Exponentiation need not
            /// preserve C¹: Highlights-minus has a terminal exponent below 0.5,
            /// hence an unbounded left derivative.
            #[inline]
            pub fn band_weight(ev: $float, p: &[$float; 8]) -> $float {
                let rise = smoothstep_up(ev, p[0], p[1]).powf(p[4]);
                let fall = raised_cos_down(ev, p[2], p[3]).powf(p[5]);
                rise * fall
            }

            /// EV the Highlights-minus shoulder takes off at `output_key_ev`
            /// for the lever `v`.
            #[inline]
            pub fn highlights_minus_shoulder_delta_ev(output_key_ev: $float, v: $float) -> $float {
                let x = (output_key_ev - HIGHLIGHTS_MINUS_SHOULDER_PIVOT_EV).max(0.0);
                if x == 0.0 {
                    return 0.0;
                }
                let strength = HIGHLIGHTS_MINUS_SHOULDER_STRENGTH * v * v;
                let integrated = if x >= HIGHLIGHTS_MINUS_SHOULDER_KNEE_EV {
                    x - 0.5 * HIGHLIGHTS_MINUS_SHOULDER_KNEE_EV
                } else {
                    let t = x / HIGHLIGHTS_MINUS_SHOULDER_KNEE_EV;
                    HIGHLIGHTS_MINUS_SHOULDER_KNEE_EV * (t * t * t - 0.5 * t * t * t * t)
                };
                -strength * integrated
            }
        }
    };
}

band_kernels!(f64_bands, f64);
band_kernels!(f32_bands, f32);
