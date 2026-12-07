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

//! Pixel measures for the cull, on the luminance of the analysed frame.
//!
//! Sharpness is the variance of the 4-neighbour Laplacian divided by the mean
//! luminance (+1), so a dim face and a bright one of equal focus land close
//! together. A face or eye is resampled to a fixed width first: the same focus
//! on a face twice as large would otherwise read softer. The value still
//! depends on content, so the verdict only compares it between frames of one
//! series.

use image::GrayImage;

use super::types::FrameMeasures;

/// Pixel rectangle `x0, y0, x1, y1` (exclusive end).
pub(super) type Rect = [u32; 4];

/// Share of the frame at or beyond the luminance extremes that counts as clipped.
const HIGHLIGHT_LUMA: u8 = 250;
const SHADOW_LUMA: u8 = 5;

pub(super) fn frame_measures(gray: &GrayImage) -> FrameMeasures {
    let total = (gray.width() as usize * gray.height() as usize).max(1) as f32;
    let (mut high, mut low) = (0usize, 0usize);
    for pixel in gray.pixels() {
        high += usize::from(pixel[0] >= HIGHLIGHT_LUMA);
        low += usize::from(pixel[0] <= SHADOW_LUMA);
    }
    FrameMeasures {
        sharpness: sharpness(gray, [0, 0, gray.width(), gray.height()]),
        highlight_clipping: high as f32 / total,
        shadow_clipping: low as f32 / total,
    }
}

/// Normalized bbox (`x, y, w, h` in 0-1) to a pixel rectangle clamped to the
/// frame; `None` when less than 3 px remain on a side.
pub(super) fn bbox_rect(gray: &GrayImage, bbox: [f32; 4]) -> Option<Rect> {
    let (width, height) = (gray.width() as f32, gray.height() as f32);
    let x0 = (bbox[0] * width).clamp(0.0, width);
    let y0 = (bbox[1] * height).clamp(0.0, height);
    let x1 = ((bbox[0] + bbox[2]) * width).clamp(0.0, width);
    let y1 = ((bbox[1] + bbox[3]) * height).clamp(0.0, height);
    (x1 - x0 >= 3.0 && y1 - y0 >= 3.0).then_some([x0 as u32, y0 as u32, x1 as u32, y1 as u32])
}

/// Sharpness of `rect` resampled to `width` pixels wide (aspect kept).
pub(super) fn sharpness_at_width(gray: &GrayImage, rect: Rect, width: u32) -> f32 {
    let [x0, y0, x1, y1] = rect;
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if w < 3 || h < 3 {
        return 0.0;
    }
    let height = ((h as f32 * width as f32 / w as f32).round() as u32).max(3);
    let crop = image::imageops::crop_imm(gray, x0, y0, w, h).to_image();
    let resampled =
        image::imageops::resize(&crop, width, height, image::imageops::FilterType::Triangle);
    sharpness(&resampled, [0, 0, width, height])
}

pub(super) fn sharpness(gray: &GrayImage, rect: Rect) -> f32 {
    let [x0, y0, x1, y1] = rect;
    if x1 < x0 + 3 || y1 < y0 + 3 {
        return 0.0;
    }
    let at = |x: u32, y: u32| f64::from(gray.get_pixel(x, y)[0]);
    let (mut sum, mut sum_sq, mut luma, mut count) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for y in y0 + 1..y1 - 1 {
        for x in x0 + 1..x1 - 1 {
            let center = at(x, y);
            let laplacian =
                at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) - 4.0 * center;
            sum += laplacian;
            sum_sq += laplacian * laplacian;
            luma += center;
            count += 1.0;
        }
    }
    let mean = sum / count;
    let variance = (sum_sq / count - mean * mean).max(0.0);
    (variance / (luma / count + 1.0)) as f32
}

/// Mean and standard deviation of the luminance inside `rect`.
pub(super) fn luminance_stats(gray: &GrayImage, rect: Rect) -> (f32, f32) {
    let [x0, y0, x1, y1] = rect;
    let (mut sum, mut sum_sq, mut count) = (0.0f64, 0.0f64, 0.0f64);
    for y in y0..y1 {
        for x in x0..x1 {
            let value = f64::from(gray.get_pixel(x, y)[0]);
            sum += value;
            sum_sq += value * value;
            count += 1.0;
        }
    }
    if count == 0.0 {
        return (0.0, 0.0);
    }
    let mean = sum / count;
    (
        mean as f32,
        (sum_sq / count - mean * mean).max(0.0).sqrt() as f32,
    )
}
