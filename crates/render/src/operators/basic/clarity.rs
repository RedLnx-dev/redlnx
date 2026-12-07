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
//! Clarity dispatch.
//!
//! New edits run [`ClarityMode::HybridGate`] (`clarity_hybrid`).
//! [`ClarityMode::UnsharpBands`], the serde default and so the mode of edits
//! saved without one, couples *texture* and *clarity* on `local_contrast_bands`.
//! [`ClarityMode::LocalLaplacian`] routes *clarity* through the
//! fast-local-laplacian port (`super::local_laplacian`, bit-faithful to
//! darktable) and leaves texture on the bands operator. The mode is a per-image
//! adjustment field (`LightroomAdjustments::clarity_mode`).

use rayon::prelude::*;
use redlnx_common::ClarityMode;

use crate::filters::extract_luma;
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

use super::clarity_hybrid;
use super::contrast_texture::{self, ContrastTextureParams};
use super::local_contrast_bands::{self, LocalContrastBandsParams};
use super::local_laplacian::{LocalContrastLuma, LocalContrastParams, WorkingDomain};

/// Apply the coupled texture + clarity stage for the selected clarity `mode`.
///
/// `texture` and `clarity` are the normalized slider amounts passed to
/// `LocalContrastBandsParams`. In `UnsharpBands` this equals calling
/// `local_contrast_bands::apply` directly.
///
/// `scale` is the pipe scale, forwarded to the bands operator, which owns the
/// px sigmas. The [`ClarityMode::LocalLaplacian`] arm ignores it: its octave
/// count is `floor_log2(min(w, h))` of the current buffer and each octave is a
/// fixed fraction of the frame, so a downscaled tier just has fewer fine octaves.
pub fn apply_texture_and_clarity(
    image: &mut LinearImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
) {
    let _ = apply_texture_and_clarity_cancellable(image, texture, clarity, mode, scale, &|| false);
}

pub fn apply_texture_and_clarity_cancellable(
    image: &mut LinearImage,
    texture: f32,
    clarity: f32,
    mode: ClarityMode,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    // Clarity is positive-only (UI slider 0..100), but an imported XMP can carry
    // `clarity < 0`. Clamp before dispatch so neither the local-laplacian
    // reconstruction (halos at high-contrast edges) nor the de-clarity bands run
    // on it. Texture stays signed: its negative is a halo-free soften.
    let clarity = clarity.max(0.0);
    match mode {
        ClarityMode::UnsharpBands => local_contrast_bands::apply_cancellable(
            image,
            &LocalContrastBandsParams { texture, clarity },
            scale,
            should_abort,
        ),
        ClarityMode::LocalLaplacian => {
            // Texture on the bands operator (clarity zeroed); clarity through the
            // local-laplacian port.
            if !local_contrast_bands::apply_cancellable(
                image,
                &LocalContrastBandsParams {
                    texture,
                    clarity: 0.0,
                },
                scale,
                should_abort,
            ) {
                return false;
            }
            if should_abort() {
                return false;
            }
            apply_local_laplacian_clarity(image, clarity);
            !should_abort()
        }
        ClarityMode::ContrastTexture => contrast_texture::apply_cancellable(
            image,
            &contrast_texture_params(texture, clarity),
            scale,
            should_abort,
        ),
        ClarityMode::HybridGate => {
            clarity_hybrid::apply_cancellable(image, texture, clarity, scale, should_abort)
        }
    }
}

/// Slider -> band gains for [`ClarityMode::ContrastTexture`]: clarity drives
/// the coarse and medium bands, texture the fine one. Matched to
/// `UnsharpBands` detail at the same slider, measured on six reference frames:
/// the log of the fine x medium band-pass gain within 10% at slider 50.
const CT_CLARITY_GAIN: f32 = 0.65;
const CT_TEXTURE_GAIN: f32 = 1.85;

pub(crate) fn contrast_texture_params(texture: f32, clarity: f32) -> ContrastTextureParams {
    ContrastTextureParams {
        coarse: clarity * CT_CLARITY_GAIN,
        medium: clarity * CT_CLARITY_GAIN,
        fine: texture * CT_TEXTURE_GAIN,
        ..ContrastTextureParams::default()
    }
}

/// Slider→detail scale for the structure (LocalLaplacian) path, which runs on
/// cube-root luma (`WorkingDomain::CubeRoot`). ln(1 + Y) stays linear for small
/// Y, so the pyramid read shadow variation as detail and highlight texture as
/// edges. Measured on a Bayer and an X-Trans frame: 0.6 gives a flat x1.3-1.6
/// detail gain across the tonal range, below clarity's authority, with a
/// strong-edge halo (0.056) level with clarity's; 1.0 lifted the highlights
/// (+0.05..+0.11 L) and raised the halo to 0.083. The base curve stays
/// darktable's "clarity" preset.
const LL_STRUCTURE_DETAIL_SCALE: f32 = 0.6;

pub(crate) fn local_laplacian_clarity_params(clarity: f32) -> LocalContrastParams {
    LocalContrastParams {
        clarity: clarity * LL_STRUCTURE_DETAIL_SCALE,
        domain: WorkingDomain::CubeRoot,
        ..LocalContrastParams::clarity()
    }
}

/// Run the fast-local-laplacian port on cube-root luma and fold the result back
/// into RGB along each pixel's chromaticity, like `local_contrast_bands`.
fn apply_local_laplacian_clarity(image: &mut LinearImage, clarity: f32) {
    if clarity.abs() <= 1.0e-4 {
        return;
    }
    let width = image.width as usize;
    let height = image.height as usize;
    if width <= 1 || height <= 1 {
        return;
    }

    let luma = extract_luma(image);
    let mut out = vec![0.0f32; luma.len()];
    // The clarity preset has an identity base curve (shadows = highlights = 1.0);
    // `default()` is the tone-compression base, which burns highlights. The slider
    // drives only the clarity amount, scaled by `LL_STRUCTURE_DETAIL_SCALE`.
    let params = local_laplacian_clarity_params(clarity);
    if LocalContrastLuma::new()
        .process(&luma, &mut out, width, height, params)
        .is_err()
    {
        return;
    }

    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let p = luma[i].max(0.0).cbrt();
        *px = crate::color::add_perceptual_delta(*px, p, out[i].cbrt() - p);
    });
}
