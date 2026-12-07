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
fn crs_daylight_whites_and_round_trip() {
    // D65 and D50 read as about 6500 K / 5000 K with Tint +10 (both whites
    // sit slightly on the green side of the Planckian locus).
    let (t65, tint65) = xy_to_temperature_tint(0.31271, 0.32902);
    assert!((t65 - 6504.0).abs() < 10.0 && (tint65 - 10.0).abs() < 1.0);
    let (t50, tint50) = xy_to_temperature_tint(0.34567, 0.35850);
    assert!((t50 - 5002.0).abs() < 10.0 && (tint50 - 10.0).abs() < 1.0);
    for temperature in [2000.0, 2850.0, 4000.0, 5500.0, 6500.0, 9000.0, 20000.0] {
        for tint in [-150.0, -40.0, 0.0, 25.0, 150.0] {
            let (x, y) = temperature_tint_to_xy(temperature, tint);
            let (t, s) = xy_to_temperature_tint(x, y);
            assert!(
                (t - temperature).abs() / temperature < 1e-4 && (s - tint).abs() < 0.05,
                "{temperature} K / {tint}: round trip gave {t} / {s}"
            );
        }
    }
    // Positive tint names a greener light (higher v, so the render adds magenta).
    assert!(temperature_tint_to_xy(5000.0, 50.0).1 > temperature_tint_to_xy(5000.0, 0.0).1);
}
