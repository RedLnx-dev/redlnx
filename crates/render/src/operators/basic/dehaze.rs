// File - dehaze.rs - Dehaze via dark-channel-prior on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: dark-channel-prior dehaze (He, Sun & Tang 2009). Original RedLnx
// implementation. Form follows darktable's hazeremoval.c
// (GPL-3.0+ → AGPL-compatible; https://github.com/darktable-org/darktable),
// no darktable code copied: per-channel ambient A0 from the haziest+brightest
// pixels (`_ambient_light`), transmission `t = 1 - strength·dark(I/A0)`, depth
// floor `t_min = exp(-distance·distance_max)`, recovery
// `J = (I - A0)/max(t,t_min) + A0`. RedLnx code: AGPL-3.0.
//
// The buffer is scene-linear with the sensor clip wherever the scene gain put
// it, and backlit frames hold clipped highlights far above any subject. After
// RawTherapee's ipdehaze.cc (Griggio, GPL-3.0) and the DCP literature: clipped
// probes stay out of A0, the depth-floor haze level is relative to the frame
// peak, the normalised dark channel is clamped to [0, 1], strength stays below
// 1, and the transmission lies in [bound(x), 1].
//
// The slider reaches `amount` only through `slider_to_amount`; its two sides
// are calibrated separately.
//
// Linear RGB, no Lab round-trip. No X-Trans guard: the operator is
// large-scale and never high-passes the demosaic-maze band.

use std::collections::VecDeque;

use rayon::prelude::*;

use crate::filters::{extract_luma, guided_filter};
use crate::operators::detail::DetailScale;
use crate::operators::effect::glow_common::gather_glow;
use crate::pipeline::LinearImage;

/// Dark-channel patch radius in native px (71 px window, about 1.1 % of a
/// 6240 px frame; He's 15 px patch is 2.5 % of 600 px). It sets how large a
/// region shares one haze estimate: a patch that sits inside a uniform bright
/// object reads the object's colour as haze and the recovery empties it.
/// Scaled by [`DetailScale`].
pub(crate) const PATCH_R: usize = 35;

/// A0 is the mean colour of the haziest `1-DARK_CHANNEL_QUANTILE` of the dark
/// channel, restricted to the brightest `1-BRIGHT_QUANTILE` of those
/// (darktable `_ambient_light` defaults).
pub(crate) const DARK_CHANNEL_QUANTILE: f32 = 0.95;
pub(crate) const BRIGHT_QUANTILE: f32 = 0.95;
/// Probes per block of the in-order A0 sums (see [`ambient_from_probes`]).
pub(crate) const AMBIENT_SUM_BLOCK: usize = 4096;
/// Per-channel A0 clamp: the floor keeps `I/A0` well-posed; the ceiling only
/// bounds a degenerate estimate (the scene gain can put real airlight above 1).
pub(crate) const A0_FLOOR: f32 = 0.05;
pub(crate) const A0_CEIL: f32 = 64.0;
/// Share of A0's own chroma the veil keeps (the rest is A0's luminance).
pub(crate) const A0_CHROMA_KEEP: f32 = 0.5;
/// A probe with any channel at or above this fraction of that channel's peak
/// (a third of a stop below it) is clipped or a light source, not airlight.
pub(crate) const CLIPPED_PROBE_FRACTION: f32 = 0.793_700_5;
/// The dark channel a clipped probe is given: below every real one, which is
/// clamped at 0.
pub(crate) const CLIPPED_PROBE_DARK: f32 = -1.0;
/// Margin of the per-pixel transmission bound (RawTherapee `teps`).
pub(crate) const RECOVERY_BOUND_EPS: f32 = 1.0e-3;

/// He's ω at full positive travel: `strength = amount · this`, the only gain on
/// the positive side. Must stay below 1, or the recovery removes more than a
/// pixel's darkest channel (He 0.95, RawTherapee 0.9).
const DEFAULT_DEHAZE_STRENGTH_MAX: f32 = 0.95;
/// darktable `distance`: higher lowers the transmission floor and recovers
/// dense haze harder. Measured on reference renders of 11 RAWs (Dehaze
/// 25..100; L* p05/p25/p50 and mean C* vs Dehaze 0): 0.2 stops well short,
/// 0.5 cuts the residual by 60 % without raising haze-region noise, 0.8 adds
/// only 5 %.
const DEFAULT_DEHAZE_DISTANCE: f32 = 0.5;

/// Negative-side mist (shared glow pyramid) and veil constants; the mist stays
/// broad and weaker than the affine fog.
pub(crate) const MIST_GLOW_SIZE: f32 = 65.0;
pub(crate) const MIST_GLOW_THRESHOLD: f32 = 35.0;
pub(crate) const MIST_GLOW_GAIN_MAX: f32 = 0.22;
pub(crate) const NEGATIVE_VEIL_GREY: f32 = 0.65;
pub(crate) const NEGATIVE_VEIL_MAX: f32 = 0.45;

/// Negative-side transfer `|slider|/100 → |amount|`. The veil is linear in
/// `amount` but the reference fog is convex in its slider (a quarter of travel
/// gives 1/25 of the veil, the last quarter a third), so no single scale fits
/// both ends.
///
/// Measured: each knot is the median over six scenes of the amount matching
/// reference renders on the p05/p25/p50 veil. Per-scene spread is wide
/// (0.18..1.00 at -100); the
/// shape is what holds.
const NEGATIVE_VEIL_TRANSFER: [(f32, f32); 5] = [
    (0.00, 0.000),
    (0.25, 0.043),
    (0.50, 0.126),
    (0.75, 0.267),
    (1.00, 0.578),
];

/// Slider (−100..+100) → the `amount` the operator runs on.
///
/// Positive is proportional (gain in [`DEFAULT_DEHAZE_STRENGTH_MAX`]), negative
/// follows [`NEGATIVE_VEIL_TRANSFER`]. Every engine and local masks go through
/// here, so a slider value means the same everywhere.
pub fn slider_to_amount(slider: f32) -> f32 {
    let x = (slider / 100.0).clamp(-1.0, 1.0);
    if x >= 0.0 {
        x
    } else {
        // Same Fritsch-Carlson limiter as the tone-curve LUT.
        let slopes = crate::monotone::monotone_slopes(&NEGATIVE_VEIL_TRANSFER);
        -crate::monotone::interpolate_monotone(&NEGATIVE_VEIL_TRANSFER, &slopes, -x)
    }
}

pub(crate) fn dehaze_strength_max() -> f32 {
    DEFAULT_DEHAZE_STRENGTH_MAX
}

pub(crate) fn dehaze_distance() -> f32 {
    DEFAULT_DEHAZE_DISTANCE
}

/// Guided-filter refine of the transmission (He 2013). Sigma (native px) about
/// twice the patch radius dissolves the patch-min blocks; the linear-luma guide
/// keeps depth edges, and a small `epsilon` (luma² units) keeps them unbridged.
/// A log-luma guide measured worse (backlit heads take the sky's
/// transmission). Sigma is floored, never skipped: without the refine the
/// transmission stays blocky.
pub(crate) const TRANSMISSION_GUIDE_SIGMA: f32 = 72.0;
pub(crate) const TRANSMISSION_GUIDE_EPS: f32 = 1e-3;

/// The refine epsilon for both engines.
pub(crate) fn transmission_guide_eps() -> f32 {
    TRANSMISSION_GUIDE_EPS
}

/// Dark-channel patch radius at this pipe scale; the GPU port reads it here so
/// both engines use the same stencil.
pub(crate) fn patch_radius(scale: DetailScale) -> usize {
    scale
        .px_or_skip(PATCH_R as f32)
        .map_or(0, |r| r.round() as usize)
}

/// Frame-global ambient of the positive branch (veil colour A0, depth scale),
/// measured on the whole dehaze input. A region must reuse its canvas's
/// ambient to match the crop of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DehazeAmbient {
    pub a0: [f32; 3],
    pub distance_max: f32,
}

/// `amount` in `[-1, 1]`: `>0` removes haze, `<0` adds a veil. Not the slider
/// over 100: map the UI value with [`slider_to_amount`].
#[derive(Debug, Clone, Copy)]
pub struct DehazeParams {
    pub amount: f32,
}

impl Default for DehazeParams {
    fn default() -> Self {
        // Identity, not darktable's 0.2 default.
        Self { amount: 0.0 }
    }
}

/// O(N) centred sliding-window minimum (radius `r`, replicate border) with a
/// monotonic deque: cost independent of `r`.
fn min_line(src: &[f32], out: &mut [f32], r: usize) {
    let len = src.len();
    let mut dq: VecDeque<usize> = VecDeque::new();
    let mut next_push = 0usize;
    // sliding-window min: `i` drives the window edges, not a plain container walk
    #[allow(clippy::needless_range_loop)]
    for i in 0..len {
        let re = (i + r).min(len - 1); // window right edge (clamped)
        while next_push <= re {
            while dq.back().is_some_and(|&b| src[b] >= src[next_push]) {
                dq.pop_back();
            }
            dq.push_back(next_push);
            next_push += 1;
        }
        let le = i.saturating_sub(r); // window left edge (clamped to 0)
        while *dq.front().unwrap() < le {
            dq.pop_front();
        }
        out[i] = src[*dq.front().unwrap()];
    }
}

/// Transpose a row-major `w x h` buffer into a row-major `h x w` one.
fn transpose(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; w * h];
    out.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
        for (y, o) in col.iter_mut().enumerate() {
            *o = src[y * w + x];
        }
    });
    out
}

/// Separable (2r+1) local minimum, replicate border. Columns go through a
/// transpose so every pass is row-parallel and contiguous.
pub(crate) fn min_filter(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if w == 0 || h == 0 || r == 0 {
        return src.to_vec();
    }
    let mut hmin = vec![0.0_f32; w * h];
    hmin.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, srow)| min_line(srow, orow, r));
    let t = transpose(&hmin, w, h); // now h x w
    let mut vmin = vec![0.0_f32; w * h];
    vmin.par_chunks_mut(h)
        .zip(t.par_chunks(h))
        .for_each(|(orow, srow)| min_line(srow, orow, r));
    transpose(&vmin, h, w) // back to w x h
}

/// The rank [`quantile_inplace`] selects among `len > 0` samples.
pub(crate) fn quantile_rank(len: usize, q: f32) -> usize {
    ((((len - 1) as f32) * q.clamp(0.0, 1.0)).round() as usize).min(len - 1)
}

/// Quantile `q` (0..1) of `samples`, reordering them (O(n) select). NaNs
/// compare equal; inputs here are finite.
pub(crate) fn quantile_inplace(samples: &mut [f32], q: f32) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let k = quantile_rank(samples.len(), q);
    let (_, nth, _) = samples.select_nth_unstable_by(k, |a, b| {
        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
    });
    *nth
}

/// Probes the ambient estimate reads, whatever the frame size. Measured vs the
/// all-pixel estimate on 8 X-H2 RAF (39.8 and 2.8 MP), worst A0 drift / worst
/// recovered channel as % of peak: 2^16 1.42/0.45, 2^18 0.59/0.23,
/// 2^20 0.25/0.087, 2^22 0.20/0.021. 2^20 is the knee.
pub(crate) const AMBIENT_PROBES: usize = 1 << 20;

/// Flat-index stride bringing `pixels` down to [`AMBIENT_PROBES`]. It is the
/// whole lattice definition; the GPU op must walk the same one.
pub(crate) fn ambient_probe_stride(pixels: usize, width: usize) -> usize {
    probe_stride_for(AMBIENT_PROBES, pixels, width)
}

/// Stride coprime with the row width: a shared factor `g` confines the lattice
/// to 1/g of the columns (stride 9 on a 7728 px row measured 3x the A0 error of
/// stride 37). Searching upward never exceeds the probe target.
fn probe_stride_for(target: usize, pixels: usize, width: usize) -> usize {
    let mut stride = (pixels / target.max(1)).max(1);
    while width > 0 && stride > 1 && !coprime(stride, width) {
        stride += 1;
    }
    stride
}

fn coprime(mut a: usize, mut b: usize) -> bool {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a == 1
}

/// [`ambient_from_probes`] over a whole frame, on the [`ambient_probe_stride`]
/// lattice.
pub(crate) fn estimate_ambient(pixels: &[[f32; 3]], dark: &[f32], width: usize) -> ([f32; 3], f32) {
    let peak = frame_peak(pixels);
    let stride = ambient_probe_stride(dark.len(), width);
    if stride == 1 {
        let mut dark = dark.to_vec();
        mark_clipped_probes(pixels, &mut dark, peak);
        return ambient_from_probes(pixels, &dark, peak);
    }
    let rgb: Vec<[f32; 3]> = pixels.iter().step_by(stride).copied().collect();
    let mut dark: Vec<f32> = dark.iter().step_by(stride).copied().collect();
    mark_clipped_probes(&rgb, &mut dark, peak);
    ambient_from_probes(&rgb, &dark, peak)
}

/// Per-channel peak, floored at 0, over every pixel: the lattice could step
/// over the few brightest ones and weaken the depth floor.
pub(crate) fn frame_peak(pixels: &[[f32; 3]]) -> [f32; 3] {
    pixels.par_iter().copied().reduce(
        || [0.0_f32; 3],
        |a, b| [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
    )
}

/// Gives [`CLIPPED_PROBE_DARK`] to every probe with a channel at or above
/// [`CLIPPED_PROBE_FRACTION`] of its peak, so clipped skies and light sources
/// never become A0. Marked in place: the probe still counts in the quantile
/// rank, which lets the device skip compaction.
pub(crate) fn mark_clipped_probes(pixels: &[[f32; 3]], dark: &mut [f32], peak: [f32; 3]) {
    let limit = peak.map(|v| v * CLIPPED_PROBE_FRACTION);
    dark.par_iter_mut()
        .zip(pixels.par_iter())
        .for_each(|(d, p)| {
            if p[0] >= limit[0] || p[1] >= limit[1] || p[2] >= limit[2] {
                *d = CLIPPED_PROBE_DARK;
            }
        });
}

/// Per-channel ambient A0 and depth scale `distance_max`, after darktable
/// `_ambient_light` (no code copied).
///
/// `pixels` and `dark` are the same lattice in the same order, clipped probes
/// already marked against `peak`.
pub(crate) fn ambient_from_probes(
    pixels: &[[f32; 3]],
    dark: &[f32],
    peak: [f32; 3],
) -> ([f32; 3], f32) {
    let mut haze = dark.to_vec();
    let crit_haze = quantile_inplace(&mut haze, DARK_CHANNEL_QUANTILE);

    // Brightness (channel sum) of the haziest pixels, then their bright quantile.
    let mut bright: Vec<f32> = pixels
        .par_iter()
        .zip(dark.par_iter())
        .filter(|(_, d)| **d >= crit_haze)
        .map(|(p, _)| p[0] + p[1] + p[2])
        .collect();
    let crit_bright = if bright.is_empty() {
        0.0
    } else {
        quantile_inplace(&mut bright, BRIGHT_QUANTILE)
    };

    // Fixed blocks summed in order: a work-stealing reduction would regroup
    // the f32 sums and make A0 differ by an ulp between renders. The device
    // reduces the same blocks in the same order.
    let partials: Vec<([f32; 3], u64)> = pixels
        .par_chunks(AMBIENT_SUM_BLOCK)
        .zip(dark.par_chunks(AMBIENT_SUM_BLOCK))
        .map(|(pixels, dark)| {
            pixels
                .iter()
                .zip(dark)
                .filter(|(p, d)| **d >= crit_haze && (p[0] + p[1] + p[2]) >= crit_bright)
                .fold(([0.0_f32; 3], 0u64), |(mut s, c), (p, _)| {
                    s[0] += p[0];
                    s[1] += p[1];
                    s[2] += p[2];
                    (s, c + 1)
                })
        })
        .collect();
    ambient_from_block_sums(&partials, crit_haze, peak)
}

/// Final fold of [`ambient_from_probes`], shared with the device reduction.
pub(crate) fn ambient_from_block_sums(
    partials: &[([f32; 3], u64)],
    crit_haze: f32,
    peak: [f32; 3],
) -> ([f32; 3], f32) {
    let (sum, cnt) =
        partials
            .iter()
            .copied()
            .fold(([0.0_f32; 3], 0u64), |(mut s0, c0), (s1, c1)| {
                s0[0] += s1[0];
                s0[1] += s1[1];
                s0[2] += s1[2];
                (s0, c0 + c1)
            });
    let a0 = if cnt > 0 {
        let n = cnt as f32;
        [
            (sum[0] / n).clamp(A0_FLOOR, A0_CEIL),
            (sum[1] / n).clamp(A0_FLOOR, A0_CEIL),
            (sum[2] / n).clamp(A0_FLOOR, A0_CEIL),
        ]
    } else {
        let m = crit_haze.clamp(A0_FLOOR, A0_CEIL);
        [m, m, m]
    };
    // Removing the full A0 chroma casts the whole frame the opposite way; half
    // strips a coloured veil without casting the subject.
    let y = crate::color::luma_linear(a0);
    let a0 = a0.map(|c| A0_CHROMA_KEEP * c + (1.0 - A0_CHROMA_KEEP) * y);

    // distance_max grows as the scene gets clearer. The darktable form wants a
    // dark channel in [0, 1]; scene-linear input is normalised by twice the
    // frame peak (RawTherapee).
    let frame_peak = peak[0].max(peak[1]).max(peak[2]);
    let haze_level = if frame_peak > 0.0 {
        crit_haze / (2.0 * frame_peak)
    } else {
        crit_haze
    };
    let distance_max = if haze_level > 1e-6 {
        (-1.125 * haze_level.ln()).clamp(0.0, 30.0)
    } else {
        30.0
    };
    (a0, distance_max)
}

/// Apply Dehaze to the scene-linear Rec.2020 f32 buffer.
///
/// Positive: dark-channel-prior recovery `J = (I - A)/max(t, t0) + A`.
/// Negative: an added veil. Identity at `amount = 0`; highlights are not
/// clamped.
///
/// `scale` scales the patch and guide sigma so a preview tier estimates haze
/// over the same frame fraction as the export. The negative branch ignores it:
/// its glow radius is already a fraction of the diagonal.
pub fn apply(image: &mut LinearImage, params: &DehazeParams, scale: DetailScale) {
    let amount = params.amount.clamp(-1.0, 1.0);
    if amount.abs() < 1e-4 {
        return; // identity no-op fast path
    }

    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    if amount > 0.0 {
        // One patch radius for the A0 estimate and the transmission: they must
        // read the same neighbourhood. Radius 0 makes `min_filter` an identity.
        let patch_r = patch_radius(scale);

        // Raw dark channel, for the A0 estimate and depth.
        let chan_min: Vec<f32> = image
            .pixels
            .par_iter()
            .map(|p| p[0].min(p[1]).min(p[2]).max(0.0))
            .collect();
        let dark = min_filter(&chan_min, w, h, patch_r);

        let (a0, distance_max) = estimate_ambient(&image.pixels, &dark, w);
        recover_haze(image, a0, distance_max, amount, scale, patch_r);
    } else {
        negative_veil(image, amount);
    }
}

/// The He recovery for a given ambient; depends on the frame only through `a0`
/// and `distance_max`.
fn recover_haze(
    image: &mut LinearImage,
    a0: [f32; 3],
    distance_max: f32,
    amount: f32,
    scale: DetailScale,
    patch_r: usize,
) {
    let w = image.width as usize;
    let h = image.height as usize;
    let a0_inv = [1.0 / a0[0], 1.0 / a0[1], 1.0 / a0[2]];

    // t = 1 - strength · min_patch(min_c(I_c / A0_c)) (He 2009). Normalising
    // before the channel-min lets the recovery strip a coloured veil.
    let norm_min: Vec<f32> = image
        .pixels
        .par_iter()
        .map(|p| {
            (p[0] * a0_inv[0])
                .min(p[1] * a0_inv[1])
                .min(p[2] * a0_inv[2])
                .max(0.0)
        })
        .collect();
    let dark_norm = min_filter(&norm_min, w, h, patch_r);

    let strength = amount * dehaze_strength_max();
    // Depth floor: distance_max follows the scene's haze density, which keeps
    // the prior from over-dehazing thick haze.
    let distance = dehaze_distance();
    let t_min = (-distance * distance_max).exp().clamp(1.0 / 1024.0, 1.0);

    // Above 1 the pixel is brighter than the airlight, outside the model; its
    // negative transmission would bleed into neighbours through the refine.
    let t_raw: Vec<f32> = dark_norm
        .par_iter()
        .map(|&d| 1.0 - strength * d.clamp(0.0, 1.0))
        .collect();
    // Luma-guided refine snaps t to depth edges; the blocky patch-min t would
    // halo there.
    let luma = extract_luma(image);
    let t = guided_filter(
        &luma,
        &t_raw,
        w,
        h,
        scale.px_floored(TRANSMISSION_GUIDE_SIGMA),
        transmission_guide_eps(),
    );

    // J_c = (I_c - A0_c)/t + A0_c.
    image
        .pixels
        .par_iter_mut()
        .zip(t.par_iter().zip(norm_min.par_iter()))
        .for_each(|(px, (&t_px, &haze_free))| {
            let inv_t = 1.0 / recovery_transmission(t_px, t_min, haze_free);
            for c in 0..3 {
                px[c] = (px[c] - a0[c]) * inv_t + a0[c];
            }
        });
}

/// The transmission the recovery divides by, in `[max(t_min, bound), 1]`.
/// Above 1 (refine overshoot at depth edges) it would add a veil. The bound
/// `t ≥ 1 − min_c(I_c/A0_c)` (RawTherapee `tl`, eq. 6 of Weighted Dark Channel
/// Dehazing) keeps every recovered channel non-negative; capped at 1 it leaves
/// near-black pixels untouched. `haze_free` is the pixel's
/// `max(min_c(I_c/A0_c), 0)`, a plane both engines already hold.
pub(crate) fn recovery_transmission(t: f32, t_min: f32, haze_free: f32) -> f32 {
    let bound = (1.0 + RECOVERY_BOUND_EPS - haze_free).min(1.0);
    t.clamp(t_min, 1.0).max(bound)
}

/// Negative Dehaze: blend toward a fixed grey ([`NEGATIVE_VEIL_GREY`]), at most
/// [`NEGATIVE_VEIL_MAX`], plus mist from the shared glow pyramid. The veil is
/// not the estimated A: on a clean frame A comes from a specular highlight and
/// the blend washes a halo around high-contrast edges.
fn negative_veil(image: &mut LinearImage, amount: f32) {
    let mist_glow = gather_glow(image, MIST_GLOW_SIZE, MIST_GLOW_THRESHOLD, None);
    let k = (-amount * NEGATIVE_VEIL_MAX).clamp(0.0, NEGATIVE_VEIL_MAX);
    let keep = 1.0 - k;
    let veil_term = NEGATIVE_VEIL_GREY * k;
    let glow_gain = -amount * MIST_GLOW_GAIN_MAX;
    image
        .pixels
        .par_iter_mut()
        .zip(mist_glow.par_iter())
        .for_each(|(px, &glow)| {
            let diffusion = glow * glow_gain;
            for v in px.iter_mut() {
                *v = *v * keep + veil_term + diffusion;
            }
        });
}

#[cfg(test)]
#[path = "dehaze_tests.rs"]
mod tests;
