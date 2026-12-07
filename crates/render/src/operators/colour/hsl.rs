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
// Eight-node darktable Color Equalizer adapted to unbounded Rec.2020/D65.
// Nodes sit on measured band centres; Hue, Saturation and Luminance follow
// measured slider curves.
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;
use redlnx_common::{HSLAdjustments, HSLChannel};

pub(crate) fn channels(hsl: &HSLAdjustments) -> [&HSLChannel; 8] {
    [
        &hsl.red,
        &hsl.orange,
        &hsl.yellow,
        &hsl.green,
        &hsl.aqua,
        &hsl.blue,
        &hsl.purple,
        &hsl.magenta,
    ]
}

pub fn is_identity(hsl: &HSLAdjustments) -> bool {
    channels(hsl)
        .iter()
        .all(|c| c.hue == 0 && c.saturation == 0 && c.luminance == 0)
}

pub fn apply(image: &mut LinearImage, params: &HSLAdjustments) {
    apply_scaled(image, params, DetailScale::NATIVE, 0.0);
}

/// `exposure_ev` is the Exposure slider, which the tone stage applies later.
pub fn apply_scaled(
    image: &mut LinearImage,
    params: &HSLAdjustments,
    scale: DetailScale,
    exposure_ev: f32,
) {
    apply_scaled_cancellable(image, params, scale, exposure_ev, &|| false);
}

/// Cancellation can leave a partial work buffer; the caller must discard it.
pub(crate) fn apply_scaled_cancellable(
    image: &mut LinearImage,
    params: &HSLAdjustments,
    scale: DetailScale,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) {
    if is_identity(params) {
        return;
    }
    let plan = super::hsl_equalizer::Plan::new(params, scale).after_exposure(exposure_ev);
    let _ = super::hsl_equalizer::apply_cancellable(image, &plan, should_abort);
}
