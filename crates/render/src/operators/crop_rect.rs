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
// The axis-crop window. One owner for every crop caller (the geometry operator
// and its GPU arm), because what gets framed must not depend on which of them
// ran.
//
// The window is decided at NATIVE resolution and mapped onto the buffer being
// rendered. Deciding it on the buffer itself quantizes the frame edge to that
// buffer's grid - left=0.1234 lands on 954/7728 = 0.123447 at native and on
// 253/2048 = 0.123535 at the idle tier - so two tiers dissolved into each
// other drift and mismatch in scale. Mapping the native edge down keeps the
// fractional remainder, which an integer rect cannot carry: rounding it away
// puts the same 0.5 px quantization back.
//
// At native scale the window is the integer rect and the crop is a plain row
// copy, so the export, the goldens and the XMP round-trip are unaffected.

use redlnx_common::CropSettings;

use crate::operators::detail::DetailScale;
use crate::pipeline::{LinearImage, fill_rows};

/// A crop window in buffer pixels. `x0/x1` are fractional at a preview tier and
/// whole at native; `width`/`height` are the output dimensions.
#[derive(Clone, Debug)]
pub(crate) struct CropWindow {
    pub(crate) x0: f32,
    pub(crate) y0: f32,
    pub(crate) x1: f32,
    pub(crate) y1: f32,
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// The window is a whole-pixel sub-rectangle: the crop is a copy, never a
    /// resample.
    integral: bool,
}

/// The window for a buffer of `w x h` rendered at `scale`
/// (`render_long / native_long`, the pipe ratio cached on `PreviewBase`).
/// `None` = degenerate or full-frame, i.e. nothing to cut.
///
/// `native` is the true native extent the buffer was sampled from, when the
/// caller carries it. Inverting the pipe ratio (`round(w / scale)`) loses the
/// other axis's rounding: a 7728x5152 native at 640 px wide gives 640x427,
/// whose height inverts to 5156 and shifts the crop by a pixel. Callers
/// without native dims (tool-side resolvers) pass `None` and accept that.
pub(crate) fn resolve(
    w: usize,
    h: usize,
    crop: &CropSettings,
    scale: DetailScale,
    native: Option<(u32, u32)>,
) -> Option<CropWindow> {
    let left = crop.left.clamp(0.0, 1.0);
    let top = crop.top.clamp(0.0, 1.0);
    let right = crop.right.clamp(0.0, 1.0);
    let bottom = crop.bottom.clamp(0.0, 1.0);
    if left >= right || top >= bottom || w == 0 || h == 0 {
        return None;
    }
    // The native spans this buffer was fit from: the carried native extent,
    // else both axes from the single (isotropic) ratio.
    let (native_w, native_h) = match native {
        Some((nw, nh)) if nw > 0 && nh > 0 => (nw as f32, nh as f32),
        _ => (
            (w as f32 / scale.factor()).round().max(1.0),
            (h as f32 / scale.factor()).round().max(1.0),
        ),
    };
    let x0n = (left * native_w).round();
    let x1n = (right * native_w).round();
    let y0n = (top * native_h).round();
    let y1n = (bottom * native_h).round();
    let integral = native_w == w as f32 && native_h == h as f32;

    let (sx, sy) = (w as f32 / native_w, h as f32 / native_h);
    let width = if integral {
        (x1n - x0n) as usize
    } else {
        ((x1n - x0n) * sx).round().max(1.0) as usize
    };
    let height = if integral {
        (y1n - y0n) as usize
    } else {
        ((y1n - y0n) * sy).round().max(1.0) as usize
    };
    if width == 0 || height == 0 || (width == w && height == h) {
        return None;
    }
    Some(CropWindow {
        x0: x0n * sx,
        y0: y0n * sy,
        x1: x1n * sx,
        y1: y1n * sy,
        width,
        height,
        integral,
    })
}

/// Replace `image` with its cropped window. Whole-pixel windows are copied;
/// a tier's fractional window is sampled bilinearly on the pixel-centre
/// convention `pipeline::resize_pixels` uses, so the crop adds no offset of its
/// own on top of the one it is removing.
pub(crate) fn apply(image: &mut LinearImage, window: &CropWindow) {
    let w = image.width as usize;
    let (out_w, out_h) = (window.width, window.height);
    let src = &image.pixels;
    let cropped: Vec<[f32; 3]> = if window.integral {
        let (x0, y0) = (window.x0 as usize, window.y0 as usize);
        fill_rows(out_w, out_h, |y, row| {
            let start = (y0 + y) * w + x0;
            row.copy_from_slice(&src[start..start + out_w]);
        })
    } else {
        let h = image.height as usize;
        let step_x = (window.x1 - window.x0) / out_w as f32;
        let step_y = (window.y1 - window.y0) / out_h as f32;
        fill_rows(out_w, out_h, |y, row| {
            let src_y = window.y0 + (y as f32 + 0.5) * step_y - 0.5;
            let iy = src_y.floor();
            let dy = src_y - iy;
            let y0 = (iy as i32).clamp(0, h as i32 - 1) as usize;
            let y1 = (iy as i32 + 1).clamp(0, h as i32 - 1) as usize;
            for (x, dst) in row.iter_mut().enumerate() {
                let src_x = window.x0 + (x as f32 + 0.5) * step_x - 0.5;
                let ix = src_x.floor();
                let dx = src_x - ix;
                let x0 = (ix as i32).clamp(0, w as i32 - 1) as usize;
                let x1 = (ix as i32 + 1).clamp(0, w as i32 - 1) as usize;
                let p00 = src[y0 * w + x0];
                let p10 = src[y0 * w + x1];
                let p01 = src[y1 * w + x0];
                let p11 = src[y1 * w + x1];
                let mut out = [0.0_f32; 3];
                for c in 0..3 {
                    let top = p00[c] * (1.0 - dx) + p10[c] * dx;
                    let bot = p01[c] * (1.0 - dx) + p11[c] * dx;
                    out[c] = top * (1.0 - dy) + bot * dy;
                }
                *dst = out;
            }
        })
    };
    image.width = out_w as u32;
    image.height = out_h as u32;
    image.pixels = cropped;
}
