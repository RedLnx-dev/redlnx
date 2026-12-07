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
use redlnx_common::HSLChannel;

fn adj_with_blue_sat(sat: i32) -> DevelopSettings {
    let mut a = DevelopSettings::default();
    a.hsl.blue = HSLChannel {
        hue: 3,
        saturation: sat,
        luminance: 7,
    };
    a
}

fn wheel(hue: i32, saturation: i32) -> ColorGrading {
    ColorGrading {
        hue,
        saturation,
        luminance: 10,
    }
}

#[test]
fn hsl_blue_opposite_poles_neutralized() {
    // The verdict's headline: blue.sat −17…+18 across collections.
    let per: Vec<_> = [-17, -17, -17, -17, -13, -13, -13, 5, 5, 18, 18, 18]
        .into_iter()
        .map(adj_with_blue_sat)
        .collect();
    let mut global = adj_with_blue_sat(18); // the imposed pole
    let n = neutralize_bimodal_color_identity(&mut global, &per);
    assert_eq!(n, 1);
    assert_eq!(global.hsl.blue.saturation, 0, "bimodal blue sat -> neutral");
    assert_eq!(global.hsl.blue.hue, 0);
    assert_eq!(
        global.hsl.blue.luminance, 7,
        "luminance is tonal, untouched"
    );
}

#[test]
fn single_coherent_wedding_is_byte_identical() {
    // 6 sub-collections of ONE wedding: same warm tint, consistent blue sat.
    let per: Vec<_> = (0..6)
        .map(|i| {
            let mut a = DevelopSettings::default();
            a.shadows_tint = wheel(40 + i, 12);
            a.midtones_tint = wheel(45, 8 + i);
            a.hsl.blue = HSLChannel {
                hue: 2,
                saturation: 15 + i,
                luminance: 0,
            };
            a
        })
        .collect();
    let mut global = DevelopSettings::default();
    global.shadows_tint = wheel(41, 12);
    global.midtones_tint = wheel(45, 9);
    global.hsl.blue = HSLChannel {
        hue: 2,
        saturation: 16,
        luminance: 0,
    };
    let before = global.clone();
    let n = neutralize_bimodal_color_identity(&mut global, &per);
    assert_eq!(n, 0, "coherent single-wedding -> no neutralization");
    assert_eq!(global, before, "byte-identical");
}
