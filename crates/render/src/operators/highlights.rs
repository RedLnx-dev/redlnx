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
// Pre-demosaic OPPOSED highlight reconstruction, ported from darktable
// `src/iop/hlreconstruct/{opposed,segbased}.c` (GPL-3.0-or-later) as original
// AGPL-3.0 code and validated against the C original.

use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

const COLORS: usize = 3;

/// Compatibility enum persisted by old sidecars. Every variant dispatches to
/// the single shipping OPPOSED implementation.
pub use redlnx_common::HlReconMode;

/// Where a camera-linear channel starts counting as clipped, as a fraction of
/// the sensor ceiling. `rawler::apply_scaling` normalizes black/white levels, so
/// the ceiling here is exactly 1.0 and this is a guard band under it, not a
/// tuned constant: demosaic interpolation lands saturated neighbourhoods a hair
/// below the rail.
pub(crate) const BRIDGE_CLIP_FLOOR: f32 = 0.97;

/// Cosmetic clip-to-white for the disposable preview bridge only.
///
/// The bridge skips OPPOSED (pre-demosaic, it needs the full CFA, which a
/// throwaway frame must not clone), so green rails first while red and blue
/// keep climbing, and white balance turns that into magenta blotches. A
/// saturated pixel had every channel at least as bright as its brightest
/// surviving one, so the white-balanced channels are pulled up to their
/// maximum (neutral), as `Clip` does. OPPOSED replaces it once the canonical
/// frame lands.
///
/// Must run in camera-linear, before the colour matrix and white balance: only
/// there is the per-channel ceiling the constant 1.0.
pub fn bridge_clip_to_white(pixels: &mut [[f32; 3]], wb_coeffs: [f32; 4]) {
    let Some(wb) = green_normalised_wb3(wb_coeffs) else {
        return;
    };
    pixels.par_iter_mut().for_each(|px| {
        let ceiling = px[0].max(px[1]).max(px[2]);
        if ceiling <= BRIDGE_CLIP_FLOOR {
            return;
        }
        // Smoothstep so the treatment fades in across the guard band instead of
        // drawing its own edge where it starts.
        let t = ((ceiling - BRIDGE_CLIP_FLOOR) / (1.0 - BRIDGE_CLIP_FLOOR)).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t);
        // Equal camera channels are not neutral: the target must follow the
        // as-shot neutral, while clipping is detected in the sensor's scale.
        let balanced_ceiling = (px[0] * wb[0]).max(px[1] * wb[1]).max(px[2] * wb[2]);
        for (channel, gain) in px.iter_mut().zip(wb) {
            *channel += (balanced_ceiling / gain - *channel) * weight;
        }
    });
}

/// Observable P0 result needed by downstream admission without perturbing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightOutcome {
    pub headroom: f32,
    pub changed: bool,
    pub clipped: usize,
}

impl HighlightOutcome {
    pub const UNCHANGED: Self = Self {
        headroom: 1.0,
        changed: false,
        clipped: 0,
    };
}

#[derive(Clone, Copy, Debug)]
struct CfaOpposedParams {
    clip_magic: f32,
    chroma_min_count: f32,
}

const OPPOSED_PARAMS: CfaOpposedParams = CfaOpposedParams {
    clip_magic: 0.96,
    chroma_min_count: 100.0,
};

/// Entry point called at the pre-demosaic CFA seam.
/// Returns the highlight headroom (>= 1.0) the OPPOSED rebuild produced; the
/// caller multiplies the demosaiced camera-RGB image back by it.
pub fn apply_if_enabled(frame: &mut RawLinearFrame, mode: HlReconMode) -> f32 {
    apply_with_outcome(frame, mode).headroom
}

pub fn apply_with_outcome(frame: &mut RawLinearFrame, mode: HlReconMode) -> HighlightOutcome {
    let params = OPPOSED_PARAMS;
    match mode {
        HlReconMode::Opposed => recover_cfa_opposed_with_params(frame, &params),
        HlReconMode::Clip => recover_cfa_opposed_with_params(frame, &params),
        HlReconMode::Luminance => recover_cfa_opposed_with_params(frame, &params),
        HlReconMode::ColorPropagation => recover_cfa_opposed_with_params(frame, &params),
    }
}

/// Whether [`apply_if_enabled`] may write the CFA. Every compatibility alias
/// routes to OPPOSED, so every mode is conservatively a potential mutator.
#[inline]
pub fn would_mutate(_mode: HlReconMode) -> bool {
    true
}

#[inline]
pub(crate) fn cfa_color(cfa: &rawler::CFA, row: usize, col: usize) -> usize {
    match cfa.color_at(row, col) {
        0 => 0,
        1 | 3 => 1,
        2 => 2,
        _ => 1,
    }
}

/// Green-normalised WB coefficients (`coeff[c] / coeff[G]`, so G == 1 and the
/// red/blue channels are >= 1). This is darktable's `temperature.coeffs`
/// convention: multiplying the camera-native CFA by these lifts a neutral into
/// white-balanced space where a clipped neutral carries the per-channel ratio
/// the cube-opponent rebuild needs (vs the max-normalised `pre_mul`, which pulls
/// channels *down* and cannot recreate that ratio). Returns `None` on a
/// degenerate WB (non-finite / <= 0).
pub(crate) fn green_normalised_wb3(wb_coeffs: [f32; 4]) -> Option<[f32; COLORS]> {
    let g = wb_coeffs[1];
    if !g.is_finite() || g <= 0.0 {
        return None;
    }
    let mut out = [0.0_f32; COLORS];
    for c in 0..COLORS {
        let v = wb_coeffs[c];
        if !v.is_finite() || v <= 0.0 {
            return None;
        }
        out[c] = v / g;
    }
    Some(out)
}

/// Everything OPPOSED derives from the frame before a single photosite is
/// touched. Both arms take it from here so the WB space,
/// the clip thresholds and the chroma floor cannot drift apart.
pub(crate) struct OpposedTerms {
    pub cfa: rawler::CFA,
    pub gnorm: [f32; COLORS],
    pub clips: [f32; COLORS],
    pub correction: [f32; COLORS],
    pub chroma_min_count: f32,
}

/// The device arm's entry: the same terms the CPU arm builds. `None` is the frame the CPU arm returns `1.0` on without
/// writing anything.
#[cfg(feature = "gpu")]
pub(crate) fn opposed_terms(frame: &RawLinearFrame) -> Option<OpposedTerms> {
    opposed_terms_with_params(frame, &OPPOSED_PARAMS)
}

fn opposed_terms_with_params(
    frame: &RawLinearFrame,
    params: &CfaOpposedParams,
) -> Option<OpposedTerms> {
    if frame.width == 0 || frame.height == 0 || frame.cpp() != 1 {
        return None;
    }
    let cfa = frame.cfa().cloned().filter(|cfa| cfa.is_rgb())?;
    // Mirror darktable's pipeline: OPPOSED runs in *white-balanced* space (it sits
    // after temperature in darktable, `iop_order.c`). The camera-native CFA is
    // lifted into it by the green-normalised WB coeffs (R,B >= 1) so a clipped
    // neutral carries the per-channel ratio (`clips[c] = clipval * coeff[c]`) and
    // the cube-opponent `refavg` has unequal channels to pull up — the mechanism
    // that recovers a deep neutral core instead of leaving it [1,1,1] (which the
    // camera->XYZ matrix renders magenta). The WB scale is divided back out after,
    // so the rest of the pipeline still consumes camera-native RGB; the headroom
    // the rebuild created (>1.0) is carried by the caller.
    let gnorm = green_normalised_wb3(frame.wb_coeffs())?;
    let clip_point = channel_clip_point(frame, &cfa, params.clip_magic);
    Some(OpposedTerms {
        cfa,
        gnorm,
        // darktable `clips[c] = clipval * icoeffs[c]` (opposed.c) in WB space,
        // with `clipval` per channel so a short-scaled one is still detectable.
        clips: [
            clip_point[0] * gnorm[0],
            clip_point[1] * gnorm[1],
            clip_point[2] * gnorm[2],
        ],
        // Input is already white-balanced ⇒ no further refavg rebalancing
        // (darktable's `correction` is its late D65/as-shot tweak, identity here).
        correction: [1.0_f32; COLORS],
        chroma_min_count: params.chroma_min_count,
    })
}

/// Share of a colour's photosites that must sit in the top 1% below its
/// maximum, and how far that band must tower over the background band
/// `[0.96, 0.97]·max`, for the maximum to be a saturation rather than the
/// brightest pixel of a frame that never clipped.
///
/// Measured on the development corpus: clipped channels score
/// `top_share >= 2.0e-3` with a pile of `56` to `77`, unclipped frames
/// `<= 2e-6` and `<= 0.05`; the thresholds sit in that gap.
const SATURATION_TOP_SHARE_MIN: f64 = 1.0e-3;
const SATURATION_PILE_MIN: f64 = 8.0;
/// Bands walked down from the maximum while looking for where the plateau ends.
/// A saturation is not always a spike: one corpus DNG smears its green pile-up
/// over 2% of the scale, so stopping at the first band would still clip short.
const SATURATION_BAND: f32 = 0.01;
const SATURATION_BANDS_MAX: usize = 8;
/// Floor under which a channel is dark, not short-scaled: the target is a
/// normalisation a few percent short of nominal. A channel below it keeps the
/// nominal threshold, plateau or not.
const SATURATION_SCALE_MIN: f32 = 0.9;
/// Share of a candidate plateau that must sit beside an already-clipped colour
/// for the plateau to be a saturation. Not calibrated yet (no counter-example
/// sweep).
const SATURATION_CO_CLIP_MIN: f64 = 0.5;

/// Per-colour value at or above which a photosite counts as saturated.
///
/// `clip_magic` is a fraction of the nominal 1.0 scale. A raw can top a channel
/// out below it; the nominal threshold then never fires, OPPOSED lifts the
/// other channels only, and the camera->XYZ matrix renders that magenta.
///
/// For such a channel the clip point is measured: the lower edge of its
/// pile-up, walking bands down from the maximum while their density stays
/// above the background (a saturation can smear over 2% of the scale). A
/// channel that reaches `clip_magic` gets exactly `clip_magic`.
/// Sensor-domain thresholds, before white balance or replacement by a denoiser.
pub(crate) fn sensor_clip_points(frame: &RawLinearFrame) -> Option<[f32; COLORS]> {
    let cfa = frame.cfa().filter(|cfa| cfa.is_rgb())?;
    Some(channel_clip_point(frame, cfa, OPPOSED_PARAMS.clip_magic))
}

fn channel_clip_point(frame: &RawLinearFrame, cfa: &rawler::CFA, clip_magic: f32) -> [f32; COLORS] {
    let maxima = (0..frame.height)
        .into_par_iter()
        .map(|y| {
            let mut row = [0.0_f32; COLORS];
            for x in 0..frame.width {
                let Some(v) = frame.raw_value(x, y) else {
                    continue;
                };
                let colour = cfa.color_at(y, x);
                if colour < COLORS && v.is_finite() && v > row[colour] {
                    row[colour] = v;
                }
            }
            row
        })
        .reduce(
            || [0.0_f32; COLORS],
            |mut a, b| {
                for c in 0..COLORS {
                    a[c] = a[c].max(b[c]);
                }
                a
            },
        );
    let mut clip = [clip_magic; COLORS];
    let in_scope = |m: f32| m < clip_magic && m >= SATURATION_SCALE_MIN;
    if !maxima.iter().copied().any(in_scope) {
        return clip;
    }

    type Census = (
        [u64; COLORS],
        [[u64; SATURATION_BANDS_MAX]; COLORS],
        [u64; COLORS],
    );
    let (total, bands, background): Census = (0..frame.height)
        .into_par_iter()
        .map(|y| {
            let mut total = [0_u64; COLORS];
            let mut bands = [[0_u64; SATURATION_BANDS_MAX]; COLORS];
            let mut background = [0_u64; COLORS];
            for x in 0..frame.width {
                let Some(v) = frame.raw_value(x, y) else {
                    continue;
                };
                let colour = cfa.color_at(y, x);
                if colour >= COLORS || !in_scope(maxima[colour]) {
                    continue;
                }
                total[colour] += 1;
                let below = 1.0 - v / maxima[colour];
                if below < 0.0 {
                    continue;
                }
                let band = (below / SATURATION_BAND) as usize;
                if band < SATURATION_BANDS_MAX {
                    bands[colour][band] += 1;
                }
                // Background reference one band under the deepest one walked.
                if band == SATURATION_BANDS_MAX {
                    background[colour] += 1;
                }
            }
            (total, bands, background)
        })
        .reduce(
            || {
                (
                    [0; COLORS],
                    [[0; SATURATION_BANDS_MAX]; COLORS],
                    [0; COLORS],
                )
            },
            |mut a, b| {
                for c in 0..COLORS {
                    a.0[c] += b.0[c];
                    a.2[c] += b.2[c];
                    for band in 0..SATURATION_BANDS_MAX {
                        a.1[c][band] += b.1[c][band];
                    }
                }
                a
            },
        );

    for colour in 0..COLORS {
        if !in_scope(maxima[colour]) || total[colour] == 0 {
            continue;
        }
        let floor = background[colour].max(1) as f64;
        let top_share = bands[colour][0] as f64 / total[colour] as f64;
        if top_share < SATURATION_TOP_SHARE_MIN
            || bands[colour][0] as f64 / floor < SATURATION_PILE_MIN
        {
            continue;
        }
        let mut walked = 1;
        while walked < SATURATION_BANDS_MAX
            && bands[colour][walked] as f64 / floor >= SATURATION_PILE_MIN
        {
            walked += 1;
        }
        let onset = maxima[colour] * (1.0 - walked as f32 * SATURATION_BAND);
        if co_clipped_share(frame, cfa, colour, onset, clip_magic) >= SATURATION_CO_CLIP_MIN {
            clip[colour] = onset;
        }
    }
    clip
}

/// Share of `colour`'s plateau photosites next to another colour clipped by the
/// canonical threshold. Separates a saturation (neighbouring colours clip too)
/// from a bright flat patch of one colour, which would otherwise be rebuilt
/// from nothing.
fn co_clipped_share(
    frame: &RawLinearFrame,
    cfa: &rawler::CFA,
    colour: usize,
    onset: f32,
    clip_magic: f32,
) -> f64 {
    const REACH: usize = 2;
    let (plateau, accompanied) = (0..frame.height)
        .into_par_iter()
        .map(|y| {
            let mut plateau = 0_u64;
            let mut accompanied = 0_u64;
            for x in 0..frame.width {
                if cfa.color_at(y, x) != colour {
                    continue;
                }
                let Some(v) = frame.raw_value(x, y) else {
                    continue;
                };
                if !(v.is_finite() && v >= onset) {
                    continue;
                }
                plateau += 1;
                let (y0, y1) = (y.saturating_sub(REACH), (y + REACH).min(frame.height - 1));
                let (x0, x1) = (x.saturating_sub(REACH), (x + REACH).min(frame.width - 1));
                'window: for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        if cfa.color_at(ny, nx) == colour {
                            continue;
                        }
                        if frame
                            .raw_value(nx, ny)
                            .is_some_and(|n| n.is_finite() && n >= clip_magic)
                        {
                            accompanied += 1;
                            break 'window;
                        }
                    }
                }
            }
            (plateau, accompanied)
        })
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    if plateau == 0 {
        0.0
    } else {
        accompanied as f64 / plateau as f64
    }
}

fn collect_cfa_plane(frame: &RawLinearFrame) -> Vec<f32> {
    let width = frame.width;
    if width == 0 || frame.height == 0 {
        return Vec::new();
    }
    let mut out = vec![0.0_f32; width * frame.height];
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for (x, dst) in row.iter_mut().enumerate() {
            *dst = frame.raw_value(x, y).unwrap_or(0.0);
        }
    });
    out
}

#[inline]
fn is_cfa_clipped(v: f32, color: usize, clips: &[f32; COLORS]) -> bool {
    v.is_finite() && v >= clips[color]
}

// Reference average for the clipped photosite at (row,col): a 1:1 port of
// darktable `_calc_refavg` (src/iop/hlreconstruct/segbased.c, GPL-3.0-or-later;
// re-implemented as original AGPL-3.0 code). Over the 3x3 CFA window it averages
// each colour channel, rebalances it with `correction[c]` (= max-normalised WB
// `pre_mul`) into white-balanced space, takes the cube root, then reconstructs
// the clipped channel from the *opposing* two channels' cube-root means and cubes
// the result back. `correction[c]` is what keeps a neutral patch neutral by
// construction (without it the un-balanced channel means tint the rebuild magenta).
fn calc_cfa_opposed_refavg(
    input: &[f32],
    cfa: &rawler::CFA,
    width: usize,
    height: usize,
    row: usize,
    col: usize,
    correction: &[f32; COLORS],
) -> f32 {
    let color = cfa_color(cfa, row, col);
    let y0 = row.saturating_sub(1);
    let x0 = col.saturating_sub(1);
    // darktable clamps the window to `height-1`/`width-1` (MIN(roi->height-1, row+2)):
    // the last row/col is never read. Match it so the port lands on the oracle.
    let y1 = (row + 2).min(height.saturating_sub(1));
    let x1 = (col + 2).min(width.saturating_sub(1));
    let mut sums = [0.0_f32; COLORS];
    let mut counts = [0.0_f32; COLORS];

    for yy in y0..y1 {
        for xx in x0..x1 {
            let c = cfa_color(cfa, yy, xx);
            sums[c] += input[yy * width + xx].max(0.0);
            counts[c] += 1.0;
        }
    }

    // darktable: mean[c] = cbrt((correction[c] * sum[c]) / cnt[c]).
    let mut mean_cuberoot = [0.0_f32; COLORS];
    for c in 0..COLORS {
        if counts[c] > 0.0 {
            mean_cuberoot[c] = (correction[c] * sums[c] / counts[c]).max(0.0).cbrt();
        }
    }

    let opposed_cuberoot = match color {
        0 => 0.5 * (mean_cuberoot[1] + mean_cuberoot[2]),
        1 => 0.5 * (mean_cuberoot[0] + mean_cuberoot[2]),
        _ => 0.5 * (mean_cuberoot[0] + mean_cuberoot[1]),
    };
    opposed_cuberoot * opposed_cuberoot * opposed_cuberoot
}

#[inline]
fn raw_to_cmap(mwidth: usize, row: usize, col: usize) -> usize {
    (row / 3) * mwidth + (col / 3)
}

/// Dilate the per-channel clip masks with darktable's `_mask_dilated` octagonal
/// radius-3 structuring element (opposed.c) — a 7x7 square minus its four far
/// corners — including the `safe` interior guard: border cells (within 3 of the
/// mask edge) fall back to the undilated mask. Port of GPL-3.0-or-later darktable
/// as original AGPL-3.0 code.
fn dilate_cfa_masks(mask: &[bool], mwidth: usize, mheight: usize, msize: usize) -> Vec<bool> {
    let mut out = mask.to_vec();
    if mwidth == 0 || mheight == 0 {
        return out;
    }
    // One chunk per (channel, mask row); the unsafe border cells keep the value
    // `to_vec` already put there, so only the interior is written.
    out.par_chunks_mut(mwidth)
        .enumerate()
        .for_each(|(chunk, dst)| {
            let base = (chunk / mheight) * msize;
            let row = chunk % mheight;
            for (col, cell) in dst.iter_mut().enumerate() {
                // darktable `safe = col>=3 && row>=3 && col<mwidth-4 && row<mheight-4`.
                let safe = col >= 3 && row >= 3 && col + 4 < mwidth && row + 4 < mheight;
                if safe {
                    *cell = mask_dilated(mask, base, mwidth, row, col);
                }
            }
        });
    out
}

/// darktable `_mask_dilated`: octagonal radius-3 structuring element. Rows
/// `dr=-2..=2` span the full width (`dc=-3..=3`); rows `dr=±3` are narrowed to
/// `dc=-2..=2` (the four far corners are dropped). The caller's `safe` window
/// guarantees every offset stays in bounds.
#[inline]
fn mask_dilated(mask: &[bool], base: usize, mwidth: usize, row: usize, col: usize) -> bool {
    let at = |dr: isize, dc: isize| -> bool {
        let r = (row as isize + dr) as usize;
        let cc = (col as isize + dc) as usize;
        mask[base + r * mwidth + cc]
    };
    for dr in -2isize..=2 {
        for dc in -3isize..=3 {
            if at(dr, dc) {
                return true;
            }
        }
    }
    for &dr in &[-3isize, 3] {
        for dc in -2isize..=2 {
            if at(dr, dc) {
                return true;
            }
        }
    }
    false
}

fn cfa_opposed_chrominance(
    input: &[f32],
    cfa: &rawler::CFA,
    width: usize,
    height: usize,
    clips: &[f32; COLORS],
    correction: &[f32; COLORS],
    chroma_min_count: f32,
) -> ([f32; COLORS], usize) {
    let mwidth = width / 3;
    let mheight = height / 3;
    let msize = mwidth.saturating_mul(mheight);
    if msize == 0 {
        return ([0.0; COLORS], 0);
    }

    let mut mask = vec![false; COLORS * msize];
    // One task per superpixel row: the three channel planes are split apart so a
    // row owns its own slot in each, and the clipped tally is an integer sum, so
    // neither depends on the order the rows land in.
    // darktable scans `mrow < mheight-1`, `mcol < mwidth-1` (the trailing partial
    // superpixel row/col is skipped); match it so the mask lands on the oracle.
    let (red, rest) = mask.split_at_mut(msize);
    let (green, blue) = rest.split_at_mut(msize);
    let clipped: usize = red
        .par_chunks_mut(mwidth)
        .zip(green.par_chunks_mut(mwidth))
        .zip(blue.par_chunks_mut(mwidth))
        .enumerate()
        .map(|(mrow, ((red_row, green_row), blue_row))| {
            if mrow + 1 >= mheight {
                return 0;
            }
            let superpixels = red_row
                .iter_mut()
                .zip(green_row.iter_mut())
                .zip(blue_row.iter_mut())
                .enumerate()
                .take(mwidth - 1);
            let mut hits = 0usize;
            for (mcol, ((red, green), blue)) in superpixels {
                let cells = [red, green, blue];
                for y in 0..3 {
                    for x in 0..3 {
                        let row = 3 * mrow + y;
                        let col = 3 * mcol + x;
                        if row >= height || col >= width {
                            continue;
                        }
                        let color = cfa_color(cfa, row, col);
                        if is_cfa_clipped(input[row * width + col], color, clips) {
                            *cells[color] = true;
                            hits += 1;
                        }
                    }
                }
            }
            hits
        })
        .sum();
    if clipped == 0 {
        return ([0.0; COLORS], 0);
    }

    let dilated = dilate_cfa_masks(&mask, mwidth, mheight, msize);

    // The chroma estimate is a float sum, so its order is part of the result
    // (re-associated, it drifts one ulp from the otherwise bit-exact darktable
    // oracle). The `refavg` windows run in parallel; each row keeps its deltas
    // in column order per channel and the serial fold replays the scan order.
    let per_row: Vec<[Vec<f32>; COLORS]> = (0..height)
        .into_par_iter()
        .map(|row| {
            let mut deltas: [Vec<f32>; COLORS] = Default::default();
            for col in 0..width {
                let color = cfa_color(cfa, row, col);
                let v = input[row * width + col];
                let mdx = raw_to_cmap(mwidth, row, col).min(msize - 1);
                if v < clips[color] && v > 0.2 * clips[color] && dilated[color * msize + mdx] {
                    deltas[color].push(
                        v - calc_cfa_opposed_refavg(
                            input, cfa, width, height, row, col, correction,
                        ),
                    );
                }
            }
            deltas
        })
        .collect();

    let mut sums = [0.0_f32; COLORS];
    let mut counts = [0.0_f32; COLORS];
    for row_deltas in &per_row {
        for c in 0..COLORS {
            for delta in &row_deltas[c] {
                sums[c] += delta;
                counts[c] += 1.0;
            }
        }
    }

    let mut chroma = [0.0_f32; COLORS];
    for c in 0..COLORS {
        if counts[c] > chroma_min_count {
            chroma[c] = sums[c] / counts[c];
        }
    }
    (chroma, clipped)
}

/// One-shot OPPOSED reconstruction of a raw CFA plane: estimate the global
/// per-channel chroma offset, then rebuild every clipped photosite as
/// `MAX(v, refavg + chrominance[color])` — a 1:1 port of darktable
/// `_process_opposed` (opposed.c). `correction[c]` (= `pre_mul`) is threaded into
/// `refavg`, so a neutral clipped patch reconstructs neutral by construction.
/// Returns the new plane (unclamped), the estimated chroma, and the clipped count.
fn recover_cfa_opposed_plane(
    input: &[f32],
    cfa: &rawler::CFA,
    width: usize,
    height: usize,
    clips: &[f32; COLORS],
    correction: &[f32; COLORS],
    chroma_min_count: f32,
) -> (Vec<f32>, [f32; COLORS], usize) {
    let (chroma, clipped) = cfa_opposed_chrominance(
        input,
        cfa,
        width,
        height,
        clips,
        correction,
        chroma_min_count,
    );
    if clipped == 0 {
        return (input.to_vec(), chroma, 0);
    }
    // Every photosite is written, rebuilt or carried over, so the output buffer
    // is filled by indexed write instead of being copied first.
    let mut out = vec![0.0_f32; input.len()];
    out.par_chunks_mut(width)
        .enumerate()
        .for_each(|(row, dst)| {
            for (col, cell) in dst.iter_mut().enumerate() {
                let color = cfa_color(cfa, row, col);
                let v = input[row * width + col];
                *cell = if is_cfa_clipped(v, color, clips) {
                    let refavg =
                        calc_cfa_opposed_refavg(input, cfa, width, height, row, col, correction);
                    // darktable rebuild: MAX(inval, refavg + chrominance[color]).
                    (refavg + chroma[color]).max(v)
                } else {
                    v
                };
            }
        });
    (out, chroma, clipped)
}

/// Photosites the neutral window reaches each side of the site. At 5x5 every
/// colour has several photosites on Bayer and X-Trans, so a site keeps its
/// deviation from its own colour's mean while that mean moves; in a 3x3 a red
/// or blue Bayer site is its colour's only sample and would be replaced.
const NEUTRAL_REACH: usize = 2;

/// How far a photosite can belong to a blown neutral: fully when clipped or at
/// its floor, not at all one stop under it. A darker photosite is evidence of
/// a colour, or another object, and is neither moved nor counted.
#[inline]
fn neutral_membership(v: f32, color: usize, clips: &[f32; COLORS], floors: &[f32; COLORS]) -> f32 {
    if is_cfa_clipped(v, color, clips) {
        1.0
    } else {
        (2.0 * v / floors[color] - 1.0).clamp(0.0, 1.0)
    }
}

/// The colour of a rebuilt site is worth the evidence that survived around it.
/// With two colours surviving unclipped the rebuild stands. With one or none
/// the blown area has no measured colour: each of its photosites moves by the
/// offset that brings its colour's local mean onto the local luminance, so the
/// area turns neutral in the white-balanced space at the luminance the rebuild
/// produced and every photosite keeps its own texture.
fn neutralised_cfa_site(
    input: &[f32],
    rebuilt: &[f32],
    cfa: &rawler::CFA,
    width: usize,
    row: usize,
    col: usize,
    clips: &[f32; COLORS],
) -> f32 {
    let idx = row * width + col;
    let height = input.len() / width;
    let color = cfa_color(cfa, row, col);
    // Level a photosite of each colour reaches when a neutral clips the other two.
    let floors = [
        clips[1].max(clips[2]),
        clips[0].max(clips[2]),
        clips[0].max(clips[1]),
    ];
    let own = neutral_membership(input[idx], color, clips, &floors);
    if own <= 0.0 {
        return rebuilt[idx];
    }
    let mut members = [0.0_f32; COLORS];
    let mut survivors = [0.0_f32; COLORS];
    let mut sums = [0.0_f32; COLORS];
    let mut best = [0.0_f32; COLORS];
    for yy in row.saturating_sub(NEUTRAL_REACH)..=(row + NEUTRAL_REACH).min(height - 1) {
        for xx in col.saturating_sub(NEUTRAL_REACH)..=(col + NEUTRAL_REACH).min(width - 1) {
            let c = cfa_color(cfa, yy, xx);
            let v = input[yy * width + xx];
            let member = neutral_membership(v, c, clips, &floors);
            members[c] += member;
            sums[c] += member * rebuilt[yy * width + xx];
            if !is_cfa_clipped(v, c, clips) {
                survivors[c] += member;
            }
            best[c] = best[c].max(member);
        }
    }
    // A colour with no member in the window is dark all over it, which proves
    // the area is not neutral.
    let evidence = best[0].min(best[1]).min(best[2]).min(own);
    if evidence <= 0.0 {
        return rebuilt[idx];
    }
    let surviving =
        survivors[0] / members[0] + survivors[1] / members[1] + survivors[2] / members[2];
    let weight = (2.0 - surviving).clamp(0.0, 1.0) * evidence;
    let mean = [
        sums[0] / members[0],
        sums[1] / members[1],
        sums[2] / members[2],
    ];
    let luminance = 0.25 * mean[0] + 0.5 * mean[1] + 0.25 * mean[2];
    rebuilt[idx] + weight * (luminance - mean[color])
}

// darktable-anchored pre-demosaic OPPOSED reconstruction for Bayer/X-Trans
// CFA frames. 1:1 port of src/iop/hlreconstruct/{opposed,segbased}.c and
// src/iop/highlights.c (GPL-3.0-or-later), validated against the C original;
// this is original AGPL-3.0 code.
// Returns the highlight headroom (>= 1.0) the rebuild created: the recovered
// camera-native values are scaled into [0,1] before write-back, and the caller
// multiplies the demosaiced camera-RGB image back by this factor so the
// reconstructed-brighter-than-clip neutrals survive the [0,1]-clamping demosaic.
// `1.0` = no headroom: the caller leaves the image untouched.
// The neutral step on the way back down (neutralised_cfa_site) is not part of the port.
fn recover_cfa_opposed_with_params(
    frame: &mut RawLinearFrame,
    params: &CfaOpposedParams,
) -> HighlightOutcome {
    let Some(OpposedTerms {
        cfa,
        gnorm,
        clips,
        correction,
        chroma_min_count,
    }) = opposed_terms_with_params(frame, params)
    else {
        return HighlightOutcome::UNCHANGED;
    };

    let native = collect_cfa_plane(frame);
    // WB-up into OPPOSED's working space.
    let mut wb_in = vec![0.0_f32; native.len()];
    let width = frame.width;
    wb_in
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(row, dst)| {
            for (col, cell) in dst.iter_mut().enumerate() {
                let color = cfa_color(&cfa, row, col);
                *cell = native[row * width + col].max(0.0) * gnorm[color];
            }
        });

    let (wb_out, _, clipped) = recover_cfa_opposed_plane(
        &wb_in,
        &cfa,
        frame.width,
        frame.height,
        &clips,
        &correction,
        chroma_min_count,
    );
    if clipped == 0 {
        return HighlightOutcome::UNCHANGED;
    }

    // WB-down to camera-native, tracking the headroom the rebuild created.
    let mut native_out = vec![0.0_f32; wb_out.len()];
    // `max` is exact, order-free and never picks a NaN, so the reduction needs
    // no fixed order.
    let headroom = native_out
        .par_chunks_mut(width)
        .enumerate()
        .map(|(row, dst)| {
            let mut row_max = 1.0_f32;
            for (col, cell) in dst.iter_mut().enumerate() {
                let color = cfa_color(&cfa, row, col);
                let v = neutralised_cfa_site(&wb_in, &wb_out, &cfa, width, row, col, &clips)
                    / gnorm[color];
                *cell = v;
                row_max = row_max.max(v);
            }
            row_max
        })
        .reduce(|| 1.0_f32, f32::max);

    // Write the plane scaled into [0,1] (set_raw_value clamps at 1.0; every
    // value <= headroom, so nothing clips). The caller scales the demosaiced
    // image back by `headroom`, so non-recovered photosites round-trip.
    let inv = 1.0 / headroom;
    let mut written = 0usize;
    for row in 0..frame.height {
        for col in 0..frame.width {
            let idx = row * frame.width + col;
            if frame.set_raw_value(col, row, native_out[idx] * inv) {
                written += 1;
            }
        }
    }

    HighlightOutcome {
        headroom,
        changed: written > 0,
        clipped,
    }
}
