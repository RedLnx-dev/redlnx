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

#[test]
fn frozen_source_membership_preserves_observable_sample_order() {
    let source_rgb = oklab_to_linear_rgb(1.5, 0.0, 0.0);
    let mut brighten = NativePointColorSample {
        sample_rgb: source_rgb,
        brightness: 2.0,
        range: 100.0,
        ..Default::default()
    };
    let collapse_rgb = oklab_to_linear_rgb(1.5, 0.01, 0.0);
    let collapse = NativePointColorSample {
        sample_rgb: collapse_rgb,
        variance: -100.0,
        range: 100.0,
        ..Default::default()
    };
    let source = LinearImage {
        width: 1,
        height: 1,
        pixels: vec![source_rgb],
    };
    let mut forward = source.clone();
    apply(
        &source,
        &mut forward,
        &resolve(&[brighten.clone(), collapse.clone()]),
    );
    let forward_lab = linear_rgb_to_oklab(
        forward.pixels[0][0],
        forward.pixels[0][1],
        forward.pixels[0][2],
    );
    assert!((forward_lab[0] - 1.5).abs() <= 5e-4);
    assert!((forward_lab[1] - 0.01).abs() <= 5e-4);

    brighten.id = "second".into();
    let mut reverse = source.clone();
    apply(&source, &mut reverse, &resolve(&[collapse, brighten]));
    let reverse_lab = linear_rgb_to_oklab(
        reverse.pixels[0][0],
        reverse.pixels[0][1],
        reverse.pixels[0][2],
    );
    assert!((reverse_lab[0] - 1.889_881_6).abs() <= 5e-4);
    assert!((reverse_lab[1] - 0.012_599_21).abs() <= 5e-4);
    assert_ne!(forward.pixels, reverse.pixels);
}
