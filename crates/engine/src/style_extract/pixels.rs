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
// Pixel ingest for the look extractor: a finished JPG (display-referred sRGB,
// 8-bit) -> a downsampled buffer of scene-linear sRGB pixels, the space both
// OkLab and the 3D-LUT pipeline operate in.
//
// The look signature is a distribution (means/stds/percentiles), so a
// thumbnail carries the same statistics far cheaper. Downsampling also
// averages out sensor noise and JPEG blocking, which would inflate the chroma
// spread.

use image::DynamicImage;
use redlnx_render::color::srgb_decode;

/// Decode + downsample `img` into scene-linear sRGB pixels. `max_dim` bounds
/// the long side (aspect preserved). The 8-bit sRGB values are linearised with
/// the inverse sRGB OETF so OkLab sees true linear light.
pub fn linear_pixels(img: &DynamicImage, max_dim: u32, crop_bottom_px: u32) -> Vec<[f32; 3]> {
    let cropped = crop_bottom(img, crop_bottom_px);
    let source = cropped.as_ref().unwrap_or(img);
    let d = max_dim.max(1);
    let small = source.thumbnail(d, d).to_rgb8();
    small
        .pixels()
        .map(|p| {
            [
                srgb_decode(p[0] as f32 / 255.0),
                srgb_decode(p[1] as f32 / 255.0),
                srgb_decode(p[2] as f32 / 255.0),
            ]
        })
        .collect()
}

/// Drop the bottom strip a delivery watermark lives in. `None` = nothing to
/// crop, so the caller keeps the original buffer. Shared with the CLIP sample:
/// what the colour statistics must not eat, the embedding must not eat either.
pub fn crop_bottom(img: &DynamicImage, bottom_px: u32) -> Option<DynamicImage> {
    if bottom_px == 0 {
        return None;
    }
    if bottom_px >= img.height() {
        eprintln!(
            "warning: bottom crop {bottom_px}px is not smaller than image height {}px; using the full image",
            img.height()
        );
        return None;
    }
    Some(img.crop_imm(0, 0, img.width(), img.height() - bottom_px))
}
