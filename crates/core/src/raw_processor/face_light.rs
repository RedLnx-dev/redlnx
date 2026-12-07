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

//! Light of the faces on a feature image.

use image::{DynamicImage, GenericImageView};
use palette::{FromColor, Lab, Srgb};
use redlnx_common::FaceLight;

/// Pixels sampled per face box at most; a larger box is read on a stride.
const MAX_SAMPLES_PER_BOX: u32 = 4096;
/// Share of the largest face box, around its centre, read as skin: the
/// border carries hair and background.
pub const SKIN_BOX_SHARE: f32 = 0.6;

/// Mean CIE L*a*b* inside a normalized `[x, y, width, height]` box scaled by
/// `share` around its centre; `None` when the box holds no pixel.
fn box_lab(image: &DynamicImage, bbox: [f32; 4], share: f32) -> Option<[f32; 3]> {
    let (width, height) = image.dimensions();
    let (cx, cy) = (bbox[0] + bbox[2] / 2.0, bbox[1] + bbox[3] / 2.0);
    let (half_w, half_h) = (bbox[2] * share / 2.0, bbox[3] * share / 2.0);
    let span = |lo: f32, hi: f32, size: u32| {
        let lo = ((lo * size as f32).floor().max(0.0) as u32).min(size);
        let hi = ((hi * size as f32).ceil().max(0.0) as u32).min(size);
        (lo, hi)
    };
    let (x0, x1) = span(cx - half_w, cx + half_w, width);
    let (y0, y1) = span(cy - half_h, cy + half_h, height);
    let area = (x1.saturating_sub(x0) as u64) * (y1.saturating_sub(y0) as u64);
    if area == 0 {
        return None;
    }
    let stride = ((area as f64 / f64::from(MAX_SAMPLES_PER_BOX)).sqrt().ceil() as u32).max(1);
    let (mut sum, mut count) = ([0.0f64; 3], 0u32);
    for y in (y0..y1).step_by(stride as usize) {
        for x in (x0..x1).step_by(stride as usize) {
            let pixel = image.get_pixel(x, y).0;
            let lab = Lab::from_color(Srgb::new(
                f32::from(pixel[0]) / 255.0,
                f32::from(pixel[1]) / 255.0,
                f32::from(pixel[2]) / 255.0,
            ));
            sum[0] += f64::from(lab.l);
            sum[1] += f64::from(lab.a);
            sum[2] += f64::from(lab.b);
            count += 1;
        }
    }
    let count = f64::from(count.max(1));
    Some(sum.map(|value| (value / count) as f32))
}

/// Light of the faces whose normalized `[x, y, width, height]` boxes are
/// given, in the colour space of `ColorDistribution::perceptual_lightness`.
pub fn measure_face_light(image: &DynamicImage, boxes: &[[f32; 4]]) -> FaceLight {
    let faces: Vec<(f32, [f32; 4], [f32; 3])> = boxes
        .iter()
        .filter_map(|bbox| {
            let area = bbox[2].clamp(0.0, 1.0) * bbox[3].clamp(0.0, 1.0);
            box_lab(image, *bbox, 1.0).map(|lab| (area, *bbox, lab))
        })
        .collect();
    let Some((largest_area, largest_box, largest_lab)) =
        faces.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))
    else {
        return FaceLight::default();
    };
    let total_area: f32 = faces.iter().map(|face| face.0).sum();
    let weighted_lightness = if total_area > 0.0 {
        faces.iter().map(|face| face.0 * face.2[0]).sum::<f32>() / total_area
    } else {
        largest_lab[0]
    };
    let skin = box_lab(image, largest_box, SKIN_BOX_SHARE).unwrap_or(largest_lab);
    FaceLight {
        count: faces.len() as u32,
        largest_area,
        largest_lightness: largest_lab[0],
        weighted_lightness,
        skin_a: skin[1],
        skin_b: skin[2],
    }
}
