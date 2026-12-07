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

const TEST_CAM: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];
const XTRANS: &str = "GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG";

#[test]
fn raw_table_routes_only_enabled_bayer_frames() {
    let data: Vec<f32> = (0..64 * 48)
        .map(|index| ((index * 97 + 31) % 4093) as f32 / 4092.0)
        .collect();
    let bayer = RawLinearFrame::new_synthetic_cfa_for_test(
        64,
        48,
        "RGGB",
        data.clone(),
        TEST_CAM,
        [2.0, 1.0, 1.5, 1.0],
        "raw-table-bayer",
    );
    let xtrans = RawLinearFrame::new_synthetic_cfa_for_test(
        64,
        48,
        XTRANS,
        data,
        TEST_CAM,
        [2.0, 1.0, 1.5, 1.0],
        "raw-table-xtrans",
    );
    let mut adjustments = DevelopSettings::default();
    adjustments
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = true;
    assert!(raw_pre_demosaic_would_mutate(&bayer, &adjustments));
    assert!(!raw_pre_demosaic_would_mutate(&xtrans, &adjustments));

    adjustments
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    let mut unchanged = bayer.clone();
    let before = unchanged.data().to_vec();
    run_raw_pre_demosaic(&mut unchanged, &adjustments);
    assert_eq!(unchanged.data(), before);
}
