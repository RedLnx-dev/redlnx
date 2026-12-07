// File - contrast_equalizer.rs - à-trous wavelet contrast equalizer (Mood panel): per-frequency-band contrast on 3 channels (luma / chroma / edge)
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
// Algorithm: darktable's "contrast equalizer" (src/iop/atrous.c, GPL-3.0+,
// https://github.com/darktable-org/darktable) — a multi-scale equalizer on the
// à-trous wavelet decomposition: raise/lower contrast PER SPATIAL-FREQUENCY BAND
// (coarse → fine) on three separate channels. Absorbed into AGPL; the IDEA is ported, NO darktable code
// is copied. RedLnx code: AGPL-3.0.
//
// Distinct from the tone equalizer (`colour::tone_log`, per EV zone) and from
// `local_contrast_bands` (2-band guided-filter unsharp).
// The à-trous primitive is
// `crate::wavelet`; this operator drives three channels on it.
//
// The three channels, all per-octave gains (1.0 = neutral):
//   - LUMA:   scale each luma detail octave.
//   - CHROMA: scale each Cb/Cr detail octave (Rec.2020 YCbCr), luma preserved.
//   - EDGE:   extra luma gain on high-activity coefficients only, so flats are
//             left alone and nothing halos. The luma decomposition is itself
//             edge-aware (bilateral low-pass), so a hard step stays in the base.
//
// All gains 1.0 (`Default`) returns before touching a pixel.

use rayon::prelude::*;

use crate::pipeline::LinearImage;
use crate::wavelet;

/// Number of à-trous octaves the equalizer exposes. Six octaves span ~1 px
/// (finest, `s = 0`) to ~64 px (coarsest band, `s = 5`) of spatial detail on a
/// native-resolution frame. darktable's atrous caps its band count by ROI size
/// the same way.
pub const NUM_SCALES: usize = 6;

/// Edge-aware range σ (scene-linear luma units) for the LUMA à-trous low-pass.
/// The bilateral weight `exp(-(Δluma)²/(2σ²))` keeps a tonal edge whose contrast
/// exceeds ~σ in the coarse layer (detail there ≈ 0), so per-band boosts don't
/// ring it.
pub(crate) const LUMA_EDGE_SIGMA: f32 = 0.10;

/// Coefficient magnitude (luma units) at which the EDGE channel reaches full
/// authority. `edge_weight(d)` ramps 0 → 1 over `|d| ∈ [0, EDGE_ACTIVITY]`, so
/// smooth gradients (small `|d|`) get no edge gain.
pub(crate) const EDGE_ACTIVITY: f32 = 0.04;

/// A gain is "active" when it departs from unity by more than this. Below it the
/// channel is treated as neutral (its octave skipped), so an all-neutral operator
/// is a byte-identical no-op.
pub(crate) const ACTIVE_EPS: f32 = 1.0e-4;

/// Per-band gains for the three channels of the contrast equalizer. Each array
/// is finest-octave-first (`[0]` = ~1 px detail, `[NUM_SCALES-1]` = coarsest).
/// A gain of `1.0` is neutral; `> 1.0` raises that band's contrast, `< 1.0`
/// lowers it. `Default` (all `1.0`) is OFF.
#[derive(Debug, Clone, Copy)]
pub struct ContrastEqualizerParams {
    /// Luma contrast per frequency band.
    pub luma: [f32; NUM_SCALES],
    /// Chroma (Cb/Cr) contrast per frequency band.
    pub chroma: [f32; NUM_SCALES],
    /// Edge-selective luma sharpen per frequency band.
    pub edge: [f32; NUM_SCALES],
}

impl Default for ContrastEqualizerParams {
    fn default() -> Self {
        Self {
            luma: [1.0; NUM_SCALES],
            chroma: [1.0; NUM_SCALES],
            edge: [1.0; NUM_SCALES],
        }
    }
}

impl ContrastEqualizerParams {
    fn luma_active(&self) -> bool {
        band_active(&self.luma) || band_active(&self.edge)
    }

    fn chroma_active(&self) -> bool {
        band_active(&self.chroma)
    }

    /// The operator's own identity gate, so a caller that must know whether
    /// this pass writes reads the same condition [`apply`] returns on.
    pub fn is_identity(&self) -> bool {
        !self.luma_active() && !self.chroma_active()
    }
}

fn band_active(gains: &[f32; NUM_SCALES]) -> bool {
    gains.iter().any(|g| (g - 1.0).abs() > ACTIVE_EPS)
}

/// Apply the contrast equalizer to the scene-linear buffer. Identity (byte for
/// byte) when every channel is neutral.
pub fn apply(image: &mut LinearImage, params: &ContrastEqualizerParams) {
    let luma_active = params.luma_active();
    let chroma_active = params.chroma_active();
    if params.is_identity() {
        return;
    }
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    // 1) CHROMA first: rebuilds each pixel from equalized Cb/Cr with the ORIGINAL
    //    luma, so luma is preserved and the luma pass below can reuse it.
    if chroma_active {
        apply_chroma(image, &params.chroma, w, h);
    }

    // 2) LUMA + EDGE: add an equal-channel luma delta on top (chroma-safe).
    if luma_active {
        apply_luma_edge(image, &params.luma, &params.edge, w, h);
    }
}

/// Luma-contrast + edge-selective sharpen, added as an equal R/G/B delta so
/// chroma is preserved by construction.
fn apply_luma_edge(
    image: &mut LinearImage,
    luma_gain: &[f32; NUM_SCALES],
    edge_gain: &[f32; NUM_SCALES],
    w: usize,
    h: usize,
) {
    let orig_luma: Vec<f32> = image.pixels.par_iter().map(|p| luma(*p)).collect();
    let pyr = wavelet::decompose(&orig_luma, w, h, NUM_SCALES, Some(LUMA_EDGE_SIGMA));

    // Reconstruct new luma with a per-band, per-pixel effective gain:
    //   g_eff = luma_gain[s] + (edge_gain[s] - 1) * edge_weight(|detail|)
    // edge_gain = 1 contributes nothing (neutral); >1 lifts only high-activity
    // coefficients (edges/texture), leaving flats alone (halo-free).
    let mut new_luma = pyr.residual.clone();
    for (s, detail) in pyr.details.iter().enumerate() {
        let gl = luma_gain[s];
        let ge = edge_gain[s];
        let edge_extra = ge - 1.0;
        new_luma
            .par_iter_mut()
            .zip(detail.par_iter())
            .for_each(|(o, &d)| {
                let g = gl + edge_extra * edge_weight(d);
                *o += g * d;
            });
    }

    image
        .pixels
        .par_iter_mut()
        .zip(orig_luma.par_iter())
        .zip(new_luma.par_iter())
        .for_each(|((px, &l0), &l1)| {
            let delta = l1 - l0;
            *px = crate::color::add_luma_delta(*px, delta);
        });
}

/// Chroma-contrast per band on the Cb/Cr planes (Rec.2020 YCbCr). Luma (Y) is
/// left exactly as-is, so this pass never shifts brightness.
///
/// Each band is taken between two levels of the pyramid carried to the pixel's
/// own luma (`noise_reduction::chroma_luma_scale`): a level's chromaticity, not
/// its absolute chroma, which a saturated light spreads onto its darker
/// surround, where an amplified band drives channels negative. Gains of 1
/// still rebuild the pixel's own chroma.
fn apply_chroma(image: &mut LinearImage, chroma_gain: &[f32; NUM_SCALES], w: usize, h: usize) {
    use crate::operators::basic::vibrance_saturation::bound_push_to_ap1;
    use crate::operators::detail::noise_reduction::chroma_luma_scale;
    let n = w * h;
    let mut y = vec![0.0_f32; n];
    let mut cb = vec![0.0_f32; n];
    let mut cr = vec![0.0_f32; n];
    for (i, px) in image.pixels.iter().enumerate() {
        let (yy, cbb, crr) = rgb_to_ycbcr(*px);
        y[i] = yy;
        cb[i] = cbb;
        cr[i] = crr;
    }
    // Chroma edges are far less halo-prone than luma; the plain linear à-trous is
    // enough and cheaper (no bilateral weight).
    let y_pyr = wavelet::decompose(&y, w, h, NUM_SCALES, None);
    let cb_pyr = wavelet::decompose(&cb, w, h, NUM_SCALES, None);
    let cr_pyr = wavelet::decompose(&cr, w, h, NUM_SCALES, None);

    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        // Levels from the residual up: level k = level k+1 + band k.
        let (mut level_y, mut level_b, mut level_r) =
            (y_pyr.residual[i], cb_pyr.residual[i], cr_pyr.residual[i]);
        let scale = chroma_luma_scale(y[i], level_y);
        let (mut coarse_b, mut coarse_r) = (level_b * scale, level_r * scale);
        let (mut out_b, mut out_r) = (coarse_b, coarse_r);
        for k in (0..NUM_SCALES).rev() {
            level_y += y_pyr.details[k][i];
            level_b += cb_pyr.details[k][i];
            level_r += cr_pyr.details[k][i];
            let (fine_b, fine_r) = if k == 0 {
                (cb[i], cr[i])
            } else {
                let scale = chroma_luma_scale(y[i], level_y);
                (level_b * scale, level_r * scale)
            };
            out_b += chroma_gain[k] * (fine_b - coarse_b);
            out_r += chroma_gain[k] * (fine_r - coarse_r);
            (coarse_b, coarse_r) = (fine_b, fine_r);
        }
        // Cb, then Cr, as the GPU composes them: each push kept inside AP1.
        let cb_pushed = bound_push_to_ap1(*px, ycbcr_to_rgb(y[i], out_b, cr[i]));
        let (luma, cb_now, _) = rgb_to_ycbcr(cb_pushed);
        *px = bound_push_to_ap1(cb_pushed, ycbcr_to_rgb(luma, cb_now, out_r));
    });
}

/// Edge-channel selectivity ramp: 0 for flat detail, 1 once `|d|` reaches
/// `EDGE_ACTIVITY`, smoothstepped between. Keeps the edge sharpen off smooth
/// gradients (no halo) and full on real structure.
#[inline]
fn edge_weight(d: f32) -> f32 {
    let t = (d.abs() / EDGE_ACTIVITY).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn luma(rgb: [f32; 3]) -> f32 {
    crate::color::luma_linear(rgb)
}

// Rec.2020 Cb/Cr scales (2*(1-Kb), 2*(1-Kr)) — the same convention the denoise's
// YCbCr split uses, kept self-consistent with the working-space luma weights.
const CB_SCALE: f32 = 2.0 * (1.0 - crate::color::LUMA_B);
const CR_SCALE: f32 = 2.0 * (1.0 - crate::color::LUMA_R);

#[inline]
fn rgb_to_ycbcr(rgb: [f32; 3]) -> (f32, f32, f32) {
    let y = luma(rgb);
    let cb = (rgb[2] - y) / CB_SCALE;
    let cr = (rgb[0] - y) / CR_SCALE;
    (y, cb, cr)
}

#[inline]
fn ycbcr_to_rgb(y: f32, cb: f32, cr: f32) -> [f32; 3] {
    let r = y + CR_SCALE * cr;
    let b = y + CB_SCALE * cb;
    let g = (y - crate::color::LUMA_R * r - crate::color::LUMA_B * b) / crate::color::LUMA_G;
    [r, g, b]
}
