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
//! [`ClarityMode::HybridGate`](redlnx_common::ClarityMode::HybridGate): the
//! contrast & texture port (`contrast_texture`: detail in EV, Wiener noise
//! gain, exposure-independent) with the low halo of the `UnsharpBands` operator.
//! Two departures from darktable: halo control raised to 2 (EIGF feathering
//! `0.2 · 2^-2`), and a per-level gate that withholds the boost where the
//! level's window spans a strong edge, which is where that level writes its
//! halo. The GPU arm runs the same plan and gate
//! (`gpu::spatial::ops::contrast_texture`).
//!
//! Measured on six reference frames at Clarity 50: halo beside strong edges
//! 0.021 against the bands' 0.031 and the port's 0.072, flat-area noise x1.25
//! against x1.50 and x1.16, detail drift 1.0% over -1.5..+1 EV against the
//! bands' 7.3%.

use super::contrast_texture::{self, ContrastTextureParams, FEATHERING, Variant};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

/// Relative window variance (`var / mean²`) at which a level's boost is halved.
/// Measured on the EIGF's subsampled plane, which loses the variance inside a
/// block; 0.20 there keeps the halo of the full-resolution 0.25 gate (measured
/// on six reference frames at Clarity 50: halo, noise, mottle and detail within
/// 1%).
const GATE_NU: f32 = 0.20;
/// Slider -> coarse/medium gain (the port uses 0.65). The stricter feathering
/// and the gate take detail from medium structures; 1.03 gives back the
/// bands' fine x medium detail at Clarity 50 (log of the product within 3%).
const CLARITY_GAIN: f32 = 1.03;
/// Texture drives the fine and the medium band, so it reaches the 2-32 px
/// structure a screen-sized view shows, not only the finest levels; the
/// response is sublinear in the slider (+50 does about 0.7 of +100). Measured
/// on reference renders (nine frames at full size, Texture -100..+100): at +50
/// and +100 the 0-2, 2-8 and 8-32 px detail gain averages 0.96-1.09 of the
/// reference's, with a quarter of its halo beside strong edges.
const TEXTURE_RESPONSE: f32 = 0.6;
const TEXTURE_FINE_GAIN: f32 = 0.6;
const TEXTURE_MEDIUM_GAIN: f32 = 1.75;
/// Negative texture softens: the same bands with gains that keep every level's
/// gain at or above -1, below which a level's detail turns over instead of
/// fading out.
const SOFTEN_FINE_GAIN: f32 = 0.75;
const SOFTEN_MEDIUM_GAIN: f32 = 1.0;
/// The gate of the texture bands: tighter than [`GATE_NU`], so texture stays
/// off the windows that span a strong edge, where it would write a halo. It
/// also bounds the softening: at -100 the 2-32 px detail keeps 0.6 of the
/// reference's reduction.
const TEXTURE_GATE_NU: f32 = 0.03;

/// darktable's halo control 2 (feathering `0.2 · 2^-2`) plus the edge gate.
pub(crate) const VARIANT: Variant = Variant {
    feathering: FEATHERING / 4.0,
    edge_gate: Some(GATE_NU),
    texture_gate: Some(TEXTURE_GATE_NU),
};

pub(crate) fn params(texture: f32, clarity: f32) -> ContrastTextureParams {
    let amount = texture.signum() * texture.abs().powf(TEXTURE_RESPONSE);
    let (fine, medium) = if texture >= 0.0 {
        (TEXTURE_FINE_GAIN, TEXTURE_MEDIUM_GAIN)
    } else {
        (SOFTEN_FINE_GAIN, SOFTEN_MEDIUM_GAIN)
    };
    let texture_fine = amount * fine;
    let texture_medium = amount * medium;
    ContrastTextureParams {
        coarse: clarity * CLARITY_GAIN,
        medium: clarity * CLARITY_GAIN + texture_medium,
        fine: texture_fine,
        texture_medium,
        texture_fine,
    }
}

pub fn apply_cancellable(
    image: &mut LinearImage,
    texture: f32,
    clarity: f32,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    contrast_texture::apply_variant_cancellable(
        image,
        &params(texture, clarity),
        scale,
        VARIANT,
        should_abort,
    )
}
