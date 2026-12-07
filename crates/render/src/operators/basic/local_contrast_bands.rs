// File - local_contrast_bands.rs - Texture + Clarity (two unsharp local-contrast bands) on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: Texture + Clarity, two local-contrast bands at different radii
// (fine texture sigma 3, broad clarity sigma 40 with midtone weighting) over
// an edge-preserving guided base. Original RedLnx implementation.
//
// The amplitude taper follows the form of darktable's local-laplacian
// `curve_scalar` (common/locallaplacian.c, GPL-3.0+ → AGPL-compatible;
// https://github.com/darktable-org/darktable), no darktable code copied:
//   boost(c) = strength * c * exp(-c^2 * 3 / (2 * tau^2))
// with `c` the deviation from the local base: about linear for fine detail,
// decaying to 0 on hard edges, so edges do not ring. RedLnx code: AGPL-3.0.
//
// X-Trans guard: the texture band (sigma ~3 px) sits on the Markesteijn
// demosaic-maze scale and would amplify it into worms. The edge mask is the
// guard; the taper does not replace it, because the maze is small-|c| where
// the taper is ~1. Dropping the mask re-amplifies the maze on Fuji.
//
// Every sigma is native px, multiplied by the pipe [`DetailScale`] so a slider
// covers the same fraction of the frame at every preview tier and at export.
// A band whose scaled sigma falls below `DetailScale::MIN_EFFECTIVE_PX` is
// skipped.

use rayon::prelude::*;
use redlnx_common::utils::smoothstep;

use crate::filters::{
    edge_mask_cancellable, extract_luma_cancellable, guided_filter_self_cancellable,
};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

/// Edge-mask smoothing sigma (px), just above the ~3 px X-Trans maze scale:
/// the maze in flat areas averages out (mask -> 0) while real edges and texture
/// keep mask -> 1.
pub(crate) const EDGE_MASK_SIGMA: f32 = 4.0;

/// Texture band sigma (native px): fine detail emphasis.
pub(crate) const TEXTURE_SIGMA: f32 = 3.0;
/// Clarity band sigma (native px): midtone local contrast.
pub(crate) const CLARITY_SIGMA: f32 = 40.0;

/// Guided-base epsilon (scene-linear luma² units) for the clarity base: windows
/// with variance ≫ eps stay in the base (not boosted, no halo), ≪ eps go to the
/// detail layer.
///
/// A self-guided base leaks `A·eps/(A²/4 + eps)` of a step of amplitude `A`
/// into the detail layer, peaking at `√eps` for `A = 2√eps`. If that peak sits
/// near the taper maximum (`τ/√3`), the worst-case edge is boosted hardest.
///
/// Measured on cube-root luma, where an edge's variance is about 0.3x its
/// linear one: 0.0006 keeps broad edges in the base (halo beside the strongest
/// edges 0.059 -> 0.037 on a Bayer frame, 0.048 -> 0.024 on an X-Trans one).
/// Lowering eps also lowers bite; [`DEFAULT_CLARITY_STRENGTH`] compensates and
/// was fitted with this value.
pub(crate) const CLARITY_GUIDE_EPS: f32 = 0.0006;

/// Guided-base epsilon for the texture base; same leak algebra as
/// [`CLARITY_GUIDE_EPS`].
///
/// The hardest step is the amplitude whose leak lands on the taper knee, where
/// the kick reaches `0.35·τ = 0.042`: harmless on a midtone, but it drives a
/// near-black side (0.02 linear) negative. On a step over a 0.02 base, 0.01
/// crushes at every amplitude from 0.08 to 0.80; 0.001 never goes negative.
///
/// Measured at texture 100, native export: crushed pixels 4 375 → 485 on
/// a CR2, 11 454 → 968 on a RAF (clustered in beard and
/// fur, not speckle), at the cost of 22-35 % less mean bite off the rim.
///
/// The edge mask, not the guided base, remains the X-Trans guard.
pub(crate) const TEXTURE_GUIDE_EPS: f32 = 0.001;

/// Detail-taper scale `tau` (scene-linear luma units) per band, darktable's
/// `sigma` in `curve_scalar`: deviations `|c| < tau` are boosted about
/// linearly, `|c| >> tau` (edges) are left alone. Texture uses a small tau,
/// clarity a larger one so broad tonal modulation still counts. Tuned by eye.
/// Peak |kick| = strength · 0.35 · tau at |c| = tau/√3, so no hard cap is
/// needed.
const DEFAULT_TEXTURE_DETAIL_SIGMA: f32 = 0.12;
const DEFAULT_CLARITY_DETAIL_SIGMA: f32 = 0.40;

/// Per-band gain: normalised slider × this.
///
/// Measured on single-lever reference renders (Clarity/Texture +100) of a
/// Bayer (D5100 ISO 2500) and an X-Trans (X-H2 ISO 2500) frame, with
/// [`CLARITY_GUIDE_EPS`]: clarity 3.0 matches the per-tone detail gain
/// (shadows x2.2 vs x2.4, midtones x1.9-2.6 vs x1.8-2.0) with half the halo
/// beside the strongest edges; texture 1.0 already tracks it without adding
/// shadow noise. Only the + side of clarity reaches this operator (negative is
/// clamped in `basic/clarity.rs`).
const DEFAULT_TEXTURE_STRENGTH: f32 = 1.0;
const DEFAULT_CLARITY_STRENGTH: f32 = 3.0;

pub(crate) fn clarity_guide_eps() -> f32 {
    CLARITY_GUIDE_EPS
}

pub(crate) fn texture_guide_eps() -> f32 {
    TEXTURE_GUIDE_EPS
}

pub(crate) fn texture_detail_sigma() -> f32 {
    DEFAULT_TEXTURE_DETAIL_SIGMA
}

pub(crate) fn clarity_detail_sigma() -> f32 {
    DEFAULT_CLARITY_DETAIL_SIGMA
}

pub(crate) fn texture_strength_mul() -> f32 {
    DEFAULT_TEXTURE_STRENGTH
}

pub(crate) fn clarity_strength_mul() -> f32 {
    DEFAULT_CLARITY_STRENGTH
}

/// Texture + Clarity sliders, normalised from -100..+100 to `[-1.0, 1.0]`.
#[derive(Debug, Clone, Copy)]
pub struct LocalContrastBandsParams {
    /// Fine high-frequency local contrast.
    pub texture: f32,
    /// Midtone-weighted broad local contrast.
    pub clarity: f32,
}

impl Default for LocalContrastBandsParams {
    fn default() -> Self {
        Self {
            texture: 0.0,
            clarity: 0.0,
        }
    }
}

/// Clarity midtone weight `sin(πx)`: 0 at black and white, half-max width
/// ~0.67, so clarity acts across zones 3-7 (`sin²` covered only around zone 5).
#[inline]
fn midtone_mask(l: f32) -> f32 {
    let lc = l.clamp(0.0, 1.0);
    (lc * std::f32::consts::PI).sin()
}

/// Highlight floor for the clarity weight: `sin` reaches 0 at white (0.037 at
/// luma 0.90), which kills clarity on bright content. A plateau of
/// `CLARITY_HL_FLOOR` fades in over `[HL_FLOOR_ON, HL_FLOOR_FLAT]` and back out
/// over `[HL_CLIP_FADE_ON, HL_CLIP_FADE_OUT]`, so clipped white is never pushed.
/// Only the weight changes; the kick stays equal-channel.
const CLARITY_HL_FLOOR: f32 = 0.30;
const HL_FLOOR_ON: f32 = 0.75;
const HL_FLOOR_FLAT: f32 = 0.90;
const HL_CLIP_FADE_ON: f32 = 1.05;
const HL_CLIP_FADE_OUT: f32 = 1.20;

pub(crate) fn clarity_hl_floor() -> f32 {
    CLARITY_HL_FLOOR
}

/// Clarity luma weight: midtone `sin`, floored in the highlights. `hl_floor` is
/// read once per apply by the caller.
#[inline]
fn clarity_luma_mask(p: f32, hl_floor: f32) -> f32 {
    // Midtones on the perceptual scale; the highlight floor and its clip fade
    // are about scene-linear headroom, so they read linear luma.
    let l = p * p * p;
    let floor = hl_floor
        * smoothstep(HL_FLOOR_ON, HL_FLOOR_FLAT, l)
        * (1.0 - smoothstep(HL_CLIP_FADE_ON, HL_CLIP_FADE_OUT, l));
    midtone_mask(p).max(floor)
}

/// Apply Texture + Clarity to the scene-linear Rec.2020 f32 buffer.
///
/// Both bands boost `c = p - guided_base` on cube-root luma `p`:
/// `kick = strength * detail_taper(c, tau) * [midtone] * edge_mask`, applied
/// along the pixel's chromaticity (`color::add_perceptual_delta`). One luma and
/// one edge mask serve both bands; the mask is the X-Trans guard and is not
/// optional.
///
/// Sigmas are native px multiplied by `scale`; a band whose scaled sigma is
/// below the identity threshold is skipped. At [`DetailScale::NATIVE`] the
/// output is byte-identical to the unscaled operator.
pub fn apply(image: &mut LinearImage, params: &LocalContrastBandsParams, scale: DetailScale) {
    let _ = apply_cancellable(image, params, scale, &|| false);
}

pub fn apply_cancellable(
    image: &mut LinearImage,
    params: &LocalContrastBandsParams,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let tex = params.texture.clamp(-1.0, 1.0);
    let clar = params.clarity.clamp(-1.0, 1.0);

    // `Some(sigma)`: slider engaged and the scaled sigma still resolves.
    let tex_band = scale.px_or_skip(TEXTURE_SIGMA).filter(|_| tex.abs() > 1e-4);
    let clar_band = scale
        .px_or_skip(CLARITY_SIGMA)
        .filter(|_| clar.abs() > 1e-4);
    if tex_band.is_none() && clar_band.is_none() {
        return !should_abort();
    }

    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return !should_abort();
    }

    // The mask sigma is floored, not skippable: it gates both kicks, and losing
    // it would drop the X-Trans guard while the bands still write.
    let Some(luma) = extract_luma_cancellable(image, should_abort) else {
        return false;
    };
    // Cube-root luma: in scene-linear the shadows squeeze into a sliver, their
    // texture reads as sub-threshold and highlight texture tapers as edges.
    let luma: Vec<f32> = luma.par_iter().map(|v| v.max(0.0).cbrt()).collect();
    let Some(mask) =
        edge_mask_cancellable(&luma, w, h, scale.px_floored(EDGE_MASK_SIGMA), should_abort)
    else {
        return false;
    };
    let tau_tex = texture_detail_sigma();
    let tau_clar = clarity_detail_sigma();

    // Texture: guided base keeps sharp edges out of the detail layer (halo-free).
    // The X-Trans maze is low-variance, so it lands in the detail layer: the edge
    // mask stays its guard.
    let texture_base = if let Some(sigma) = tex_band {
        let Some(base) =
            guided_filter_self_cancellable(&luma, w, h, sigma, texture_guide_eps(), should_abort)
        else {
            return false;
        };
        Some(base)
    } else {
        None
    };
    // Clarity: guided base keeps broad tonal edges out of the detail layer.
    let clarity_base = if let Some(sigma) = clar_band {
        let Some(base) =
            guided_filter_self_cancellable(&luma, w, h, sigma, clarity_guide_eps(), should_abort)
        else {
            return false;
        };
        Some(base)
    } else {
        None
    };
    let tex_strength = tex * texture_strength_mul();
    let clar_strength = clar * clarity_strength_mul();
    let hl_floor = clarity_hl_floor();

    // One fused pass for both bands. Each band keeps its own `+=` in band order
    // (texture, then clarity), which fixes the f32 rounding sequence.
    crate::filters::process_row_bands(&mut image.pixels, w, should_abort, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * w + x;
            // Both kicks read the original luma and apply together, as the GPU does.
            let mut kick = 0.0;
            if let Some(base) = texture_base.as_deref() {
                // Two-sided: negative texture subtracts the tapered detail (soften).
                let c = luma[i] - base[i];
                kick += tex_strength * detail_taper(c, tau_tex) * mask[i];
            }
            if let Some(base) = clarity_base.as_deref() {
                // Midtone-weighted, with the highlight floor of `clarity_luma_mask`.
                let c = luma[i] - base[i];
                kick += clar_strength
                    * detail_taper(c, tau_clar)
                    * clarity_luma_mask(luma[i], hl_floor)
                    * mask[i];
            }
            *px = crate::color::add_perceptual_delta(*px, luma[i], kick);
        }
    })
}

/// darktable's detail-enhancement term, form of `curve_scalar` in
/// common/locallaplacian.c (GPL-3.0+ → AGPL-compatible; no code copied):
///
///   enhance(c) = c * exp(-c^2 * 3 / (2 * tau^2))
///
/// `c = luma - guided_base`, `tau` the amplitude knee. About `c` for fine
/// texture, → 0 on hard edges; bounded by `0.35*tau` at `|c| = tau/sqrt(3)`.
/// Odd in `c`. `tau <= 0` returns 0.
#[inline]
fn detail_taper(c: f32, tau: f32) -> f32 {
    if tau <= 0.0 {
        return 0.0;
    }
    // darktable's gaussian variance is sigma^2/3: exp(-c^2 / (2 * sigma^2/3)).
    let inv = 1.5 / (tau * tau);
    c * (-(c * c) * inv).exp()
}
