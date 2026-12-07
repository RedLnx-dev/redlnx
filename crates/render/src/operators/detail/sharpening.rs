// File - sharpening.rs - Capture Sharpening (Amount/Radius/Detail/Masking) USM on the scene-linear Rec.2020 f32 buffer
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
// Capture sharpening (Amount/Radius/Detail/Masking). Pixel-scale detail is the
// luma over its gaussian blur at Radius, read in stops so shadows and
// highlights sharpen alike; Detail sets how far that detail grows before it is
// eased (large edges keep small halos), and Amount the stops of boost per stop
// of detail, applied as a gain on the pixel (chromaticity kept). Masking is
// the RedLnx edge mask. RedLnx code: AGPL-3.0.
//
// X-Trans guard: `edge_mask` gates the kick to ~0 on flat bokeh so the
// demosaic maze is not amplified into worms.

use redlnx_common::SharpeningSettings;

use super::DetailScale;
use super::sharpening_native::{
    CapturedNativeDetail, NativeDetailBasis, NativeDetailRoute, NativeDetailSource,
    apply_material_cancellable,
};
use crate::filters::{edge_mask_cancellable, unsharp_luma_band_cancellable};
use crate::pipeline::LinearImage;

/// Edge-mask smoothing sigma (px): washes the sub-px maze ripple out of the
/// mask; <= 3 keeps the exact gaussian path.
const SHARPEN_MASK_SIGMA: f32 = 2.0;

/// Amount -> stops of boost per stop of pixel-scale detail. The detail is a
/// ratio (luma over its blur), so the same Amount sharpens a shadow and a
/// highlight alike.
const AMOUNT_DIV: f32 = 40.0;

/// Detail -> halo limit, in stops: the detail past it is eased, so a large edge
/// gains little overshoot (no halo) while fine texture stays linear. Low Detail
/// flattens even modest edges; high Detail is close to a plain unsharp mask.
const HALO_LIMIT_MIN: f32 = 0.03;
const HALO_LIMIT_MAX: f32 = 0.5;

/// Width of the Masking ramp on the edge mask: below `masking - width` a pixel
/// gets no sharpening, above `masking` all of it.
const MASKING_RAMP: f32 = 0.25;

/// Luma floor of the stops ratio: below it a pixel is read at the floor, so
/// near-black noise does not turn into a ratio of noise.
const STOPS_FLOOR: f32 = 1e-4;

/// Capture sharpening parameters, normalised from the sliders.
#[derive(Debug, Clone, Copy)]
pub struct SharpeningParams {
    /// Stops of boost per stop of detail (Amount 0..150 / 40); default 40 -> 1.
    pub amount: f32,
    /// Blur radius in px, clamped to [0.3, 3.0] (Radius).
    pub radius: f32,
    /// 0..1 (Detail / 100): the halo limit, low = large edges eased early,
    /// high = close to a plain unsharp mask.
    pub detail: f32,
    /// 0..1 (Masking / 100): 0 sharpen everywhere, 1 only structured
    /// edges (flat/bokeh fully protected via the edge mask).
    pub masking: f32,
}

impl SharpeningParams {
    pub fn from_settings(s: &SharpeningSettings) -> Self {
        Self {
            amount: (s.amount.max(0) as f32) / AMOUNT_DIV,
            radius: s.radius.clamp(0.3, 3.0),
            detail: (s.detail.clamp(0, 100) as f32) / 100.0,
            masking: (s.masking.clamp(0, 100) as f32) / 100.0,
        }
    }
}

impl Default for SharpeningParams {
    fn default() -> Self {
        Self {
            amount: 0.0,
            radius: 1.0,
            detail: 0.25,
            masking: 0.0,
        }
    }
}

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition [`kernel_params`] returns `None` on.
/// Scale-free: the USM engages on Amount alone; the pipe scale only sizes the
/// kernel it resolves.
pub fn is_identity(params: &SharpeningParams) -> bool {
    params.amount <= 0.0
}

/// [`apply_scaled`] at native resolution (`scale = 1.0`).
pub fn apply(image: &mut LinearImage, params: &SharpeningParams) {
    apply_scaled(image, params, DetailScale::NATIVE);
}

/// Capture sharpening of the scene-linear Rec.2020 buffer.
///
/// `scale` is the pipe scale (`render_long / native_long`, see [`DetailScale`]):
/// the blur radius and the edge-mask sigma are multiplied by it, as darktable's
/// `sharpen.c` scales its gaussian by `roi_in->scale / piece->iscale`. Amount,
/// Detail and Masking are not px and are not scaled.
pub fn apply_scaled(image: &mut LinearImage, params: &SharpeningParams, scale: DetailScale) {
    let _ = apply_scaled_cancellable(image, params, scale, &|| false);
}

pub fn apply_scaled_cancellable(
    image: &mut LinearImage,
    params: &SharpeningParams,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    apply_scaled_cancellable_with_route(
        image,
        params,
        scale,
        &NativeDetailRoute::Standard,
        should_abort,
    )
}

pub fn apply_scaled_cancellable_with_route(
    image: &mut LinearImage,
    params: &SharpeningParams,
    scale: DetailScale,
    route: &NativeDetailRoute,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    if let NativeDetailRoute::Material(material) = route {
        match apply_material_cancellable(image, material, params, should_abort) {
            Some(completed) => return completed,
            // Device material unreadable (device lost after routing): fall back
            // to the reference kernel rather than skip sharpening.
            None => tracing::warn!("device sharpening material unreadable; reference kernel used"),
        }
    }
    let Some((sigma, amount, thr, mask_sigma, masking)) = kernel_params(params, scale) else {
        return !should_abort();
    };
    usm_soft_threshold_cancellable(
        image,
        (sigma, amount, thr, mask_sigma, masking),
        route.capture(),
        should_abort,
    )
}

/// The resolved kernel parameters `(sigma, amount, halo_limit, mask_sigma,
/// masking)`: sigmas pipe-scaled, halo limit in stops from Detail. `None` =
/// identity. Shared with the GPU port so both resolve the same values.
pub(crate) fn kernel_params(
    params: &SharpeningParams,
    scale: DetailScale,
) -> Option<(f32, f32, f32, f32, f32)> {
    if is_identity(params) {
        return None; // identity no-op fast path
    }
    let radius = native_radius(params);
    let masking = params.masking.clamp(0.0, 1.0);
    Some((
        scale.px(radius),
        params.amount,
        halo_limit(params.detail),
        scale.px(SHARPEN_MASK_SIGMA),
        masking,
    ))
}

pub(crate) fn native_radius(params: &SharpeningParams) -> f32 {
    params.radius.clamp(0.3, 3.0)
}

/// The halo limit (stops) of the Detail slider, 0..1.
pub(crate) fn halo_limit(detail: f32) -> f32 {
    HALO_LIMIT_MIN * (HALO_LIMIT_MAX / HALO_LIMIT_MIN).powf(detail.clamp(0.0, 1.0))
}

/// The pixel-scale detail of luma `y` against its blur `y - hp`, in stops,
/// eased past `limit`. Mirrored in `shaders/usm_kick.wgsl`.
#[inline]
pub(crate) fn detail_stops(y: f32, hp: f32, limit: f32) -> f32 {
    let stops = (y.max(STOPS_FLOOR) / (y - hp).max(STOPS_FLOOR)).log2();
    stops / (1.0 + stops.abs() / limit)
}

/// The share of the sharpening a pixel gets under Masking `masking` (0..1),
/// from its edge mask `mask` (0 flat .. 1 strong edge): all of it at 0, then a
/// threshold that rises with the slider, so flats and noise get none at all
/// rather than a reduced share. Mirrored in `shaders/usm_kick.wgsl`.
#[inline]
pub(crate) fn masking_weight(masking: f32, mask: f32) -> f32 {
    let t = ((mask - (masking - MASKING_RAMP)) / MASKING_RAMP).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `pixel` raised by `kick` stops: the luma moves, the chromaticity stays.
#[inline]
pub(crate) fn boost(pixel: [f32; 3], kick: f32) -> [f32; 3] {
    let gain = kick.exp2();
    pixel.map(|value| value * gain)
}

/// Pixel-scale sharpening on scene-linear luma (`unsharp_luma_band_cancellable` high-pass,
/// `edge_mask` as the X-Trans guard).
/// The detail is the luma over its blur in stops, eased past the Detail halo
/// limit ([`detail_stops`]); `kick = detail * amount * weight` stops raise the
/// pixel's three channels alike ([`boost`]). `weight` is [`masking_weight`]: all
/// of it at masking 0, flats get none as the slider rises. `sigma` and
/// `mask_sigma` are px (already pipe-scaled); `limit` is in stops.
fn usm_soft_threshold_cancellable(
    image: &mut LinearImage,
    kernel: (f32, f32, f32, f32, f32),
    capture: Option<&super::sharpening_native::NativeDetailCapture>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    let (sigma, amount, limit, mask_sigma, masking) = kernel;
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return !should_abort();
    }
    let Some((luma, highpass)) = unsharp_luma_band_cancellable(image, sigma, should_abort) else {
        return false;
    };
    let Some(mask) = edge_mask_cancellable(&luma, w, h, mask_sigma, should_abort) else {
        return false;
    };
    if !crate::filters::process_row_bands(&mut image.pixels, w, should_abort, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let detail = detail_stops(luma[i], highpass[i], limit);
            *px = boost(*px, detail * amount * masking_weight(masking, mask[i]));
        }
    }) {
        return false;
    }
    if let Some(capture) = capture {
        capture.publish(CapturedNativeDetail::Host {
            source: NativeDetailSource {
                width: image.width,
                height: image.height,
                luma,
                mask,
            },
            basis: NativeDetailBasis {
                width: image.width,
                height: image.height,
                radius: sigma,
                highpass,
            },
        });
    }
    true
}
