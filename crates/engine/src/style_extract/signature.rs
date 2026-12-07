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
// The look signature: the per-cluster colour/tone fingerprint as
// distributional statistics in OkLab. Paired with a neutral reference
// (neutral.rs) it reads as the edit's deviation from neutral.
//
// Captured:
//   * per-luma-band chroma  — mean (a,b) = colour cast / split-tone; std (a,b)
//     = saturation. Per band, so a teal-shadow / warm-highlight split shows up
//     as a different mean in the shadow vs highlight band.
//   * tonal anchors black/mid/white — robust percentiles of OkLab L (the
//     luma CDF), i.e. lifted blacks, exposure, highlight roll.
//   * global cast (a,b) and mean chroma: white-balance bias and overall
//     saturation, for diagnostics and the consistency metric.
//
// Limits: colour/tone only and distributional. No spatial edits (dodge/burn,
// local contrast, vignetting), no grain, no hue-selective moves (bands are by
// luma). Without the RAW the scene's own colour cannot be subtracted (see
// module docs).

use redlnx_render::oklab::linear_srgb_to_oklab;

/// Luma bands the chroma statistics are bucketed into (band 0 = darkest).
/// 8 separates a shadow/mid/highlight split-tone without starving bands of
/// samples on a small thumbnail.
pub const N_BANDS: usize = 8;

/// OkLab chroma statistics for one luma band.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandStats {
    pub mean_a: f32,
    pub mean_b: f32,
    pub std_a: f32,
    pub std_b: f32,
}

/// The distributional colour/tone fingerprint of a set of pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct LookSignature {
    /// Per-luma-band OkLab chroma stats (index 0 = darkest, N-1 = brightest).
    pub bands: [BandStats; N_BANDS],
    /// Robust tonal anchors in OkLab L: black = p02, mid = p50, white = p98.
    pub black: f32,
    pub mid: f32,
    pub white: f32,
    /// Mean chroma sqrt(a^2 + b^2) — overall saturation level.
    pub mean_chroma: f32,
    /// Global (a, b) bias — the white-balance / colour cast.
    pub cast_a: f32,
    pub cast_b: f32,
    /// Pixels the signature was measured on.
    pub sample_count: usize,
}

/// Band index for an OkLab L in `[0, 1]`.
#[inline]
pub fn band_index(l: f32) -> usize {
    ((l.clamp(0.0, 1.0) * N_BANDS as f32).floor() as usize).min(N_BANDS - 1)
}

/// Measure the [`LookSignature`] of scene-linear sRGB pixels.
pub fn signature_from_linear(pixels: &[[f32; 3]]) -> LookSignature {
    // f64 accumulators: a thumbnail is ~10^4-10^5 px and the variance is a
    // small-difference-of-squares, so f32 sums would lose precision.
    let mut sum_a = [0.0f64; N_BANDS];
    let mut sum_b = [0.0f64; N_BANDS];
    let mut sum_a2 = [0.0f64; N_BANDS];
    let mut sum_b2 = [0.0f64; N_BANDS];
    let mut count = [0usize; N_BANDS];

    let mut all_l: Vec<f32> = Vec::with_capacity(pixels.len());
    let (mut g_a, mut g_b, mut g_c) = (0.0f64, 0.0f64, 0.0f64);

    for px in pixels {
        let lab = linear_srgb_to_oklab(px[0], px[1], px[2]);
        let (l, a, b) = (lab[0], lab[1], lab[2]);
        let bi = band_index(l);
        sum_a[bi] += a as f64;
        sum_b[bi] += b as f64;
        sum_a2[bi] += (a * a) as f64;
        sum_b2[bi] += (b * b) as f64;
        count[bi] += 1;
        all_l.push(l);
        g_a += a as f64;
        g_b += b as f64;
        g_c += ((a * a + b * b).sqrt()) as f64;
    }

    let mut bands = [BandStats::default(); N_BANDS];
    for i in 0..N_BANDS {
        if count[i] > 0 {
            let c = count[i] as f64;
            let ma = sum_a[i] / c;
            let mb = sum_b[i] / c;
            bands[i] = BandStats {
                mean_a: ma as f32,
                mean_b: mb as f32,
                std_a: (sum_a2[i] / c - ma * ma).max(0.0).sqrt() as f32,
                std_b: (sum_b2[i] / c - mb * mb).max(0.0).sqrt() as f32,
            };
        }
    }
    fill_empty_bands(&mut bands, &count);

    all_l.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let n = pixels.len().max(1) as f64;
    LookSignature {
        bands,
        black: percentile(&all_l, 0.02),
        mid: percentile(&all_l, 0.50),
        white: percentile(&all_l, 0.98),
        mean_chroma: (g_c / n) as f32,
        cast_a: (g_a / n) as f32,
        cast_b: (g_b / n) as f32,
        sample_count: pixels.len(),
    }
}

impl LookSignature {
    /// Band stats at an arbitrary OkLab L, linearly interpolated between the
    /// two nearest band centres, so the baked LUT has no band-boundary steps.
    pub fn band_at(&self, l: f32) -> BandStats {
        // Band centre i sits at (i + 0.5) / N; shift L into centre space.
        let x = (l.clamp(0.0, 1.0) * N_BANDS as f32 - 0.5).clamp(0.0, (N_BANDS - 1) as f32);
        let i0 = x.floor() as usize;
        let i1 = (i0 + 1).min(N_BANDS - 1);
        let t = x - i0 as f32;
        lerp_band(self.bands[i0], self.bands[i1], t)
    }

    /// One-line diagnostic summary for the dump.
    pub fn summary(&self) -> String {
        format!(
            "tone[blk {:.3} mid {:.3} wht {:.3}]  cast(a {:+.3} b {:+.3})  chroma {:.3}  n={}",
            self.black,
            self.mid,
            self.white,
            self.cast_a,
            self.cast_b,
            self.mean_chroma,
            self.sample_count
        )
    }
}

fn lerp_band(p: BandStats, q: BandStats, t: f32) -> BandStats {
    let l = |a: f32, b: f32| a + (b - a) * t;
    BandStats {
        mean_a: l(p.mean_a, q.mean_a),
        mean_b: l(p.mean_b, q.mean_b),
        std_a: l(p.std_a, q.std_a),
        std_b: l(p.std_b, q.std_b),
    }
}

/// Fill bands that saw no pixels with the nearest populated band's stats, so
/// the transform never reads a zeroed (false-neutral) band. A fully empty
/// signature is left at defaults.
pub(super) fn fill_empty_bands(bands: &mut [BandStats; N_BANDS], count: &[usize; N_BANDS]) {
    if count.iter().all(|&c| c == 0) {
        return;
    }
    for i in 0..N_BANDS {
        if count[i] > 0 {
            continue;
        }
        // Nearest populated band by index distance.
        let mut best = None;
        for d in 1..N_BANDS {
            if i >= d && count[i - d] > 0 {
                best = Some(i - d);
                break;
            }
            if i + d < N_BANDS && count[i + d] > 0 {
                best = Some(i + d);
                break;
            }
        }
        if let Some(j) = best {
            bands[i] = bands[j];
        }
    }
}

/// Value at quantile `q` (`0..=1`) of an ascending-sorted slice.
fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (q.clamp(0.0, 1.0) * (sorted.len() - 1) as f32).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

// --- test-only synthetic look generator, shared with lut.rs / mod.rs tests ---

/// Deterministic synthetic pixels carrying a known look, for tests:
/// a grey ramp over the full L range with a small natural chroma spread, then
/// an edit applied in OkLab — `black_lift` raises the floor (lifted blacks),
/// `warm_b` adds a +b (warm) cast, `sat_gain` scales chroma (saturation).
/// `black_lift = 0, warm_b = 0, sat_gain = 1` is the neutral baseline.
#[cfg(test)]
pub(crate) fn synth_look_pixels(
    n: usize,
    black_lift: f32,
    warm_b: f32,
    sat_gain: f32,
) -> Vec<[f32; 3]> {
    use redlnx_render::oklab::oklab_to_linear_srgb;
    let denom = (n.max(2) - 1) as f32;
    (0..n)
        .map(|i| {
            let base_l = i as f32 / denom; // 0..1
            // Golden-angle hue rotation gives a deterministic, zero-mean chroma
            // spread (so the neutral baseline really has ~0 cast).
            let theta = i as f32 * 2.399_963_2;
            let base_c = 0.03;
            let l = black_lift + (1.0 - black_lift) * base_l;
            let a = base_c * theta.cos() * sat_gain;
            let b = base_c * theta.sin() * sat_gain + warm_b;
            let lin = oklab_to_linear_srgb(l, a, b);
            [
                lin[0].clamp(0.0, 1.0),
                lin[1].clamp(0.0, 1.0),
                lin[2].clamp(0.0, 1.0),
            ]
        })
        .collect()
}
