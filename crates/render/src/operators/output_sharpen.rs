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
// Output sharpening: a second Unsharp Mask pass after all toning, tuned to
// the destination medium (screen vs print stocks) and viewing distance, to
// compensate the softening of downsampling and printing.
//
// Amount preset (Off/Low/Standard/Medium/High/Maximum/Custom) → strength;
// target → radius. Detail boost amplifies the high-frequency component; edge
// masking softly attenuates the kick on flat areas.

use redlnx_common::{OutputSharpening, SharpeningAmount, SharpeningTarget};

use super::detail::DetailScale;
use crate::filters::unsharp_luma_band_cancellable;
use crate::pipeline::LinearImage;

/// Apply output sharpening, resolution-aware.
///
/// `detail_scale` is the pipe scale (`render_long / native_long`, see
/// [`DetailScale`]): the USM blur radius is a px parameter and is multiplied by
/// it (darktable `sharpen.c`: `rad = radius * roi_in->scale / piece->iscale`),
/// so a preset has the same effect on a preview as at export.
///
// Shown in the preview by design; an export-only output sharpening would gate
// this call to the export path.
pub fn apply(image: &mut LinearImage, out: &OutputSharpening, detail_scale: DetailScale) {
    let _ = apply_cancellable(image, out, detail_scale, &|| false);
}

pub fn apply_cancellable(
    image: &mut LinearImage,
    out: &OutputSharpening,
    detail_scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    if is_identity(out) {
        return !should_abort();
    }
    // Sidecars rarely carry OutputSharpening, so the parser returns the
    // defaults, whose amount is `Off`: an untouched sidecar skips below, and an
    // explicit Medium sharpens.
    let amount = preset_strength(out.amount, 0.0);
    if amount <= 0.0 {
        return !should_abort();
    }
    // Resolution-aware px radius.
    let radius = detail_scale.px(target_radius(out.target));
    let detail_boost = (out.detail_boost.clamp(0.0, 100.0) / 100.0) * 0.5;
    let mask_thresh = (out.edge_masking.clamp(0.0, 100.0) / 100.0) * 0.05;

    // The high-pass band is shared with capture sharpening; the per-medium
    // threshold mask and boost below are this operator's own.
    let Some((_luma, highpass)) = unsharp_luma_band_cancellable(image, radius, should_abort) else {
        return false;
    };

    let width = image.width as usize;
    crate::filters::process_row_bands(&mut image.pixels, width, should_abort, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * width + x;
            let detail = highpass[i];
            // Edge masking: only sharpen where |detail| exceeds threshold.
            let mask = if mask_thresh > 0.0 {
                ((detail.abs() - mask_thresh) / mask_thresh.max(1e-3)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let kick = detail * (amount + detail_boost) * mask;
            *px = crate::color::add_luma_delta(*px, kick);
        }
    })
}

pub(crate) fn is_identity(out: &OutputSharpening) -> bool {
    !out.enabled || preset_strength(out.amount, 0.0) <= 0.0
}

fn preset_strength(amount: SharpeningAmount, _detail: f32) -> f32 {
    match amount {
        SharpeningAmount::Off => 0.0,
        SharpeningAmount::Low => 0.15,
        SharpeningAmount::Standard => 0.30,
        SharpeningAmount::Medium => 0.45,
        SharpeningAmount::High => 0.65,
        SharpeningAmount::Maximum => 0.90,
        SharpeningAmount::Custom(v) => (v as f32 / 100.0).clamp(0.0, 1.5),
    }
}

fn target_radius(target: SharpeningTarget) -> f32 {
    // Screen needs tight radius (1.0 px); print stocks benefit from a
    // softer radius because paper bleed eats fine detail.
    match target {
        SharpeningTarget::Screen => 1.0,
        SharpeningTarget::Matte => 1.6,
        SharpeningTarget::Glossy => 1.4,
        SharpeningTarget::HighGloss => 1.3,
        SharpeningTarget::Canvas => 2.0,
        SharpeningTarget::Newsprint => 1.8,
    }
}
