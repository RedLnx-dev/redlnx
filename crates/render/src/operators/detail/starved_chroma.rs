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
// Chroma regularisation for starved channels. Under a saturated illuminant one
// channel reaches the sensor as almost pure noise and the colour matrix gives it
// the largest gain of the three, so its noise arrives as per-pixel chroma mottle.
// This pass smooths chroma only, only on pixels whose channels are strongly
// imbalanced, and only on frames that clear a measured chroma-noise floor: every
// other frame returns bit-identical. Luma is preserved exactly; the chroma that
// survives is pulled toward its local mean, never toward neutral.

use super::DetailScale;
use super::noise_reduction::{chroma_luma_scale, rgb_to_ycbcr, ycbcr_to_rgb};
use crate::pipeline::LinearImage;

/// Radius of the local chroma mean the shrinkage measures deviation from. On a
/// Bayer CFA the two chroma-bearing channels are sampled at half the linear rate
/// of green, so chroma structure at this scale is interpolation, never resolved
/// signal.
pub(crate) const SIGMA_PX: f32 = 3.0;

/// Soft-threshold of the chroma deviation, in multiples of the measured noise
/// sigma: a deviation smaller than this is noise and collapses onto the local
/// mean, a larger one is structure and survives, shortened by the threshold.
/// Shrinkage against a measured noise level rather than a flat blend is
/// darktable's model in `denoiseprofile.c` (GPL-3.0+, wavelet coefficients
/// against a per-channel Poisson-Gauss profile); the idea is ported, no code is.
/// RedLnx code: AGPL-3.0. Two sigma is the conventional operating point — it
/// leaves ~5% of the noise and costs real chroma detail a fixed 2 sigma of
/// amplitude, ~4% of the wash chroma on the reference frame.
pub(crate) const SHRINK_K: f32 = 2.0;

/// Starvation of a pixel: `1 - min/max` of the working triple. Zero on a
/// neutral, one when a channel is dead. The weight ramps between these two;
/// below `RAMP_LO` the pixel is returned untouched, bit for bit.
pub(crate) const RAMP_LO: f32 = 0.35;
pub(crate) const RAMP_HI: f32 = 0.60;

/// Sample lattice of the admission pass, in pixels. One in 64 pixels is enough
/// for a median and keeps the cost of a frame that will be refused negligible.
pub(crate) const PROBE_STRIDE: usize = 8;

/// Working luma under which a pixel is excluded from the admission statistics:
/// below it `min/max` is a ratio of two noise samples and says nothing about
/// the illuminant. It does not exclude the pixel from the pass — deep shadows
/// are where the mottle is worst.
pub(crate) const PROBE_LUMA_FLOOR: f32 = 0.01;

/// Response of the 3x3 Laplacian `[1 -2 1; -2 4 -2; 1 -2 1]` to white noise has
/// standard deviation `6·sigma` (sum of squared taps = 36), and the median of a
/// half-normal is `0.6745` of its sd — so this factor turns a median absolute
/// response into the per-pixel sigma. The kernel annihilates ramps, which is why
/// it reads noise and not the scene.
pub(crate) const LAPLACIAN_TO_SIGMA: f32 = 1.0 / (6.0 * 0.6745);

/// MAD of a zero-median normal deviation -> its sigma.
pub(crate) const MAD_TO_SIGMA: f32 = 1.4826;

/// Admission thresholds, measured at this seam on the canonical scenes
/// (starved fraction / chroma sigma): concert 0.374 / 0.00336 · ritratto_skin
/// 0.538 / 0.00316 · backlit 0.107 / 0.00050 · paesaggio 0.075 / 0.00087 ·
/// wed_low_key_1 0.035 / 0.00029 · wed_low_key_2 0.013 / 0.00305. The fraction
/// refuses a frame with no starved population, the sigma refuses a frame that is
/// starved but clean, and every refused scene misses at least one of the two by
/// 2x or more.
pub(crate) const MIN_STARVED_FRACTION: f32 = 0.15;
pub(crate) const NOISE_FLOOR: f32 = 0.0018;
pub(crate) const NOISE_FULL: f32 = 0.0030;

/// The engagement decision for one render: the ceiling of the per-pixel weight.
/// Resolved once per render by [`plan`] rather than inside the pass, because the
/// GPU chain planner has to know whether this CPU row will write before it
/// groups the device runs around it, and it holds no pixels of its own.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    strength: f32,
}

impl Plan {
    /// Ceiling of the per-pixel weight, for the arms that apply the pass
    /// outside this module.
    pub(crate) fn strength(&self) -> f32 {
        self.strength
    }
}

/// Where a render resolved the row's admission. A device admission stays on
/// the device, where the passes read it: the planner never waits for it.
#[derive(Clone, Debug)]
pub enum Admission {
    /// Engaged, resolved on the host.
    Host(Plan),
    /// Resolved on the device; the row may still be a no-op there.
    #[cfg(feature = "gpu")]
    Device(crate::gpu::spatial::starved_chroma_gpu::AdmissionStats),
}

impl Admission {
    /// The plan on the host, for the CPU row: a device admission is read back,
    /// which only a CPU row, already waiting on the device, asks for.
    pub fn host_plan(&self) -> Option<Plan> {
        match self {
            Self::Host(plan) => Some(*plan),
            #[cfg(feature = "gpu")]
            Self::Device(stats) => stats.read_strength().map(|strength| Plan { strength }),
        }
    }
}

/// Resolution-aware entry point. `scale` multiplies the px-domain blur sigma
/// (see [`DetailScale`]) so the preview predicts the export.
pub fn apply_scaled(image: &mut LinearImage, plan: Plan, scale: DetailScale) {
    let _ = apply_scaled_cancellable(image, plan, scale, &|| false);
}

pub fn apply_scaled_cancellable(
    image: &mut LinearImage,
    plan: Plan,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let strength = plan.strength();
    let w = image.width as usize;
    let h = image.height as usize;
    let n = w * h;
    if n == 0 {
        return !should_abort();
    }

    let mut cb = vec![0.0_f32; n];
    let mut cr = vec![0.0_f32; n];
    if !crate::filters::process_row_bands(&mut cb, w, should_abort, |y, row| {
        for (x, value) in row.iter_mut().enumerate() {
            *value = rgb_to_ycbcr(image.pixels[y * w + x]).1;
        }
    }) || !crate::filters::process_row_bands(&mut cr, w, should_abort, |y, row| {
        for (x, value) in row.iter_mut().enumerate() {
            *value = rgb_to_ycbcr(image.pixels[y * w + x]).2;
        }
    }) {
        return false;
    }
    let Some(cb_blur) =
        crate::filters::gaussian_blur_cancellable(&cb, w, h, scale.px(SIGMA_PX), should_abort)
    else {
        return false;
    };
    let Some(cr_blur) =
        crate::filters::gaussian_blur_cancellable(&cr, w, h, scale.px(SIGMA_PX), should_abort)
    else {
        return false;
    };
    let Some(residual) =
        residual_scale_cancellable(image, &cb, &cr, &cb_blur, &cr_blur, should_abort)
    else {
        return false;
    };
    // The luma the local chroma mean is carried back from (chroma_luma_scale): added
    // to a darker pixel's own luma, the absolute mean of a saturated light drives a
    // channel negative.
    let luma: Vec<f32> = image.pixels.iter().map(|&px| rgb_to_ycbcr(px).0).collect();
    let Some(luma_blur) =
        crate::filters::gaussian_blur_cancellable(&luma, w, h, scale.px(SIGMA_PX), should_abort)
    else {
        return false;
    };
    let threshold = SHRINK_K * residual;

    crate::filters::process_row_bands(&mut image.pixels, w, should_abort, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let weight = strength * starvation_ramp(*px);
            if weight <= 0.0 {
                continue;
            }
            let (luma, c_b, c_r) = rgb_to_ycbcr(*px);
            let to_pixel = chroma_luma_scale(luma, luma_blur[i]);
            *px = ycbcr_to_rgb(
                luma,
                c_b + weight * (shrink(c_b, cb_blur[i] * to_pixel, threshold) - c_b),
                c_r + weight * (shrink(c_r, cr_blur[i] * to_pixel, threshold) - c_r),
            );
        }
    })
}

/// Robust scale of the chroma deviation from its local mean, over the starved
/// population only. Read after the blur and not from the pixel lattice, because
/// the quantity the shrinkage thresholds is `value - local mean`: demosaic
/// correlates chroma noise across several pixels, so a lattice-scale ruler
/// reads a fraction of the deviation actually present at this radius. Real
/// chroma structure lands in the tail and does not move the median.
fn residual_scale_cancellable(
    image: &LinearImage,
    cb: &[f32],
    cr: &[f32],
    cb_blur: &[f32],
    cr_blur: &[f32],
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<f32> {
    let mut deviations = Vec::new();
    for (probe, i) in (0..image.pixels.len()).step_by(PROBE_STRIDE).enumerate() {
        if probe.is_multiple_of(4096) && should_abort() {
            return None;
        }
        if starvation_ramp(image.pixels[i]) >= 1.0 {
            deviations.push(probe_deviation(cb[i], cr[i], cb_blur[i], cr_blur[i]));
        }
    }
    Some(mad_scale(&mut deviations))
}

/// Departure of one probed pixel from its local chroma mean: the larger of the
/// two channels'.
#[inline]
fn probe_deviation(cb: f32, cr: f32, cb_blur: f32, cr_blur: f32) -> f32 {
    (cb - cb_blur).abs().max((cr - cr_blur).abs())
}

/// MAD of a zero-median deviation -> sigma.
fn mad_scale(deviations: &mut [f32]) -> f32 {
    MAD_TO_SIGMA * median(deviations)
}

/// Soft threshold of `value` around its local `mean`: deviations under
/// `threshold` collapse onto the mean, larger ones keep their sign and lose
/// exactly `threshold` — continuous, so no chroma contour appears where the
/// deviation crosses it.
#[inline]
fn shrink(value: f32, mean: f32, threshold: f32) -> f32 {
    let deviation = value - mean;
    mean + deviation.signum() * (deviation.abs() - threshold).max(0.0)
}

/// `1 - min/max` mapped through the smoothstep between [`RAMP_LO`] and
/// [`RAMP_HI`]. A channel that went negative through the colour matrix is past
/// dead, so it saturates the ramp.
#[inline]
fn starvation_ramp(px: [f32; 3]) -> f32 {
    let max = px[0].max(px[1]).max(px[2]);
    if max <= 0.0 || !max.is_finite() {
        return 0.0;
    }
    let min = px[0].min(px[1]).min(px[2]).max(0.0);
    let starvation = 1.0 - min / max;
    let u = ((starvation - RAMP_LO) / (RAMP_HI - RAMP_LO)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Frame admission, read on the buffer as it leaves the colour matrix. `None` =
/// the pass does not run and every row downstream sees the buffer bit-identical.
/// The threshold the shrinkage uses is not resolved here: it is a property of
/// the deviation from the local mean and is measured at the pass's own position,
/// after the blur.
pub fn plan(image: &LinearImage) -> Option<Plan> {
    match plan_cancellable(image, &|| false) {
        PlanProbe::Ready(plan) => plan,
        PlanProbe::Aborted => unreachable!("a never-abort probe cannot abort"),
    }
}

/// Outcome of the admission probe. `Aborted` is not `Ready(None)`: a probe cut
/// short measured nothing, so the caller must drop the render instead of
/// running the row disengaged on a frame that never got read.
pub enum PlanProbe<T = Option<Plan>> {
    Ready(T),
    Aborted,
}

pub fn plan_cancellable(
    image: &LinearImage,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> PlanProbe {
    probe(image, |px| px, should_abort)
}

/// [`plan`] on the frame `image` becomes once `map` runs on every pixel; only
/// the probed pixels are mapped.
pub(crate) fn plan_mapped(
    image: &LinearImage,
    map: impl Fn([f32; 3]) -> [f32; 3] + Sync,
) -> Option<Plan> {
    match probe(image, map, &|| false) {
        PlanProbe::Ready(plan) => plan,
        PlanProbe::Aborted => unreachable!("a never-abort probe cannot abort"),
    }
}

/// One probed lattice row: rows run in parallel and fold back in row order, so
/// the samples reach the medians exactly as a serial scan would order them.
#[derive(Default)]
struct RowProbe {
    probed: usize,
    noise_cb: Vec<f32>,
    noise_cr: Vec<f32>,
}

fn probe(
    image: &LinearImage,
    map: impl Fn([f32; 3]) -> [f32; 3] + Sync,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> PlanProbe {
    probe_samples(
        image.width,
        image.height,
        |x, y| map(image.pixels[y * image.width as usize + x]),
        should_abort,
    )
}

fn probe_samples(
    width: u32,
    height: u32,
    sample: impl Fn(usize, usize) -> [f32; 3] + Sync,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> PlanProbe {
    use rayon::prelude::*;

    let w = width as usize;
    let h = height as usize;
    if w < 3 || h < 3 {
        return PlanProbe::Ready(None);
    }
    let rows: Vec<usize> = (1..h - 1).step_by(PROBE_STRIDE).collect();
    let Some(rows) = rows
        .par_iter()
        .map(|&y| {
            if should_abort() {
                return None;
            }
            let mut row = RowProbe::default();
            for x in (1..w - 1).step_by(PROBE_STRIDE) {
                let px = sample(x, y);
                let (luma, _, _) = rgb_to_ycbcr(px);
                if luma >= PROBE_LUMA_FLOOR {
                    row.probed += 1;
                    if starvation_ramp(px) >= 1.0 {
                        // The Laplacian of Cb/Cr is the Cb/Cr of the Laplacian:
                        // the split is linear, so one 3x3 stencil on the triple
                        // serves both rulers.
                        let (_, d_cb, d_cr) = rgb_to_ycbcr(laplacian(&sample, x, y));
                        row.noise_cb.push(d_cb.abs());
                        row.noise_cr.push(d_cr.abs());
                    }
                }
            }
            Some(row)
        })
        .collect::<Option<Vec<_>>>()
    else {
        return PlanProbe::Aborted;
    };
    let (mut probed, mut noise_cb, mut noise_cr) = (0_usize, Vec::new(), Vec::new());
    for row in rows {
        probed += row.probed;
        noise_cb.extend(row.noise_cb);
        noise_cr.extend(row.noise_cr);
    }
    let starved = noise_cb.len();
    if probed == 0 {
        return PlanProbe::Ready(None);
    }
    let fraction = starved as f32 / probed as f32;
    let sigma = median(&mut noise_cb).max(median(&mut noise_cr)) * LAPLACIAN_TO_SIGMA;
    let u = ((sigma - NOISE_FLOOR) / (NOISE_FULL - NOISE_FLOOR)).clamp(0.0, 1.0);
    let strength = u * u * (3.0 - 2.0 * u);
    let engaged = fraction >= MIN_STARVED_FRACTION && strength > 0.0;
    redlnx_common::trace_event!(
        "starved_chroma",
        "starved_fraction={} chroma_sigma={} strength={} engaged={}",
        fraction,
        sigma,
        strength,
        engaged
    );
    PlanProbe::Ready(engaged.then_some(Plan { strength }))
}

#[inline]
fn laplacian(sample: &impl Fn(usize, usize) -> [f32; 3], x: usize, y: usize) -> [f32; 3] {
    let at = |dx: usize, dy: usize| sample(x + dx - 1, y + dy - 1);
    let mut out = [0.0_f32; 3];
    let taps = [
        (0, 0, 1.0),
        (1, 0, -2.0),
        (2, 0, 1.0),
        (0, 1, -2.0),
        (1, 1, 4.0),
        (2, 1, -2.0),
        (0, 2, 1.0),
        (1, 2, -2.0),
        (2, 2, 1.0),
    ];
    for (dx, dy, k) in taps {
        let px = at(dx, dy);
        for c in 0..3 {
            out[c] += k * px[c];
        }
    }
    out
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    values.select_nth_unstable_by(mid, |a, b| {
        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
    });
    values[mid]
}
