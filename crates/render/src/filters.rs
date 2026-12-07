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
// Shared image-processing primitives (Gaussian/box blurs, guided filters, luma
// extraction) used by the sharpening, clarity, texture and dehaze operators.

pub(crate) mod tone_context;

use rayon::prelude::*;

use crate::color::luma_linear;
use crate::pipeline::LinearImage;

/// darktable `MIN_FLOAT = exp2f(-16)` (luminance_mask.h:37 / eigf.h blend floor):
/// keeps the EIGF output strictly positive so the downstream `log2` is finite.
const EIGF_MIN_FLOAT: f32 = 1.525_878_9e-5; // 2^-16

pub fn extract_luma(image: &LinearImage) -> Vec<f32> {
    image.pixels.par_iter().map(|p| luma_linear(*p)).collect()
}

/// Separable 1-D Gaussian, row-wise then column-wise, clamped-to-border edges.
/// For σ > 10 it switches to a 3-pass box-blur approximation (~10x faster on
/// big σ, visually identical for clarity, dehaze, lens blur).
///
/// The σ > 10 threshold is measured: below it the exact single-pass
/// convolution beats the box approximation (6 O(N) passes + 6 full-res
/// allocations). Lowering it to σ > 3 slowed the medium-σ path (e.g. the σ≈4
/// edge_mask).
pub fn gaussian_blur(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if sigma > 10.0 {
        return box_blur_3pass(src, w, h, sigma);
    }
    gaussian_blur_exact(src, w, h, sigma)
}

/// [`gaussian_blur`] along the rows only: a horizontal streak. The same
/// dispatch on `sigma` and the same taps as its row passes.
pub(crate) fn gaussian_blur_rows(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    if sigma > 10.0 {
        let radii = compute_box_radii_for_sigma(sigma, 3);
        if radii.iter().all(|&r| r == 0) {
            return src.to_vec();
        }
        return box_axis_fused(src, w, h, &radii);
    }
    let (kernel, r) = gaussian_kernel_for_sigma(sigma);
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, srow)| convolve_row_taps(srow, orow, &kernel, r));
    out
}

pub(crate) fn gaussian_blur_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    if sigma > 10.0 {
        box_blur_3pass_cancellable(src, w, h, sigma, should_abort)
    } else {
        gaussian_blur_exact_cancellable(src, w, h, sigma, should_abort)
    }
}

pub(crate) fn extract_luma_cancellable(
    image: &LinearImage,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let w = image.width as usize;
    let mut out = vec![0.0; image.pixels.len()];
    process_row_bands(&mut out, w, should_abort, |y, row| {
        let src = &image.pixels[y * w..y * w + w];
        for (dst, px) in row.iter_mut().zip(src) {
            *dst = luma_linear(*px);
        }
    })
    .then_some(out)
}

/// Unsharp-mask luma band of capture sharpening (`detail::sharpening`):
/// `(luma, highpass)` with `highpass[i] = luma[i] - blur[i]`, `None` when
/// `should_abort` stops it. `radius` is already resolution-scaled (px, see
/// `DetailScale`); `luma` is returned for the edge mask.
pub(crate) fn unsharp_luma_band_cancellable(
    image: &LinearImage,
    radius: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<f32>, Vec<f32>)> {
    let w = image.width as usize;
    let h = image.height as usize;
    let luma = extract_luma_cancellable(image, should_abort)?;
    let mut highpass = gaussian_blur_cancellable(&luma, w, h, radius, should_abort)?;
    if !process_row_bands(&mut highpass, w, should_abort, |y, row| {
        let offset = y * w;
        for (x, value) in row.iter_mut().enumerate() {
            *value = luma[offset + x] - *value;
        }
    }) {
        return None;
    }
    Some((luma, highpass))
}

/// Edge/detail mask in [0,1]: 0 = flat (protect), 1 = structured edge or
/// texture (allow), used by the high-pass operators (sharpening masking,
/// texture, clarity). Without it a high-pass at the X-Trans Markesteijn maze
/// scale (σ≈3px) amplifies the sub-threshold demosaic maze in defocused regions
/// into visible "worms".
///
/// Local structure = smoothed luma gradient magnitude, then a smoothstep knee.
/// The smoothing (`sigma`) makes the mask follow real structure rather than the
/// maze ripple; the knee separates the small maze gradient from real texture.
/// The knee is eye-tuned.
pub fn edge_mask(luma: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let (lo, hi) = edge_mask_knee();
    // Central-difference gradient magnitude (border-clamped). Clamp-free
    // interior so the hot loop vectorizes; the border columns keep the clamped
    // expressions.
    let mut grad = vec![0.0f32; w * h];
    grad.par_chunks_mut(w).enumerate().for_each(|(y, grow)| {
        let ym = if y > 0 { y - 1 } else { 0 };
        let yp = if y + 1 < h { y + 1 } else { h - 1 };
        let rcur = &luma[y * w..y * w + w];
        let rup = &luma[ym * w..ym * w + w];
        let rdn = &luma[yp * w..yp * w + w];
        for x in 1..w.saturating_sub(1) {
            let gx = (rcur[x + 1] - rcur[x - 1]).abs();
            let gy = (rdn[x] - rup[x]).abs();
            grow[x] = gx + gy;
        }
        for x in [0, w - 1] {
            let xm = if x > 0 { x - 1 } else { 0 };
            let xp = if x + 1 < w { x + 1 } else { w - 1 };
            grow[x] = (rcur[xp] - rcur[xm]).abs() + (rdn[x] - rup[x]).abs();
        }
    });
    // Smooth so the mask follows real structure, not the maze ripple; the
    // smoothstep knee maps the blurred plane in place.
    let mut gm = gaussian_blur(&grad, w, h, sigma.max(0.5));
    let denom = (hi - lo).max(1e-6);
    gm.par_iter_mut().for_each(|v| {
        let t = ((*v - lo) / denom).clamp(0.0, 1.0);
        *v = t * t * (3.0 - 2.0 * t) // smoothstep
    });
    gm
}

pub(crate) fn edge_mask_cancellable(
    luma: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    if w == 0 || h == 0 {
        return Some(Vec::new());
    }
    let (lo, hi) = edge_mask_knee();
    let mut grad = vec![0.0; w * h];
    if !process_row_bands(&mut grad, w, should_abort, |y, grow| {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        let rcur = &luma[y * w..y * w + w];
        let rup = &luma[ym * w..ym * w + w];
        let rdn = &luma[yp * w..yp * w + w];
        for x in 1..w.saturating_sub(1) {
            grow[x] = (rcur[x + 1] - rcur[x - 1]).abs() + (rdn[x] - rup[x]).abs();
        }
        for x in [0, w - 1] {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            grow[x] = (rcur[xp] - rcur[xm]).abs() + (rdn[x] - rup[x]).abs();
        }
    }) {
        return None;
    }
    let mut mask = gaussian_blur_cancellable(&grad, w, h, sigma.max(0.5), should_abort)?;
    let denom = (hi - lo).max(1e-6);
    if !process_row_bands(&mut mask, w, should_abort, |_y, row| {
        for value in row {
            let t = ((*value - lo) / denom).clamp(0.0, 1.0);
            *value = t * t * (3.0 - 2.0 * t);
        }
    }) {
        return None;
    }
    Some(mask)
}

/// The (lo, hi) smoothstep knee of [`edge_mask`]. Shared with the GPU port of
/// the mask.
pub(crate) fn edge_mask_knee() -> (f32, f32) {
    (0.0025, 0.020)
}

/// Guided filter: edge-preserving smoothing (He, Sun & Tang, "Guided Image
/// Filtering", ECCV 2010 / IEEE TPAMI 35(6) 2013), in the fast O(N/s²) form
/// (He & Sun, "Fast Guided Filter", arXiv 1505.00996, 2015), implemented from
/// the papers.
///
/// Output `q = mean_a · I + mean_b`: per local window `q = a·I + b` is the
/// least-squares fit of the source `p` to the guide `I`; `a, b` are
/// box-averaged so a pixel blends the models of all windows containing it.
/// `(a, b)` are computed on a 1/s-subsampled pair and bilinearly upsampled; the
/// final combine uses the full-res guide for crisp edges.
///
/// The local means use [`box_blur_3pass`]; `sigma` is that box's spatial scale
/// (the guided "radius"). `epsilon` is in the squared units of the guide: a
/// window with variance `≫ epsilon` keeps its edge (`a → 1`), one with variance
/// `≪ epsilon` flattens to its local mean (`a → 0`).
///
/// Single plane (luma, transmission map, tone mask), so consumers stay
/// chroma-preserving. A degenerate call (empty, or `guide`/`src` length ≠ `w·h`)
/// returns `src` unchanged.
pub fn guided_filter(
    guide: &[f32],
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    epsilon: f32,
) -> Vec<f32> {
    fast_guided(guide, src, w, h, sigma, epsilon)
}

/// Exposure-independent guided filter (EIGF), self-guided. Port of darktable
/// `src/common/eigf.h`: the `fast_eigf_surface_blur` + `eigf_blending_no_mask`
/// path the tone equalizer uses (iterations=1, no mask, linear blend).
/// License: GPL-3.0 → AGPL-3.0 compatible (idea/formula ported, not a C copy;
/// AGPL §13 absorbs GPL).
///
/// Unlike a plain guided filter, the guide variance is normalised by the local
/// mean × the per-pixel guide value, `nvar = var / max(avg·pixel, 1e-6)`
/// (eigf.h `eigf_blending_no_mask` :213-215), not by `mean²`, which over-smooths
/// dark detail surrounded by bright pixels (eigf.h:40-46). The spatial averaging
/// of the (a, b) coefficients is removed (eigf.h:52-57, halo control): the
/// low-res averages/variances are upsampled and `(a, b)` fitted at full res
/// against the per-pixel guide, so the mask is locally uniform and a
/// multiplicative correction preserves fine detail.
///
/// `sigma` is the spatial scale in px (resolution-aware at the call site).
/// `feathering` is darktable's edge refinement (default 1.0; larger ⇒ smoother).
/// Takes linear luminance, unclamped (must see scene values > 1.0). Degenerate
/// inputs return `src` unchanged.
pub fn eigf_filter_self(src: &[f32], w: usize, h: usize, sigma: f32, feathering: f32) -> Vec<f32> {
    let n = w * h;
    if n == 0 || src.len() != n {
        return src.to_vec();
    }
    let (s, ds_sigma) = eigf_downscale(sigma, w, h);

    // Low-res guide average + variance (box mean ≈ darktable's gaussian; our
    // box_blur_3pass is a 3-pass Gaussian approximation).
    let (gi, dw, dh) = downsample_box(src, w, h, s);
    let mean_i = box_blur_3pass(&gi, dw, dh, ds_sigma);
    let prod_ii: Vec<f32> = gi.par_iter().map(|&i| i * i).collect();
    let corr_i = box_blur_3pass(&prod_ii, dw, dh, ds_sigma);
    let var: Vec<f32> = mean_i
        .par_iter()
        .zip(corr_i.par_iter())
        .map(|(&m, &c)| (c - m * m).max(0.0))
        .collect();

    // Upsample the averages and variances to full res (darktable upsamples
    // `ds_av`), then fit (a, b) at full res against the per-pixel guide, with
    // no (a, b) box average.
    let (avg_f, var_f) = if s == 1 {
        (mean_i, var)
    } else {
        (
            bilinear_upsample(&mean_i, dw, dh, w, h, s),
            bilinear_upsample(&var, dw, dh, w, h, s),
        )
    };
    src.par_iter()
        .zip(avg_f.par_iter())
        .zip(var_f.par_iter())
        .map(|((&px, &avg), &v)| {
            // eigf_blending_no_mask (eigf.h:211-219), LINEAR blend:
            let norm_g = (avg * px).max(1.0e-6);
            let nvar = v / norm_g;
            let a = nvar / (nvar + feathering);
            let b = avg - a * avg;
            (px * a + b).max(EIGF_MIN_FLOAT)
        })
        .collect()
}

/// The EIGF subsample factor and the box sigma on the subsampled plane.
/// Capped at 4 as in darktable (eigf.h:242 `scaling = clamp(sigma, 1, 4)`): an
/// 8× box downsample aliases fine detail before the variance is measured. The
/// heavy blur is `ds_sigma = sigma/s` on the subsampled plane. Device arms size
/// their planes from the same rule.
pub(crate) fn eigf_downscale(sigma: f32, w: usize, h: usize) -> (usize, f32) {
    let s = (sigma.round() as usize).clamp(1, 4).min(w).min(h).max(1);
    (s, (sigma / s as f32).max(0.5))
}

pub(crate) fn eigf_filter_self_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    feathering: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    eigf_filter_self_parts_cancellable(src, w, h, sigma, feathering, should_abort)
        .map(|parts| parts.smoothed)
}

/// The output of [`eigf_filter_self_cancellable`] with the full-resolution
/// local mean and variance its fit read.
pub(crate) struct EigfParts {
    pub smoothed: Vec<f32>,
    pub average: Vec<f32>,
    pub variance: Vec<f32>,
}

pub(crate) fn eigf_filter_self_parts_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    feathering: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<EigfParts> {
    let n = w * h;
    if n == 0 || src.len() != n {
        return (!should_abort()).then(|| EigfParts {
            smoothed: src.to_vec(),
            average: src.to_vec(),
            variance: vec![0.0; src.len()],
        });
    }
    let (scale, ds_sigma) = eigf_downscale(sigma, w, h);
    let (guide, dw, dh) = downsample_box_cancellable(src, w, h, scale, should_abort)?;
    let mean = box_blur_3pass_cancellable(&guide, dw, dh, ds_sigma, should_abort)?;
    let mut squared = vec![0.0; guide.len()];
    if !process_row_bands(&mut squared, dw, should_abort, |y, row| {
        let offset = y * dw;
        for (x, value) in row.iter_mut().enumerate() {
            let source = guide[offset + x];
            *value = source * source;
        }
    }) {
        return None;
    }
    let correlation = box_blur_3pass_cancellable(&squared, dw, dh, ds_sigma, should_abort)?;
    let mut variance = vec![0.0; mean.len()];
    if !process_row_bands(&mut variance, dw, should_abort, |y, row| {
        let offset = y * dw;
        for (x, value) in row.iter_mut().enumerate() {
            let index = offset + x;
            *value = (correlation[index] - mean[index] * mean[index]).max(0.0);
        }
    }) {
        return None;
    }
    let (average, variance) = if scale == 1 {
        (mean, variance)
    } else {
        (
            bilinear_upsample_cancellable(&mean, dw, dh, w, h, scale, should_abort)?,
            bilinear_upsample_cancellable(&variance, dw, dh, w, h, scale, should_abort)?,
        )
    };
    let mut output = vec![0.0; n];
    if !process_row_bands(&mut output, w, should_abort, |y, row| {
        let offset = y * w;
        for (x, value) in row.iter_mut().enumerate() {
            let index = offset + x;
            let pixel = src[index];
            let avg = average[index];
            let normalized = variance[index] / (avg * pixel).max(1.0e-6);
            let a = normalized / (normalized + feathering);
            let b = avg - a * avg;
            *value = (pixel * a + b).max(EIGF_MIN_FLOAT);
        }
    }) {
        return None;
    }
    Some(EigfParts {
        smoothed: output,
        average,
        variance,
    })
}

/// Self-guided filter (guide == source): the edge-preserving, halo-free base or
/// mask for clarity, dehaze transmission and tone context. Same `sigma`/`epsilon`
/// semantics as [`guided_filter`]; degenerate inputs return `src` unchanged.
/// `fast_guided` detects the pointer-equal guide and skips the two redundant
/// box passes (4 instead of 6, bit-identical), which keeps the s=1 texture base
/// affordable. `None` once `should_abort` fires.
pub(crate) fn guided_filter_self_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    epsilon: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let n = w * h;
    if n == 0 || src.len() != n {
        return (!should_abort()).then(|| src.to_vec());
    }
    let scale = ((sigma / 4.0).round() as usize)
        .clamp(1, 8)
        .min(w)
        .min(h)
        .max(1);
    let ds_sigma = (sigma / scale as f32).max(0.5);
    if scale == 1
        && compute_box_radii_for_sigma(ds_sigma, 3)
            .iter()
            .any(|&radius| radius > 0)
    {
        return fast_guided_self_s1_cancellable(src, w, h, ds_sigma, epsilon, should_abort);
    }
    if should_abort() {
        return None;
    }
    let output = fast_guided(src, src, w, h, sigma, epsilon);
    (!should_abort()).then_some(output)
}

/// Fast guided filter core (He & Sun 2015): subsample by `s`, fit `(a, b)` at
/// low res, bilinearly upsample, combine with the full-res guide. `s = 1`
/// degenerates to the exact He-2013 guided filter (no subsample), used for the
/// small-σ bands where fidelity matters and the box passes are already cheap.
fn fast_guided(
    guide: &[f32],
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    epsilon: f32,
) -> Vec<f32> {
    let n = w * h;
    if n == 0 || guide.len() != n || src.len() != n {
        return src.to_vec();
    }
    // Subsample factor: keep the low-res box radius ~4px (He 2015 guidance),
    // capped at 8× and never larger than the image. s=1 ⇒ exact full-res path.
    let s = ((sigma / 4.0).round() as usize)
        .clamp(1, 8)
        .min(w)
        .min(h)
        .max(1);
    let ds_sigma = (sigma / s as f32).max(0.5);

    // Self-guided (guide is src): mean_p ≡ mean_i and corr_ip ≡ corr_i, so
    // cov ≡ var and b = mean_i·(1-a). Skipping those box passes (plus the `pi`
    // downsample and `prod_ip` map) cuts the s=1 texture path from 6 to 4
    // full-res passes, bit-identically.
    let self_guided = std::ptr::eq(guide.as_ptr(), src.as_ptr()) && guide.len() == src.len();

    // Full-res self-guided (s == 1, e.g. the lc_bands texture base): the
    // bandwidth-fused pipeline (`fast_guided_self_s1`). All radii 0 (sub-pixel
    // σ) falls through so the generic path keeps the degenerate identity.
    if self_guided
        && s == 1
        && compute_box_radii_for_sigma(ds_sigma, 3)
            .iter()
            .any(|&r| r > 0)
    {
        return fast_guided_self_s1(src, w, h, ds_sigma, epsilon);
    }

    // Means/correlations on the subsampled pair (cheap: N/s² pixels).
    let (gi, dw, dh) = downsample_box(guide, w, h, s);
    let mean_i = box_blur_3pass(&gi, dw, dh, ds_sigma);
    let prod_ii: Vec<f32> = gi.par_iter().map(|&i| i * i).collect();
    let corr_i = box_blur_3pass(&prod_ii, dw, dh, ds_sigma);
    // mean_p / corr_ip: identical to mean_i / corr_i in the self-guided case.
    let (mean_p, corr_ip): (Option<Vec<f32>>, Option<Vec<f32>>) = if self_guided {
        (None, None)
    } else {
        let (pi, _, _) = downsample_box(src, w, h, s);
        let mean_p = box_blur_3pass(&pi, dw, dh, ds_sigma);
        let prod_ip: Vec<f32> = gi.par_iter().zip(&pi).map(|(&i, &p)| i * p).collect();
        let corr_ip = box_blur_3pass(&prod_ip, dw, dh, ds_sigma);
        (Some(mean_p), Some(corr_ip))
    };

    // Per-window linear coefficients: a = cov(I,p)/(var(I)+eps), b = E[p]-a·E[I].
    let dn = dw * dh;
    let mut a = vec![0.0f32; dn];
    let mut b = vec![0.0f32; dn];
    a.par_iter_mut()
        .zip(b.par_iter_mut())
        .enumerate()
        .for_each(|(idx, (ai, bi))| {
            // In the self-guided case mean_p[idx]==mean_i[idx] and
            // corr_ip[idx]==corr_i[idx] (p==i), reproduced exactly here.
            let mp = mean_p.as_ref().map_or(mean_i[idx], |v| v[idx]);
            let cip = corr_ip.as_ref().map_or(corr_i[idx], |v| v[idx]);
            let var = (corr_i[idx] - mean_i[idx] * mean_i[idx]).max(0.0);
            let cov = cip - mean_i[idx] * mp;
            let av = cov / (var + epsilon);
            *ai = av;
            *bi = mp - av * mean_i[idx];
        });
    let mean_a = box_blur_3pass(&a, dw, dh, ds_sigma);
    let mean_b = box_blur_3pass(&b, dw, dh, ds_sigma);

    // Combine with the full-res guide (crisp edges). s>1 fuses the bilinear
    // upsample of (a, b) into the combine (center-aligned `(p+0.5)/s − 0.5`,
    // border-clamped), avoiding two full-res coefficient planes.
    if s == 1 {
        return mean_a
            .par_iter()
            .zip(mean_b.par_iter())
            .zip(guide.par_iter())
            .map(|((&ma, &mb), &i)| ma * i + mb)
            .collect();
    }
    let sf = s as f32;
    let max_x = (dw - 1) as f32;
    let max_y = (dh - 1) as f32;
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w)
        .zip(guide.par_chunks(w))
        .enumerate()
        .for_each(|(y, (orow, grow))| {
            let sy = ((y as f32 + 0.5) / sf - 0.5).clamp(0.0, max_y);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(dh - 1);
            let fy = sy - y0 as f32;
            for (x, (o, &gv)) in orow.iter_mut().zip(grow).enumerate() {
                let sx = ((x as f32 + 0.5) / sf - 0.5).clamp(0.0, max_x);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(dw - 1);
                let fx = sx - x0 as f32;
                let bilerp = |small: &[f32]| {
                    let v00 = small[y0 * dw + x0];
                    let v01 = small[y0 * dw + x1];
                    let v10 = small[y1 * dw + x0];
                    let v11 = small[y1 * dw + x1];
                    let top = v00 + (v01 - v00) * fx;
                    let bot = v10 + (v11 - v10) * fx;
                    top + (bot - top) * fy
                };
                let ma = bilerp(&mean_a);
                let mb = bilerp(&mean_b);
                *o = ma * gv + mb;
            }
        });
    out
}

/// Fused self-guided full-res pipeline (`s == 1`, guide ≡ src), the lc_bands
/// texture base (4 full-res box pipelines). Measured bandwidth-bound, so it cuts
/// memory traffic, not arithmetic:
///
///   1. `mean_i`/`corr_i` share one first stage: `i²` is computed per row (no
///      `prod_ii` plane) and both ride the same traversal of the source.
///   2. Intermediates stay transposed between axes: the mean/corr pipelines
///      stop after H,T,V; the elementwise a/b fit is fused into the first a/b
///      box pass on the transposed planes (no full-res `a`/`b`); one transpose
///      returns to row-major for the second a/b axis. 4 transposes instead of 8.
///
/// Numerics: the mean/corr pipeline and the fit keep the generic path's f32/f64
/// operation order (bit-identical, transposed). The a/b boxes run the same
/// commuting box set V axis first; round-off ~1e-6, inside every consumer
/// tolerance.
fn fast_guided_self_s1(src: &[f32], w: usize, h: usize, sigma: f32, epsilon: f32) -> Vec<f32> {
    let radii: Vec<usize> = compute_box_radii_for_sigma(sigma, 3)
        .into_iter()
        .filter(|&r| r > 0)
        .collect();
    debug_assert!(!radii.is_empty(), "caller falls back to the generic path");

    // Stage 1: joint H passes — src row → mean row, src² row → corr row.
    let (m_h, c_h) = {
        let mut m = vec![0.0f32; w * h];
        let mut c = vec![0.0f32; w * h];
        m.par_chunks_mut(w)
            .zip(c.par_chunks_mut(w))
            .zip(src.par_chunks(w))
            .for_each_init(
                || vec![0.0f32; 2 * w],
                |scratch, ((mrow, crow), srow)| {
                    let (sq, tmp) = scratch.split_at_mut(w);
                    // Same f32 product the generic prod_ii map computes.
                    for (q, &v) in sq.iter_mut().zip(srow) {
                        *q = v * v;
                    }
                    run_box_seq_row(srow, mrow, tmp, &radii);
                    run_box_seq_row(sq, crow, tmp, &radii);
                },
            );
        (m, c)
    };
    // Stage 2: to the transposed layout for the V passes (h wide, w tall).
    let m_t = transpose(&m_h, w, h);
    drop(m_h);
    let c_t = transpose(&c_h, w, h);
    drop(c_h);
    // Stage 3: V passes (= rows of the transposed planes). Outputs stay
    // transposed — exactly the generic mean_i/corr_i values, transposed.
    let mean_t = box_axis_fused(&m_t, h, w, &radii);
    let corr_t = box_axis_fused(&c_t, h, w, &radii);
    drop(m_t);
    drop(c_t);

    // Stage 4: per-window linear fit (generic path's expressions verbatim,
    // self-guided: mp ≡ mean_i, cip ≡ corr_i) fused into the first a/b box
    // pass, still in the transposed layout (= the original V axis).
    let (a1_t, b1_t) = {
        let mut a1 = vec![0.0f32; w * h];
        let mut b1 = vec![0.0f32; w * h];
        a1.par_chunks_mut(h)
            .zip(b1.par_chunks_mut(h))
            .zip(mean_t.par_chunks(h).zip(corr_t.par_chunks(h)))
            .for_each_init(
                || vec![0.0f32; 3 * h],
                |scratch, ((arow, brow), (mrow, crow))| {
                    let (af, rest) = scratch.split_at_mut(h);
                    let (bf, tmp) = rest.split_at_mut(h);
                    for i in 0..h {
                        let m = mrow[i];
                        let var = (crow[i] - m * m).max(0.0);
                        let cov = crow[i] - m * m;
                        let av = cov / (var + epsilon);
                        af[i] = av;
                        bf[i] = m - av * m;
                    }
                    run_box_seq_row(af, arow, tmp, &radii);
                    run_box_seq_row(bf, brow, tmp, &radii);
                },
            );
        (a1, b1)
    };
    drop(mean_t);
    drop(corr_t);
    // Stage 5: back to row-major; stage 6: the a/b H-axis passes.
    let a1 = transpose(&a1_t, h, w);
    drop(a1_t);
    let b1 = transpose(&b1_t, h, w);
    drop(b1_t);
    let mean_a = box_axis_fused(&a1, w, h, &radii);
    let mean_b = box_axis_fused(&b1, w, h, &radii);
    drop(a1);
    drop(b1);

    // Stage 7: combine with the full-res guide (generic expression verbatim).
    mean_a
        .par_iter()
        .zip(mean_b.par_iter())
        .zip(src.par_iter())
        .map(|((&ma, &mb), &i)| ma * i + mb)
        .collect()
}

fn fast_guided_self_s1_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    epsilon: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let radii: Vec<usize> = compute_box_radii_for_sigma(sigma, 3)
        .into_iter()
        .filter(|&radius| radius > 0)
        .collect();
    let mut mean_h = vec![0.0; w * h];
    let mut corr_h = vec![0.0; w * h];
    for (band, (mean_rows, corr_rows)) in mean_h
        .chunks_mut(w * CANCEL_BAND_ROWS)
        .zip(corr_h.chunks_mut(w * CANCEL_BAND_ROWS))
        .enumerate()
    {
        if should_abort() {
            return None;
        }
        mean_rows
            .par_chunks_mut(w)
            .zip(corr_rows.par_chunks_mut(w))
            .enumerate()
            .for_each_init(
                || vec![0.0; 2 * w],
                |scratch, (local_y, (mean_row, corr_row))| {
                    let y = band * CANCEL_BAND_ROWS + local_y;
                    let source = &src[y * w..y * w + w];
                    let (squared, temp) = scratch.split_at_mut(w);
                    for (dst, &value) in squared.iter_mut().zip(source) {
                        *dst = value * value;
                    }
                    run_box_seq_row(source, mean_row, temp, &radii);
                    run_box_seq_row(squared, corr_row, temp, &radii);
                },
            );
    }
    let mean_t = transpose_cancellable(&mean_h, w, h, should_abort)?;
    let corr_t = transpose_cancellable(&corr_h, w, h, should_abort)?;
    let mean_t = box_axis_fused_cancellable(&mean_t, h, w, &radii, should_abort)?;
    let corr_t = box_axis_fused_cancellable(&corr_t, h, w, &radii, should_abort)?;

    let mut a1_t = vec![0.0; w * h];
    let mut b1_t = vec![0.0; w * h];
    for (band, (a_rows, b_rows)) in a1_t
        .chunks_mut(h * CANCEL_BAND_ROWS)
        .zip(b1_t.chunks_mut(h * CANCEL_BAND_ROWS))
        .enumerate()
    {
        if should_abort() {
            return None;
        }
        a_rows
            .par_chunks_mut(h)
            .zip(b_rows.par_chunks_mut(h))
            .enumerate()
            .for_each_init(
                || vec![0.0; 3 * h],
                |scratch, (local_x, (a_row, b_row))| {
                    let x = band * CANCEL_BAND_ROWS + local_x;
                    let mean_row = &mean_t[x * h..x * h + h];
                    let corr_row = &corr_t[x * h..x * h + h];
                    let (a_fit, rest) = scratch.split_at_mut(h);
                    let (b_fit, temp) = rest.split_at_mut(h);
                    for i in 0..h {
                        let mean = mean_row[i];
                        let variance = (corr_row[i] - mean * mean).max(0.0);
                        let covariance = corr_row[i] - mean * mean;
                        let a = covariance / (variance + epsilon);
                        a_fit[i] = a;
                        b_fit[i] = mean - a * mean;
                    }
                    run_box_seq_row(a_fit, a_row, temp, &radii);
                    run_box_seq_row(b_fit, b_row, temp, &radii);
                },
            );
    }
    let a1 = transpose_cancellable(&a1_t, h, w, should_abort)?;
    let b1 = transpose_cancellable(&b1_t, h, w, should_abort)?;
    let mean_a = box_axis_fused_cancellable(&a1, w, h, &radii, should_abort)?;
    let mean_b = box_axis_fused_cancellable(&b1, w, h, &radii, should_abort)?;
    let mut output = vec![0.0; w * h];
    if !process_row_bands(&mut output, w, should_abort, |y, row| {
        let offset = y * w;
        for (x, dst) in row.iter_mut().enumerate() {
            let index = offset + x;
            *dst = mean_a[index] * src[index] + mean_b[index];
        }
    }) {
        return None;
    }
    Some(output)
}

/// Center-aligned bilinear upsample of a `dw`×`dh` plane to `w`×`h`, same sample
/// math as the fused upsample-combine in [`fast_guided`]. Used by the EIGF,
/// which upsamples average and variance planes rather than (a, b).
fn bilinear_upsample(
    small: &[f32],
    dw: usize,
    dh: usize,
    w: usize,
    h: usize,
    s: usize,
) -> Vec<f32> {
    let sf = s as f32;
    let max_x = (dw - 1) as f32;
    let max_y = (dh - 1) as f32;
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, orow)| {
        let sy = ((y as f32 + 0.5) / sf - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(dh - 1);
        let fy = sy - y0 as f32;
        for (x, o) in orow.iter_mut().enumerate() {
            let sx = ((x as f32 + 0.5) / sf - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(dw - 1);
            let fx = sx - x0 as f32;
            let v00 = small[y0 * dw + x0];
            let v01 = small[y0 * dw + x1];
            let v10 = small[y1 * dw + x0];
            let v11 = small[y1 * dw + x1];
            let top = v00 + (v01 - v00) * fx;
            let bot = v10 + (v11 - v10) * fx;
            *o = top + (bot - top) * fy;
        }
    });
    out
}

fn bilinear_upsample_cancellable(
    small: &[f32],
    dw: usize,
    dh: usize,
    w: usize,
    h: usize,
    scale: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let scale = scale as f32;
    let max_x = (dw - 1) as f32;
    let max_y = (dh - 1) as f32;
    let mut output = vec![0.0; w * h];
    if !process_row_bands(&mut output, w, should_abort, |y, row| {
        let source_y = ((y as f32 + 0.5) / scale - 0.5).clamp(0.0, max_y);
        let y0 = source_y.floor() as usize;
        let y1 = (y0 + 1).min(dh - 1);
        let fraction_y = source_y - y0 as f32;
        for (x, value) in row.iter_mut().enumerate() {
            let source_x = ((x as f32 + 0.5) / scale - 0.5).clamp(0.0, max_x);
            let x0 = source_x.floor() as usize;
            let x1 = (x0 + 1).min(dw - 1);
            let fraction_x = source_x - x0 as f32;
            let top =
                small[y0 * dw + x0] + (small[y0 * dw + x1] - small[y0 * dw + x0]) * fraction_x;
            let bottom =
                small[y1 * dw + x0] + (small[y1 * dw + x1] - small[y1 * dw + x0]) * fraction_x;
            *value = top + (bottom - top) * fraction_y;
        }
    }) {
        return None;
    }
    Some(output)
}

/// Box-average downsample by integer factor `s` (ceil-dim, replicate at the
/// short edge block). Returns the small buffer + its dims.
fn downsample_box(src: &[f32], w: usize, h: usize, s: usize) -> (Vec<f32>, usize, usize) {
    if s <= 1 {
        return (src.to_vec(), w, h);
    }
    let dw = w.div_ceil(s);
    let dh = h.div_ceil(s);
    let mut out = vec![0.0f32; dw * dh];
    out.par_chunks_mut(dw).enumerate().for_each(|(dy, orow)| {
        let y0 = dy * s;
        let y1 = (y0 + s).min(h);
        for (dx, o) in orow.iter_mut().enumerate() {
            let x0 = dx * s;
            let x1 = (x0 + s).min(w);
            let mut sum = 0.0f32;
            let mut cnt = 0u32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    sum += src[yy * w + xx];
                    cnt += 1;
                }
            }
            *o = sum / cnt.max(1) as f32;
        }
    });
    (out, dw, dh)
}

fn downsample_box_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    scale: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<f32>, usize, usize)> {
    if scale <= 1 {
        return (!should_abort()).then(|| (src.to_vec(), w, h));
    }
    let dw = w.div_ceil(scale);
    let dh = h.div_ceil(scale);
    let mut output = vec![0.0; dw * dh];
    if !process_row_bands(&mut output, dw, should_abort, |dy, row| {
        let y0 = dy * scale;
        let y1 = (y0 + scale).min(h);
        for (dx, value) in row.iter_mut().enumerate() {
            let x0 = dx * scale;
            let x1 = (x0 + scale).min(w);
            let mut sum = 0.0;
            let mut count = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    sum += src[y * w + x];
                    count += 1;
                }
            }
            *value = sum / count.max(1) as f32;
        }
    }) {
        return None;
    }
    Some((output, dw, dh))
}

// Both passes sweep the kernel tap by tap: the inner loop is a clamp-free
// `out[x] += src[x+dx] * w` over a contiguous range, which vectorizes (a
// per-tap index clamp does not). Every output pixel accumulates the same taps
// in the same k order (border taps become constant prefix/suffix adds), so the
// f32 rounding is that of a per-pixel loop.
fn gaussian_blur_exact(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let (kernel, r) = gaussian_kernel_for_sigma(sigma);
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    tmp.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, srow)| convolve_row_taps(srow, orow, &kernel, r));
    let mut out = vec![0.0f32; w * h];
    convolve_columns(&tmp, &mut out, w, h, &kernel, r, false);
    out
}

/// Exact convolution with caller-owned planes. Both accumulation planes are
/// reset before each pass; callers may reuse them without retaining old taps.
pub(crate) fn gaussian_blur_exact_into(
    src: &[f32],
    w: usize,
    h: usize,
    kernel: &[f32],
    r: usize,
    tmp: &mut [f32],
    out: &mut [f32],
) {
    debug_assert_eq!(src.len(), w * h);
    debug_assert_eq!(tmp.len(), src.len());
    debug_assert_eq!(out.len(), src.len());
    if w == 0 || h == 0 {
        return;
    }
    tmp.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, srow)| {
            orow.fill(0.0);
            convolve_row_taps(srow, orow, kernel, r);
        });
    convolve_columns(tmp, out, w, h, kernel, r, true);
}

fn convolve_columns(
    tmp: &[f32],
    out: &mut [f32],
    w: usize,
    h: usize,
    kernel: &[f32],
    r: usize,
    reset: bool,
) {
    out.par_chunks_mut(w).enumerate().for_each(|(y, orow)| {
        if reset {
            orow.fill(0.0);
        }
        // The row clamp replaces the per-pixel index clamp: tap k reads the
        // whole (border-clamped) source row, identical values per pixel.
        for (k, &wgt) in kernel.iter().enumerate() {
            let yi = (y as isize + k as isize - r as isize).clamp(0, h as isize - 1) as usize;
            let srow = &tmp[yi * w..yi * w + w];
            for (o, &s) in orow.iter_mut().zip(srow) {
                *o += s * wgt;
            }
        }
    });
}

const CANCEL_BAND_ROWS: usize = 32;

pub(crate) fn process_row_bands<T: Send>(
    output: &mut [T],
    width: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
    process: impl Fn(usize, &mut [T]) + Sync,
) -> bool {
    if width == 0 {
        return !should_abort();
    }
    for (band, rows) in output.chunks_mut(width * CANCEL_BAND_ROWS).enumerate() {
        if should_abort() {
            return false;
        }
        rows.par_chunks_mut(width)
            .enumerate()
            .for_each(|(local_y, row)| process(band * CANCEL_BAND_ROWS + local_y, row));
    }
    !should_abort()
}

fn gaussian_blur_exact_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    if w == 0 || h == 0 {
        return (!should_abort()).then(|| src.to_vec());
    }
    let (kernel, radius) = gaussian_kernel_for_sigma(sigma);
    let mut tmp = vec![0.0; w * h];
    if !process_row_bands(&mut tmp, w, should_abort, |y, row| {
        convolve_row_taps(&src[y * w..y * w + w], row, &kernel, radius);
    }) {
        return None;
    }
    let mut out = vec![0.0; w * h];
    if !process_row_bands(&mut out, w, should_abort, |y, row| {
        for (k, &weight) in kernel.iter().enumerate() {
            let source_y =
                (y as isize + k as isize - radius as isize).clamp(0, h as isize - 1) as usize;
            for (dst, &source) in row.iter_mut().zip(&tmp[source_y * w..source_y * w + w]) {
                *dst += source * weight;
            }
        }
    }) {
        return None;
    }
    Some(out)
}

/// One row of the horizontal pass, tap by tap (see [`gaussian_blur_exact`]).
/// For tap offset `dx` the border-clamped source index is constant
/// (`srow[0]` / `srow[w-1]`) on the prefix/suffix and `x + dx` on the interior,
/// so each region is a vectorizable straight sweep.
fn convolve_row_taps(srow: &[f32], orow: &mut [f32], kernel: &[f32], r: usize) {
    let w = srow.len();
    for (k, &wgt) in kernel.iter().enumerate() {
        let dx = k as isize - r as isize;
        if dx < 0 {
            let d = (-dx) as usize;
            let lead = d.min(w);
            let c = srow[0] * wgt;
            for o in &mut orow[..lead] {
                *o += c;
            }
            for (o, &s) in orow[lead..].iter_mut().zip(&srow[..w - lead]) {
                *o += s * wgt;
            }
        } else {
            let d = dx as usize;
            let main = w.saturating_sub(d);
            if main > 0 {
                for (o, &s) in orow[..main].iter_mut().zip(&srow[d..]) {
                    *o += s * wgt;
                }
            }
            let c = srow[w - 1] * wgt;
            for o in &mut orow[main..] {
                *o += c;
            }
        }
    }
}

/// 3-pass box-blur approximating a Gaussian with target σ. Reference:
/// Wells (1986), Pascal Getreuer's "A Survey of Gaussian Convolution
/// Algorithms" (IPOL, 2013). Three integer-radius box passes converge
/// quickly to a Gaussian-shaped point-spread function.
///
/// Shared by the guided filter, clarity, dehaze and edge_mask. Six 1-D passes
/// (3 H + 3 V); a per-row rayon dispatch for the vertical passes costs ~13×
/// the horizontal pass on 24 MP, so the vertical passes run as horizontal ones
/// on a cache-blocked transpose. The H and V boxes commute, so they are grouped
/// H,H,H | transpose | V,V,V | transpose: same convolution, two transposes.
/// Only the f32 round-off order changes (≈1e-6 abs, bounded by
/// `box_blur_matches_reference_random`).
pub fn box_blur_3pass(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    let radii = compute_box_radii_for_sigma(sigma, 3);
    if radii.iter().all(|&r| r == 0) {
        // All radii 0 ⇒ identity.
        return src.to_vec();
    }
    // Horizontal passes in natural orientation, all three radii fused per row
    // (box_axis_fused). One pair of planes ping-pongs through all four passes.
    debug_assert_eq!(src.len(), w * h);
    let mut first = vec![0.0f32; src.len()];
    let mut second = vec![0.0f32; src.len()];
    box_axis_fused_into(src, &mut first, w, &radii);
    // Vertical passes = horizontal passes on the transpose (h wide, w tall),
    // then transpose back. Per-column arithmetic is the same sliding window as
    // a direct vertical pass, only coarse row-parallel and cache-local.
    transpose_into(&first, &mut second, w, h); // h wide, w tall
    box_axis_fused_into(&second, &mut first, h, &radii);
    transpose_into(&first, &mut second, h, w);
    second
}

fn box_blur_3pass_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    if w == 0 || h == 0 {
        return (!should_abort()).then(|| src.to_vec());
    }
    let radii = compute_box_radii_for_sigma(sigma, 3);
    if radii.iter().all(|&radius| radius == 0) {
        return (!should_abort()).then(|| src.to_vec());
    }
    debug_assert_eq!(src.len(), w * h);
    let mut first = vec![0.0; src.len()];
    let mut second = vec![0.0; src.len()];
    box_axis_fused_cancellable_into(src, &mut first, w, &radii, should_abort)?;
    transpose_cancellable_into(&first, &mut second, w, h, should_abort)?;
    box_axis_fused_cancellable_into(&second, &mut first, h, &radii, should_abort)?;
    transpose_cancellable_into(&first, &mut second, h, w, should_abort)?;
    Some(second)
}

/// The (up to) three box radii along the row axis, fused per row: each row runs
/// the whole radius sequence while L1-resident, ping-ponging with a per-worker
/// scratch row, which saves two full-res intermediates per axis. Bit-identical:
/// rows are independent and each pass runs [`box_row`] in the same radius order.
fn box_axis_fused(src: &[f32], w: usize, h: usize, radii: &[usize]) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    box_axis_fused_into(src, &mut out, w, radii);
    out
}

fn box_axis_fused_into(src: &[f32], out: &mut [f32], w: usize, radii: &[usize]) {
    debug_assert_eq!(out.len(), src.len());
    let active: Vec<usize> = radii.iter().copied().filter(|&r| r > 0).collect();
    out.par_chunks_mut(w).zip(src.par_chunks(w)).for_each_init(
        || vec![0.0f32; w],
        |tmp, (orow, srow)| run_box_seq_row(srow, orow, tmp, &active),
    );
}

fn box_axis_fused_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    radii: &[usize],
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    let mut out = vec![0.0; w * h];
    box_axis_fused_cancellable_into(src, &mut out, w, radii, should_abort)?;
    Some(out)
}

fn box_axis_fused_cancellable_into(
    src: &[f32],
    out: &mut [f32],
    w: usize,
    radii: &[usize],
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<()> {
    let active: Vec<usize> = radii.iter().copied().filter(|&radius| radius > 0).collect();
    if !process_row_bands(out, w, should_abort, |y, row| {
        let mut scratch = vec![0.0; w];
        run_box_seq_row(&src[y * w..y * w + w], row, &mut scratch, &active);
    }) {
        return None;
    }
    Some(())
}

/// Ping-pong the active radius sequence `src → … → out` through `tmp` (all
/// single rows of equal length) so the last pass always lands in `out`.
/// Shared by [`box_axis_fused`] and the fused self-guided pipeline — every
/// caller runs the exact same [`box_row`] sequence.
fn run_box_seq_row(src: &[f32], out: &mut [f32], tmp: &mut [f32], active: &[usize]) {
    match *active {
        [r1] => box_row(src, out, r1),
        [r1, r2] => {
            box_row(src, tmp, r1);
            box_row(tmp, out, r2);
        }
        [r1, r2, r3] => {
            box_row(src, out, r1);
            box_row(out, tmp, r2);
            box_row(tmp, out, r3);
        }
        _ => unreachable!("1..=3 active box radii"),
    }
}

/// Cache-blocked transpose of a `w`×`h` row-major plane into `h`×`w`
/// (`out[x*h + y] = src[y*w + x]`). 32×32 tiles keep the strided axis
/// cache-resident; parallel over disjoint bands of output rows, so no two tasks
/// write the same cell.
fn transpose(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut out = vec![0.0f32; w * h];
    transpose_into(src, &mut out, w, h);
    out
}

fn transpose_into(src: &[f32], out: &mut [f32], w: usize, h: usize) {
    debug_assert_eq!(src.len(), w * h);
    debug_assert_eq!(out.len(), src.len());
    const TILE: usize = 32;
    // Each chunk = up to TILE output rows (source columns x0..), every output
    // row `h` long and contiguous; disjoint across chunks (h divides every
    // chunk length, so the column count is exact).
    out.par_chunks_mut(TILE * h)
        .enumerate()
        .for_each(|(band, obuf)| {
            let x0 = band * TILE;
            let bw = obuf.len() / h; // columns in this band (TILE, or fewer at the edge)
            for y0 in (0..h).step_by(TILE) {
                let y1 = (y0 + TILE).min(h);
                for xl in 0..bw {
                    let x = x0 + xl;
                    let orow = &mut obuf[xl * h..xl * h + h];
                    for y in y0..y1 {
                        orow[y] = src[y * w + x];
                    }
                }
            }
        });
}

fn transpose_cancellable(
    src: &[f32],
    w: usize,
    h: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    if w == 0 || h == 0 {
        return (!should_abort()).then(|| src.to_vec());
    }
    let mut out = vec![0.0; w * h];
    transpose_cancellable_into(src, &mut out, w, h, should_abort)?;
    Some(out)
}

fn transpose_cancellable_into(
    src: &[f32],
    out: &mut [f32],
    w: usize,
    h: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<()> {
    if !process_row_bands(out, h, should_abort, |x, row| {
        for (y, value) in row.iter_mut().enumerate() {
            *value = src[y * w + x];
        }
    }) {
        return None;
    }
    Some(())
}

pub(crate) fn compute_box_radii_for_sigma(sigma: f32, n: usize) -> Vec<usize> {
    // Wells 1986 closed-form: pick ideal width, snap to integers around it.
    let n_f = n as f32;
    let w_ideal = ((12.0 * sigma * sigma / n_f) + 1.0).sqrt();
    let mut w_l = w_ideal.floor() as i32;
    if w_l % 2 == 0 {
        w_l -= 1;
    }
    let w_u = w_l + 2;
    let m = (((12.0 * sigma * sigma)
        - (n_f * (w_l * w_l) as f32)
        - (4.0 * n_f * w_l as f32)
        - (3.0 * n_f))
        / (-4.0 * w_l as f32 - 4.0))
        .round() as i32;
    (0..n)
        .map(|i| {
            let width = if (i as i32) < m { w_l } else { w_u };
            ((width.max(1) - 1) / 2) as usize
        })
        .collect()
}

// Whole-plane 1-D box pass along the row axis, kept for the test reference
// (box_blur_3pass_ref); the per-row arithmetic is box_row. O(N) running-window
// sum with clamp-to-edge addressing; the accumulator is f64 so the incremental
// add/subtract cannot drift from a fresh per-pixel sum.
#[cfg(test)]
fn box_blur_h(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, srow)| box_row(srow, orow, r));
    out
}

/// The single-row 1-D box pass shared by [`box_blur_h`] and
/// [`box_axis_fused`].
#[inline]
fn box_row(srow: &[f32], orow: &mut [f32], r: usize) {
    let w = srow.len();
    let win = (2 * r + 1) as f64;
    let wm1 = w as isize - 1;
    // Window sum at x=0 (offsets -r..=r clamped into [0,w-1]).
    let mut sum = 0.0f64;
    for k in -(r as isize)..=(r as isize) {
        sum += srow[k.clamp(0, wm1) as usize] as f64;
    }
    orow[0] = (sum / win) as f32;
    // running-sum index feeds offset arithmetic (x±r); not a plain container walk
    #[allow(clippy::needless_range_loop)]
    for x in 1..w {
        let leave = ((x as isize - 1) - r as isize).clamp(0, wm1) as usize;
        let enter = (x as isize + r as isize).clamp(0, wm1) as usize;
        sum += srow[enter] as f64 - srow[leave] as f64;
        orow[x] = (sum / win) as f32;
    }
}

/// The exact-gaussian (kernel, radius) pair for a given σ — the `r = ⌈3σ⌉`
/// truncation rule shared by [`gaussian_blur_exact`] and its GPU port.
pub(crate) fn gaussian_kernel_for_sigma(sigma: f32) -> (Vec<f32>, usize) {
    let r = ((sigma * 3.0).ceil() as usize).max(1);
    (build_kernel(sigma, r), r)
}

fn build_kernel(sigma: f32, r: usize) -> Vec<f32> {
    let size = 2 * r + 1;
    let two_sigma_sq = 2.0 * sigma * sigma;
    let mut kernel = Vec::with_capacity(size);
    let mut sum = 0.0_f32;
    for i in 0..size {
        let x = i as isize - r as isize;
        let v = (-(x as f32 * x as f32) / two_sigma_sq).exp();
        kernel.push(v);
        sum += v;
    }
    for v in &mut kernel {
        *v /= sum;
    }
    kernel
}

#[cfg(test)]
#[path = "filters_tests.rs"]
mod tests;
