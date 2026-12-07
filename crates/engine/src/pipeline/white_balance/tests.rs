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
fn neutral_writes_crs_numbers_for_the_estimated_light() {
    for estimate_tint in [-60, -20, 0, 20, 60] {
        let mut adj = DevelopSettings::default();
        apply_neutral_white_balance(
            &mut adj,
            IlluminantEstimate {
                cct: 5600,
                tint: estimate_tint,
                confidence: 1.0,
            },
        );
        // Kelvin pass through; the tint is the estimate's light offset read on
        // the tint slider's scale (a y offset of 0.030 per 150 is ~1/3.8 of it at 5600 K).
        assert_eq!(adj.temperature, 5600);
        let (x, y) = redlnx_render::color::cct_to_xy(5600.0);
        let named = redlnx_render::color::illuminant_white_xyz(5600.0, -(adj.tint as f32));
        let sum: f32 = named.iter().sum();
        let locus = redlnx_render::color::illuminant_white_xyz(5600.0, 0.0);
        let locus_y = locus[1] / locus.iter().sum::<f32>();
        assert!(
            (named[1] / sum - locus_y - estimate_tint as f32 * 0.030 / 150.0).abs() < 4e-4,
            "tint {estimate_tint}: wrote {}, light {x}/{y}",
            adj.tint
        );
    }
}
