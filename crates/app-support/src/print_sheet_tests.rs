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

/// 100 pixels to the inch: a pixel is this many millimetres.
const PIXEL: f32 = MM_PER_INCH / 100.0;

#[test]
fn a_photo_printed_at_its_own_size_keeps_every_pixel_and_turns_with_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let photo = RgbImage::from_fn(40, 20, |x, y| Rgb([x as u8 * 6, y as u8 * 12, 90]));
    let path = dir.path().join("photo.png");
    photo.save(&path).unwrap();
    let photos = HashMap::from([(
        "a".to_string(),
        RenderedPhoto {
            jpeg_path: path,
            width: 40,
            height: 20,
        },
    )]);
    let printed = |width: u32, height: u32, turn: u8| {
        let place = Rect {
            x: 10.0 * PIXEL,
            y: 30.0 * PIXEL,
            width: width as f32 * PIXEL,
            height: height as f32 * PIXEL,
        };
        let page = PrintPageSpec {
            width: 100.0 * PIXEL,
            height: 100.0 * PIXEL,
            ops: vec![PrintOp::Photo {
                key: "a".into(),
                clip: place,
                image: place,
                turn,
            }],
        };
        let srgb = PrintColorTransform::Standard(OutputProfile::Srgb);
        compose_page_rgb(&page, 100.0, &photos, &srgb).unwrap()
    };

    let straight = printed(40, 20, 0);
    for (x, y, pixel) in photo.enumerate_pixels() {
        assert_eq!(straight.get_pixel(10 + x, 30 + y), pixel, "{x},{y}");
    }
    assert_eq!(straight.get_pixel(9, 30), &Rgb([255; 3]));
    assert_eq!(straight.get_pixel(50, 49), &Rgb([255; 3]));
    // A quarter turn to the left: its right edge is on top.
    let turned = printed(20, 40, 1);
    assert_eq!(turned.get_pixel(10, 30), photo.get_pixel(39, 0));
    assert_eq!(turned.get_pixel(29, 69), photo.get_pixel(0, 19));
}
