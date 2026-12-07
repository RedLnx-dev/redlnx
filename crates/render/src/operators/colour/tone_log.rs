// File - tone_log.rs - scene-referred LOG tonal-band model (Highlights/Shadows/Whites/Blacks)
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
// The four tonal levers as independent multiplicative EV bands, fit to the
// tonal-region transfer of a Python port.
// The bands are orthogonal by domain, so they compose without cross-coupling
// (S+100 & H-100 superposition error 0.0000, against 0.067 for a shared-RBF
// tone equalizer), and each carries its own asymmetric shape and endpoint pin.
//
// The tone-equalizer's EIGF luminance mask (`eigf_filter_self`, same
// σ/feathering) keys the per-pixel EV; one gain multiplies R/G/B, so the pass
// is chroma-safe. It runs before the CAM tonescale.
//
// Two coordinates. `band_ev` (EIGF EV + frame anchor, clamped to the fit
// window) drives the fitted bands and keys the LUT. `headroom_ev` (`log2` of the
// working-space recovery key, unclamped above) drives only the Highlights-minus
// tail: with one coordinate every value above the window shares one gain and
// the tail cannot recover headroom.
//
// No darktable code is copied. Base kernels are a C¹ smoothstep and a raised
// cosine; the per-lever parameters are least-squares fits locked in `BANDS`.

use rayon::prelude::*;

use crate::color::luma_linear;
use crate::filters::eigf_filter_self_cancellable;
use crate::pipeline::LinearImage;

/// Window of the band coordinate: the domain the `BANDS` fit was measured on
/// and the LUT key. Below -8 the gain freezes at its -8 value (a finite
/// constant; the Blacks true-black pin is an output pin, 0 → 0). +2.5 lets the
/// bright levers act on recovered headroom. Pinned to the oracle golden.
///
/// The Highlights-minus headroom coordinate ([`highlight_headroom_ev`]) is not
/// bounded by it: RAW headroom above +2.5 EV is real, and the shoulder decides
/// how much to recover.
pub(crate) const MIN_EV: f32 = -8.0;
pub(crate) const MAX_EV: f32 = 2.5;

/// Floor on the EIGF luminance before `log2` (darktable's NORM_MIN), keeps a
/// true-black pixel out of `log2(0) = -inf`.
const LUM_FLOOR: f32 = 1e-7;

/// Neutral dead-zone: with every `|lever|` below this the pass is skipped and
/// the buffer stays bit-identical.
pub(crate) const LEVER_EPS: f32 = 1e-4;

pub(crate) use crate::filters::tone_context::{EIGF_DIAMETER_FRAC, EIGF_FEATHERING};

/// Gain LUT resolution, steps per EV. With the levers fixed the gain is a 1-D
/// function of EV, baked once so the hot loop has no `powf`.
const LUT_STEPS_PER_EV: usize = 1024;

use redlnx_common::tonal::BANDS_F32 as BANDS;
use redlnx_common::tonal::f32_bands::{
    HIGHLIGHTS_MINUS_CHANNEL_TAIL_FULL, HIGHLIGHTS_MINUS_CHANNEL_TAIL_ON,
    HIGHLIGHTS_MINUS_TAIL_FULL, HIGHLIGHTS_MINUS_TAIL_ON, HIGHLIGHTS_MINUS_TAIL_WEIGHT,
    band_weight, highlights_minus_shoulder_delta_ev, smoothstep_up,
};

/// Recovery key of the Highlights-minus tail: the largest positive finite
/// channel of the working pixel (linear Rec.2020), independent of the output
/// space: a colour outside sRGB is not a light to pull down. No such channel
/// keys 0 and the tail falls back to the band coordinate.
#[inline]
fn highlight_recovery_key(px: [f32; 3]) -> f32 {
    let mut key = 0.0;
    for value in px {
        if value.is_finite() && value > key {
            key = value;
        }
    }
    key
}

/// Headroom coordinate of the analytic tail, in EV, on the same axis as
/// `band_ev` (exposure and frame anchor summed in). Floored at `band_ev` so the
/// key can only open the tail; not capped at [`MAX_EV`].
#[inline]
fn highlight_headroom_ev(px: [f32; 3], band_ev: f32, exposure_ev: f32, anchor: f32) -> f32 {
    let key = highlight_recovery_key(px);
    if key <= 0.0 {
        return band_ev;
    }
    (key.log2() + exposure_ev + anchor).max(band_ev)
}

#[inline]
fn highlights_minus_weight(band_ev: f32, headroom_ev: f32, band: &[f32; 8]) -> f32 {
    let base = band_weight(band_ev, band);
    let mut tail = smoothstep_up(
        band_ev,
        HIGHLIGHTS_MINUS_TAIL_ON,
        HIGHLIGHTS_MINUS_TAIL_FULL,
    );
    if headroom_ev > band_ev {
        tail = tail.max(smoothstep_up(
            headroom_ev,
            HIGHLIGHTS_MINUS_CHANNEL_TAIL_ON,
            HIGHLIGHTS_MINUS_CHANNEL_TAIL_FULL,
        ));
    }
    base + (1.0 - base) * HIGHLIGHTS_MINUS_TAIL_WEIGHT * tail
}

/// One lever's multiplicative gain at `band_ev`: `1 + S(v)·W(band_ev)`, with
/// the sign-selected band and amplitude `S(v)=a·v+b·v²`. `v` is the lever in
/// [-1, 1]. `v≈0` ⇒ exactly 1 (no contribution). `band_ev` is fit-window
/// clamped.
#[inline]
fn lever_gain(band_ev: f32, v: f32, lever: usize) -> f32 {
    lever_gain_with_tail(band_ev, band_ev, v, lever)
}

/// `headroom_ev` reaches only the Highlights-minus tail and its shoulder; every
/// other lever, and every non-negative throw, reads `band_ev` alone.
#[inline]
fn lever_gain_with_tail(band_ev: f32, headroom_ev: f32, v: f32, lever: usize) -> f32 {
    if v.abs() < LEVER_EPS {
        return 1.0;
    }
    let band = &BANDS[lever][if v >= 0.0 { 0 } else { 1 }];
    let s = band[6] * v + band[7] * v * v;
    let weight = if lever == 0 && v < 0.0 {
        highlights_minus_weight(band_ev, headroom_ev, band)
    } else {
        band_weight(band_ev, band)
    };
    let gain = 1.0 + s * weight;
    if lever == 0 && v < 0.0 {
        gain * highlights_minus_shoulder_delta_ev(headroom_ev + gain.log2(), v).exp2()
    } else {
        gain
    }
}

/// Total tonal gain at `band_ev`: the product of the four lever gains, which
/// are orthogonal by domain. `band_ev` is fit-window clamped.
#[inline]
fn total_gain(
    band_ev: f32,
    highlight_headroom_ev: f32,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
) -> f32 {
    lever_gain_with_tail(band_ev, highlight_headroom_ev, highlights, 0)
        * lever_gain(band_ev, shadows, 1)
        * lever_gain(band_ev, whites, 2)
        * lever_gain(band_ev, blacks, 3)
}

/// Content anchor of the band evaluation. `BANDS` has absolute support in EV
/// (Whites+ opens at -3.70, Highlights+ at -4.06), so on a frame whose
/// histogram lies below that every top band weighs 0. The anchor evaluates the
/// bands as many EV higher as this frame's top sits below a normal one, like
/// `exposure_ev` does in [`local_ev_map`] but keyed on content.
///
/// `ANCHOR_TOP_EV`: median of [`frame_top_ev`] over nine non-dark scenes (five
/// bright, four specular), measured at native resolution through this code
/// path; range -0.80 to +0.51. It is tied to the upstream raw normalisation:
/// if the per-model grey baseline moves, re-measure it.
///
/// `MAX_ANCHOR_EV` and `ANCHOR_GAIN` moderate the shift (cap and partial
/// share), so a low-key frame keeps its key.
pub(crate) const ANCHOR_TOP_EV: f32 = 0.054;
pub(crate) const MAX_ANCHOR_EV: f32 = 3.0;
pub(crate) const ANCHOR_GAIN: f32 = 0.7;

/// Quantile that defines the top of the frame, read from a fixed histogram over
/// `[MIN_EV, MAX_EV]` instead of a sorted image-sized copy: one O(N) pass.
/// 1024 bins over 10.5 EV quantise it to ~0.01 EV.
pub(crate) const ANCHOR_TOP_Q: f32 = 0.99;
pub(crate) const ANCHOR_HIST_BINS: usize = 1024;
pub(crate) const ANCHOR_HIST_CHUNK: usize = 1 << 16;

/// EV of the frame's top: the `ANCHOR_TOP_Q` quantile of `ev_map`, returned as
/// the containing bin's centre (half-bin quantisation).
fn frame_top_ev(ev_map: &[f32]) -> f32 {
    let span = MAX_EV - MIN_EV;
    let scale = ANCHOR_HIST_BINS as f32 / span;
    let hist = ev_map
        .par_chunks(ANCHOR_HIST_CHUNK)
        .map(|chunk| {
            let mut h = [0u32; ANCHOR_HIST_BINS];
            for &ev in chunk {
                let bin = (((ev - MIN_EV) * scale) as usize).min(ANCHOR_HIST_BINS - 1);
                h[bin] += 1;
            }
            h
        })
        .reduce(
            || [0u32; ANCHOR_HIST_BINS],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(b.iter()) {
                    *x += y;
                }
                a
            },
        );
    frame_top_ev_from_histogram(&hist, ev_map.len())
}

/// The `ANCHOR_TOP_Q` quantile bin centre of a histogram of `len` values in
/// the [`frame_top_ev`] bins; shared by the host and the device histogram.
fn frame_top_ev_from_histogram(hist: &[u32], len: usize) -> f32 {
    let span = MAX_EV - MIN_EV;
    let target = (ANCHOR_TOP_Q * len as f32) as u64;
    let mut seen = 0u64;
    for (i, count) in hist.iter().enumerate() {
        seen += u64::from(*count);
        if seen >= target {
            return MIN_EV + span * (i as f32 + 0.5) / ANCHOR_HIST_BINS as f32;
        }
    }
    MAX_EV
}

/// How many EV the band evaluation is lifted for this frame: the moderated
/// share of the gap between a normal frame's top and this one's. Exactly 0.0
/// for a frame at or above `ANCHOR_TOP_EV`.
fn anchor_shift(ev_map: &[f32]) -> f32 {
    if ev_map.is_empty() {
        return 0.0;
    }
    anchor_from_top_ev(frame_top_ev(ev_map))
}

/// [`anchor_shift`] from a histogram of `len` EV values counted elsewhere
/// (the device) in the [`frame_top_ev`] bins.
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(crate) fn anchor_shift_from_histogram(hist: &[u32], len: usize) -> f32 {
    if len == 0 {
        return 0.0;
    }
    anchor_from_top_ev(frame_top_ev_from_histogram(hist, len))
}

fn anchor_from_top_ev(top_ev: f32) -> f32 {
    (ANCHOR_TOP_EV - top_ev).clamp(0.0, MAX_ANCHOR_EV) * ANCHOR_GAIN
}

/// Band-only gain table shared by the CPU hot loop and the GPU upload: the
/// headroom coordinate equals the band coordinate here, so the table carries no
/// recovery-key term. The Highlights-minus headroom correction is applied
/// per pixel after lookup.
pub(crate) fn base_gain_lut(
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    anchor: f32,
) -> Vec<f32> {
    let span = MAX_EV - MIN_EV;
    let n = (LUT_STEPS_PER_EV as f32 * span) as usize;
    (0..=n)
        .map(|index| {
            let ev = MIN_EV + span * (index as f32 / n as f32);
            let ev = (ev + anchor).min(MAX_EV);
            total_gain(ev, ev, highlights, shadows, whites, blacks)
        })
        .collect()
}

/// The Shadows-minus gain table of the GPU tone pyramid, over the grid of
/// [`base_gain_lut`]. The minus band follows the frame's key, `key_band` (its
/// median luma in band coordinates): its upper edge sits
/// `SHADOWS_MINUS_ABOVE_KEY` stops above the key, so it closes the tones under
/// the subject and leaves the subject and what is brighter alone (anchored to
/// the frame top, -100 closed a low-key subject by ~1.8 stops).
/// `SHADOWS_MINUS_AMPLITUDE` scales the band's stops: at -100 the background
/// closes by about 1.2 stops instead of 2 (set by eye on a low-key frame;
/// the minus row has no measured reference).
pub(crate) fn shadows_minus_lut(shadows: f32, anchor: f32, key_band: f32) -> Vec<f32> {
    let shift = key_band + SHADOWS_MINUS_ABOVE_KEY - BANDS[1][1][3];
    let span = MAX_EV - MIN_EV;
    let n = (LUT_STEPS_PER_EV as f32 * span) as usize;
    (0..=n)
        .map(|index| {
            let ev = MIN_EV + span * (index as f32 / n as f32);
            let ev = (ev + anchor).min(MAX_EV);
            lever_gain(ev - shift, shadows, 1)
                .max(1e-6)
                .powf(SHADOWS_MINUS_AMPLITUDE)
        })
        .collect()
}

const SHADOWS_MINUS_ABOVE_KEY: f32 = 0.5;
const SHADOWS_MINUS_AMPLITUDE: f32 = 0.75;

/// Spatial EV reference shared by ToneLog and chroma-lever parity gates.
/// Exposure enters after the edge-aware filter and before the EV clamp.
pub fn local_ev_map(image: &LinearImage, exposure_ev: f32) -> Vec<f32> {
    local_ev_map_cancellable(image, exposure_ev, &|| false).expect("never-abort EV map")
}

pub fn local_ev_map_cancellable(
    image: &LinearImage,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 {
        return Some(Vec::new());
    }
    let mut lum = vec![0.0; image.pixels.len()];
    if !crate::filters::process_row_bands(&mut lum, width, should_abort, |y, row| {
        let offset = y * width;
        for (x, value) in row.iter_mut().enumerate() {
            *value = luma_linear(image.pixels[offset + x]).max(0.0);
        }
    }) {
        return None;
    }
    let eigf_sigma = ((EIGF_DIAMETER_FRAC * width.max(height) as f32 - 1.0) / 2.0).max(1.0);
    let mut map = eigf_filter_self_cancellable(
        &lum,
        width,
        height,
        eigf_sigma,
        EIGF_FEATHERING,
        should_abort,
    )?;
    if !crate::filters::process_row_bands(&mut map, width, should_abort, |_y, row| {
        for value in row {
            *value = (value.max(LUM_FLOOR).log2() + exposure_ev).clamp(MIN_EV, MAX_EV);
        }
    }) {
        return None;
    }
    Some(map)
}

/// Scene-referred log tonal-band pass: the four tonal levers as one spatial,
/// EIGF-masked, chroma-safe multiplicative correction on the scene-linear
/// buffer, before the CAM tonescale.
///
/// `highlights/shadows/whites/blacks` are `crs:*2012/100` in [-1, 1];
/// `exposure_ev` is the edit's exposure in stops, summed into the EV so a lever
/// acts on the exposed tones. Per pixel: `out = in · total_gain(EV + anchor)`,
/// `EV = clamp(log2(eigf_luma) + exposure_ev, MIN_EV, MAX_EV)`, with gain in a LUT;
/// `anchor` is the frame's content shift ([`anchor_shift`]).
///
/// Neutral (all four ~0) skips the pass, anchor included.
pub fn apply(
    image: &mut LinearImage,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    exposure_ev: f32,
) {
    let _ = apply_cancellable(
        image,
        highlights,
        shadows,
        whites,
        blacks,
        exposure_ev,
        &|| false,
    );
}

pub fn apply_cancellable(
    image: &mut LinearImage,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    if !levers_active(highlights, shadows, whites, blacks) {
        return !should_abort();
    }
    let Some(analysis) = analyse_cancellable(image, exposure_ev, should_abort) else {
        return false;
    };
    apply_analysis_cancellable(
        image,
        &analysis,
        highlights,
        shadows,
        whites,
        blacks,
        exposure_ev,
        should_abort,
    )
}

/// Whether the four band levers move anything. Shared by [`apply_cancellable`]
/// and the regional analysis so both agree on when the anchor runs.
pub fn levers_active(highlights: f32, shadows: f32, whites: f32, blacks: f32) -> bool {
    highlights.clamp(-1.0, 1.0).abs() >= LEVER_EPS
        || shadows.clamp(-1.0, 1.0).abs() >= LEVER_EPS
        || whites.clamp(-1.0, 1.0).abs() >= LEVER_EPS
        || blacks.clamp(-1.0, 1.0).abs() >= LEVER_EPS
}

/// The resolved scene analysis the band gain is applied with: the per-pixel
/// EIGF EV map and the frame-global anchor derived from it. A regional pass
/// resolves it on the full canvas and slices the map, never re-runs it on the
/// region.
pub struct ToneLogAnalysis {
    pub ev_map: Vec<f32>,
    pub anchor: f32,
}

/// Resolve [`ToneLogAnalysis`] for `image`. `None` = cancelled. Callers that
/// skip the work when the levers are neutral ask [`levers_active`] first.
pub fn analyse_cancellable(
    image: &LinearImage,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<ToneLogAnalysis> {
    let ev_map = local_ev_map_cancellable(image, exposure_ev, should_abort)?;
    let anchor = anchor_shift(&ev_map);
    Some(ToneLogAnalysis { ev_map, anchor })
}

/// Apply the band gain with a resolved analysis. `analysis.ev_map` must cover
/// `image` — a region-sliced map over the regional buffer is the intended use,
/// with the anchor still the full-frame one — and a mismatch is refused whole
/// (`false`) instead of rendering the stage with the wrong EV.
#[allow(clippy::too_many_arguments)] // the four levers + the resolved analysis
pub fn apply_analysis_cancellable(
    image: &mut LinearImage,
    analysis: &ToneLogAnalysis,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let h = highlights.clamp(-1.0, 1.0);
    let s = shadows.clamp(-1.0, 1.0);
    let w = whites.clamp(-1.0, 1.0);
    let b = blacks.clamp(-1.0, 1.0);
    if !levers_active(h, s, w, b) {
        return !should_abort();
    }
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 {
        return !should_abort();
    }
    if analysis.ev_map.len() != image.pixels.len() {
        debug_assert!(
            false,
            "tone_log: EV map covers {} samples, buffer holds {}",
            analysis.ev_map.len(),
            image.pixels.len()
        );
        return false;
    }
    let anchor = analysis.anchor;
    let ev_map = analysis.ev_map.as_slice();

    // The anchor is baked into the LUT, which stays keyed on the pixel's own EV.
    // The Highlights-minus headroom correction is per pixel and unbounded above,
    // so it is applied after the lookup.
    let span = MAX_EV - MIN_EV;
    let n = (LUT_STEPS_PER_EV as f32 * span) as usize; // 10752 over 10.5 EV
    let lut = base_gain_lut(h, s, w, b, anchor);
    let lut = lut.as_slice();
    let n_f = n as f32;

    crate::filters::process_row_bands(&mut image.pixels, width, should_abort, |y, row| {
        let offset = y * width;
        for (x, px) in row.iter_mut().enumerate() {
            let ev = ev_map[offset + x];
            let f = (ev - MIN_EV) / span * n_f;
            let idx = (f as usize).min(n - 1);
            let frac = f - idx as f32;
            let mut gain = lut[idx] + frac * (lut[idx + 1] - lut[idx]);
            if h < -LEVER_EPS {
                let band_ev = (ev + anchor).min(MAX_EV);
                let headroom_ev = highlight_headroom_ev(*px, band_ev, exposure_ev, anchor);
                let base = lever_gain(band_ev, h, 0);
                let recovered = lever_gain_with_tail(band_ev, headroom_ev, h, 0);
                gain *= recovered / base;
            }
            px[0] *= gain;
            px[1] *= gain;
            px[2] *= gain;
        }
    })
}

/// The Blacks-minus black point of the GPU arm (`tone_log.wgsl`, `apply_gain`):
/// Blacks -100 reaches this quantile of the frame's log2 luma and the level
/// grows as |Blacks|^`BLACK_POINT_EXPONENT`. Measured on 42 reference renders
/// (share of black pixels at -56 and -100).
pub(crate) const BLACK_POINT_QUANTILE: f64 = 0.20;
const BLACK_POINT_EXPONENT: f32 = 0.5;

/// The linear black level of a Blacks-minus value at the frame's low quantile.
pub(crate) fn black_level(blacks: f32, low_log2: f32) -> f32 {
    (-blacks).max(0.0).powf(BLACK_POINT_EXPONENT) * low_log2.exp2()
}
