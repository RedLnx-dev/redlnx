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
// tone_curve_unified.rs — unified parametric tonescale-J.
//
// The six tone levers (exposure, contrast, highlights, shadows, whites, blacks)
// set the parameters of one curve, the tonescale-J of the CAM ODT (`cam_odt.rs`),
// instead of cascading LUTs that each clip: two levers pushing together redraw
// one curve rather than summing two clipped deltas.
//
// Domain: scene-linear luminance (0.18 = mid-grey) → display luminance (nits,
// [0, ~100]), the same domains as `tonescale_fwd` + `redlnx_mid_lift`, which it
// replaces inside the CAM ODT; the output feeds `y_to_j`. Entry point:
// [`parametric_tonescale`].
//
// With neutral levers the curve is bit-identical to
// `redlnx_mid_lift(tonescale_fwd(x))`: every lever's neutral value is an exact
// no-op and the base curve calls those functions unchanged
// (`neutral_is_bit_identical_to_s2`).
//
// The region-band shapes (smoothstep ramp, raised-cosine bump, proportional
// `·e` and roll `·(1-e)` endpoints) are C¹ kernels.
//
// The levers shape a base that already maps scene-linear > 1.0 to distinct
// display values, so Highlights has authority over the HDR shoulder.

use super::cam_odt::{MID_SCENE, REF_LUMINANCE, redlnx_mid_lift, tonescale_fwd};
use crate::color::{srgb_decode, srgb_encode};

use std::f32::consts::PI;

/// The six tone levers. `exposure_ev` is in stops (`crs:Exposure2012`); the
/// other five are `crs:<Name>2012 / 100` in `[-1.0, 1.0]`.
/// All-zero = [`NEUTRAL`](ToneCurveParams::NEUTRAL).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneCurveParams {
    /// Exposure correction, EV stops. Pre-curve scene-linear gain `×2^ev`.
    pub exposure_ev: f32,
    /// Contrast `[-1, 1]`. Pre-curve slope about the scene mid-grey pivot.
    pub contrast: f32,
    /// Highlights `[-1, 1]`. Shoulder ramp, zero below `HIGHLIGHTS_ONSET`.
    pub highlights: f32,
    /// Shadows `[-1, 1]`. Toe bump, zero outside `[SHADOWS_LO, SHADOWS_HI]`.
    pub shadows: f32,
    /// Whites `[-1, 1]`. Top endpoint, rolled toward a pinned white.
    pub whites: f32,
    /// Blacks `[-1, 1]`. Bottom endpoint, proportional about a pinned black.
    pub blacks: f32,
}

impl ToneCurveParams {
    /// All levers neutral: bit-identical to the shipped tonescale-J.
    pub const NEUTRAL: Self = Self {
        exposure_ev: 0.0,
        contrast: 0.0,
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
    };
}

impl Default for ToneCurveParams {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

/// Both luminances the CAM ODT needs from one evaluation:
///   • `display_nits` — lifted and lever-shaped display luminance, re-encoded
///     to J with `y_to_j`;
///   • `ptw_nits` — path-to-white reference: the base curve (exposure +
///     contrast + tonescale) without mid lift or region shaping, so the mid lift
///     does not drag skin and mids into highlight desaturation. At neutral it
///     equals `tonescale_fwd(x)`.
#[derive(Debug, Clone, Copy)]
pub struct ToneCurveOutput {
    pub display_nits: f32,
    pub ptw_nits: f32,
}

// === lever strength dials ============
//
// The region bands are wide and taper through the mids. Narrow, zero-on-mid
// bands would keep the raw kernel monotone (`Σ g_i|f_i'(e)| < 1`) but starve
// the gains: on the 9-scene reference sweep Shadows
// reached ~0 %, Whites ~30 %, Contrast ~480 %.
//
// Monotonicity comes from the projection in `tone_curve_lut` (cumulative max
// on the sampled LUT): adversarial multi-lever combos get a plateau.
//
// Measured against that sweep: Shadows+ p25 ≈ reference, Blacks− p25 ~77 %,
// Highlights− p75/p95 ~75 %, Whites+ p75/p95 ~85 %, Contrast p25 ≈ reference.
// Retuning means regenerating the golden.

/// Contrast: pivot-slope `γ = 2^(STRENGTH·contrast)`, log-symmetric about γ=1
/// (γ ∈ [0.54, 1.87] at ±1). Larger ⇒ punchier full-tilt contrast.
const CONTRAST_STRENGTH: f32 = 0.62;

/// Keep the power-law response intact through the first stop above mid-grey, then
/// spend at most another 0.35 stops of log-domain displacement on the highlight tail.
const CONTRAST_ROLLOFF_START_STOPS: f32 = 1.0;
const CONTRAST_ROLLOFF_WIDTH_STOPS: f32 = 0.35;

/// Per-lever encoded-domain gains. They exceed the monotone bound
/// (`g_i·max|f_i'| < 1`) on purpose; `tone_curve_lut` projects the result.
const GAIN_BLACKS: f32 = 0.80;
const GAIN_SHADOWS: f32 = 0.38;
const GAIN_HIGHLIGHTS: f32 = 0.20;
const GAIN_WHITES: f32 = 1.00;

/// Band edges in display-encoded sRGB `e ∈ [0,1]`. Wide and overlapping; they
/// taper through the mids.
const BLACKS_FLAT: f32 = 0.08;
const BLACKS_END: f32 = 0.55;
const SHADOWS_LO: f32 = 0.05;
const SHADOWS_HI: f32 = 0.55;
const HIGHLIGHTS_ONSET: f32 = 0.58;
const WHITES_LO: f32 = 0.35;
const WHITES_HI: f32 = 0.98;

// === lever transfer functions (each = identity at neutral) ==========

/// Exposure: pre-curve gain `×2^ev`; `ev == 0.0` passes through untouched.
#[inline]
fn exposure_apply(x: f32, ev: f32) -> f32 {
    if ev == 0.0 { x } else { x * 2.0_f32.powf(ev) }
}

/// Contrast is a power-law slope around mid-grey until the highlight-side log
/// displacement rolls into a finite tanh shoulder. The identity term remains
/// unbounded, so scene-linear values above 1 stay ordered instead of clipping.
/// Neutral is an exact pass-through and the pivot is returned without a float round-trip.
#[inline]
fn contrast_apply(x: f32, contrast: f32) -> f32 {
    if contrast == 0.0 || x <= 0.0 || x == MID_SCENE {
        return x;
    }
    let gamma = (CONTRAST_STRENGTH * contrast).exp2();
    let stops = (x / MID_SCENE).log2();
    let contrast_stops = if stops <= CONTRAST_ROLLOFF_START_STOPS {
        stops
    } else {
        let shoulder = (stops - CONTRAST_ROLLOFF_START_STOPS) / CONTRAST_ROLLOFF_WIDTH_STOPS;
        CONTRAST_ROLLOFF_START_STOPS + CONTRAST_ROLLOFF_WIDTH_STOPS * shoulder.tanh()
    };
    MID_SCENE * (stops + (gamma - 1.0) * contrast_stops).exp2()
}

#[inline]
pub(crate) fn scene_linear_precurve(x: f32, exposure_ev: f32, contrast: f32) -> f32 {
    contrast_apply(exposure_apply(x, exposure_ev), contrast)
}

// --- region-band weights, in display-encoded sRGB e ∈ [0,1] ---------------
// Mid-grey on the shipped path lands at display-linear ≈ 0.22, encoded ≈ 0.535.

/// Blacks band: `w ≡ 1` below `BLACKS_FLAT`, raised-cosine to 0 by `BLACKS_END`.
/// Applied `·e` (see [`region_shape`]), so true black stays pinned.
#[inline]
fn blacks_weight(e: f32) -> f32 {
    if e <= BLACKS_FLAT {
        1.0
    } else if e >= BLACKS_END {
        0.0
    } else {
        0.5 * (1.0 + (PI * (e - BLACKS_FLAT) / (BLACKS_END - BLACKS_FLAT)).cos())
    }
}

/// Whites roll: 0 below `WHITES_LO`, smoothstep to 1 at `WHITES_HI`. Applied
/// `·(1-e)`, so the white point stays pinned and the move vanishes at white.
#[inline]
fn whites_weight(e: f32) -> f32 {
    if e <= WHITES_LO {
        0.0
    } else if e >= WHITES_HI {
        1.0
    } else {
        let t = (e - WHITES_LO) / (WHITES_HI - WHITES_LO);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Highlights: exactly 0 at and below `HIGHLIGHTS_ONSET` (above mid-grey),
/// smoothstep to 1 at white.
#[inline]
fn highlights_weight(e: f32) -> f32 {
    if e <= HIGHLIGHTS_ONSET {
        return 0.0;
    }
    let t = (e - HIGHLIGHTS_ONSET) / (1.0 - HIGHLIGHTS_ONSET);
    t * t * (3.0 - 2.0 * t)
}

/// Shadows: sin² bump, exactly 0 outside `[SHADOWS_LO, SHADOWS_HI]` and at the
/// floor (true black belongs to Blacks); value and slope vanish at both joins.
#[inline]
fn shadows_weight(e: f32) -> f32 {
    if e <= SHADOWS_LO || e >= SHADOWS_HI {
        return 0.0;
    }
    let t = (e - SHADOWS_LO) / (SHADOWS_HI - SHADOWS_LO);
    let s = (PI * t).sin();
    s * s
}

/// The encoded-domain Highlights+Shadows delta, the same `de` terms
/// [`region_shape`] adds for those levers, for a local pass keyed by a context luma
/// instead of the pixel's own. `e` is display-encoded sRGB.
#[inline]
// No caller yet.
#[allow(dead_code)]
pub(crate) fn region_delta_highlights_shadows(e: f32, highlights: f32, shadows: f32) -> f32 {
    shadows * GAIN_SHADOWS * shadows_weight(e) + highlights * GAIN_HIGHLIGHTS * highlights_weight(e)
}

/// Region shaping in display-encoded sRGB on the lifted display luminance. Each
/// term is `+0` at neutral; the all-neutral guard keeps bit-identity and skips
/// the round-trip's white clamp. Not monotone for every lever combination:
/// `tone_curve_lut` projects it.
#[inline]
fn region_shape(y_nits: f32, p: &ToneCurveParams) -> f32 {
    if p.highlights == 0.0 && p.shadows == 0.0 && p.whites == 0.0 && p.blacks == 0.0 {
        return y_nits;
    }
    let e = srgb_encode(y_nits / REF_LUMINANCE); // display-encoded [0,1]
    let de = p.blacks * GAIN_BLACKS * blacks_weight(e) * e
        + p.shadows * GAIN_SHADOWS * shadows_weight(e)
        + p.highlights * GAIN_HIGHLIGHTS * highlights_weight(e)
        + p.whites * GAIN_WHITES * whites_weight(e) * (1.0 - e);
    // Zero delta: return the input, skipping the encode/decode round-trip (not
    // bit-exact), so a lever never perturbs a region where its weight is 0.
    if de == 0.0 {
        return y_nits;
    }
    REF_LUMINANCE * srgb_decode((e + de).clamp(0.0, 1.0))
}

// === the curve ======================================================

/// Evaluate the unified parametric tonescale-J at one scene-linear luminance.
///
/// `mid_lift` mirrors `cam_odt::OdtTuning.mid_lift`: `true` = shipped look,
/// `false` = pure ACES. Returns the display luminance and the path-to-white
/// reference; at neutral `params` both match the fixed tonescale-J bit for bit.
#[inline]
pub fn parametric_tonescale(
    scene_linear: f32,
    p: &ToneCurveParams,
    mid_lift: bool,
) -> ToneCurveOutput {
    // Pre-curve: exposure and contrast slope about mid-grey.
    let warped = scene_linear_precurve(scene_linear, p.exposure_ev, p.contrast);

    // Base curve: the shipped tonescale, unchanged. `base` is also the
    // path-to-white reference (un-lifted, un-shaped).
    let base = tonescale_fwd(warped);
    let lifted = if mid_lift {
        redlnx_mid_lift(base)
    } else {
        base
    };

    // Post-curve: endpoints and toe/shoulder shaping.
    let display = region_shape(lifted, p);

    ToneCurveOutput {
        display_nits: display,
        ptw_nits: base,
    }
}
