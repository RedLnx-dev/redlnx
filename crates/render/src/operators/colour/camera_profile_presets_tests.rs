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

fn flat_image() -> LinearImage {
    // 4x4 mid-grey buffer with a small colour gradient so accidental
    // no-ops would show up as zero delta in assertions.
    let mut pixels = Vec::with_capacity(16);
    for y in 0..4 {
        for x in 0..4 {
            pixels.push([
                0.20 + 0.05 * x as f32,
                0.40 + 0.03 * y as f32,
                0.60 - 0.02 * x as f32,
            ]);
        }
    }
    LinearImage {
        width: 4,
        height: 4,
        pixels,
    }
}

// Monochrome uses 0.28/0.62/0.10 weights; it must collapse each pixel to
// equal RGB channels (desaturate).
#[test]
fn monochrome_desaturates_when_applied() {
    let original = flat_image();
    let mut img = original.clone();
    apply_baseline(&mut img, CameraProfileBaseline::Monochrome);
    for px in &img.pixels {
        let max_chroma = (px[0] - px[1])
            .abs()
            .max((px[1] - px[2]).abs())
            .max((px[0] - px[2]).abs());
        assert!(
            max_chroma < 1e-5,
            "monochrome pixel must have equal RGB channels (desaturated), got {px:?}"
        );
    }
}
