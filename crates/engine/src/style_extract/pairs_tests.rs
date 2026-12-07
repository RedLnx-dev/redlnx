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

use super::*;
use image::{Rgb, RgbImage};
use redlnx_render::color::srgb_encode;

fn img(w: u32, h: u32, px: [f32; 3]) -> LinearImage {
    LinearImage {
        width: w,
        height: h,
        pixels: vec![px; (w * h) as usize],
    }
}

#[test]
fn jpeg_target_linearises_and_matches_dims() {
    let neutral = img(8, 6, [0.2, 0.2, 0.2]);
    // A flat sRGB-encoded 0.5-linear JPEG side.
    let enc = (srgb_encode(0.5) * 255.0).round() as u8;
    let jpeg = DynamicImage::ImageRgb8(RgbImage::from_pixel(80, 60, Rgb([enc, enc, enc])));
    let pairs = pairs_from_jpeg(&neutral, &jpeg).expect("same aspect");
    assert_eq!(pairs.len(), 48);
    let (input, target) = pairs[0];
    assert_eq!(input, [0.2, 0.2, 0.2]);
    for c in 0..3 {
        assert!(
            (target[c] - 0.5).abs() < 0.01,
            "linearised ~0.5, got {target:?}"
        );
    }
}
