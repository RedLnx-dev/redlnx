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
const TEST_WB: [f32; 4] = [2.25, 1.0, 1.7, 1.0];
const XTRANS: &str = "GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG";

fn danger_plane(width: usize, height: usize) -> Vec<f32> {
    (0..width * height)
        .map(|i| match i % 13 {
            0 => 0.0,
            1 => f32::EPSILON,
            2 => 1.0,
            _ => ((i * 97 + 31) % 4093) as f32 / 4092.0,
        })
        .collect()
}

fn assert_layout_invariant(pattern: &str, width: usize, height: usize, intent: DemosaicIntent) {
    let active = danger_plane(width, height);
    let packed = RawLinearFrame::new_synthetic_cfa_for_test(
        width,
        height,
        pattern,
        active.clone(),
        TEST_CAM,
        TEST_WB,
        "oracle-layout",
    );
    let padded = RawLinearFrame::new_synthetic_cfa_with_layout_for_test(
        width,
        height,
        pattern,
        active,
        width + 19,
        7,
        5,
        TEST_CAM,
        TEST_WB,
        "oracle-layout",
    );
    let a = demosaic_to_camera_linear(&packed, intent, None).unwrap();
    let b = demosaic_to_camera_linear(&padded, intent, None).unwrap();
    assert_eq!(a.pixels, b.pixels, "{pattern} {width}x{height} {intent:?}");
}

#[test]
fn demosaic_crop_stride_wide_tall_matrix_is_bit_exact() {
    for (width, height) in [(513, 37), (37, 513)] {
        assert_layout_invariant("RGGB", width, height, DemosaicIntent::Reference);
        assert_layout_invariant("RGGB", width, height, DemosaicIntent::HighQuality);
        assert_layout_invariant(XTRANS, width, height, DemosaicIntent::Reference);
        assert_layout_invariant(XTRANS, width, height, DemosaicIntent::HighQuality);
    }
}

#[test]
fn wb_colour_cast_canary_keeps_demosaic_non_premultiplied() {
    for pattern in ["RGGB", XTRANS] {
        let width = 127;
        let height = 125;
        let data = danger_plane(width, height);
        let neutral = RawLinearFrame::new_synthetic_cfa_for_test(
            width,
            height,
            pattern,
            data.clone(),
            TEST_CAM,
            [1.0, 1.0, 1.0, 1.0],
            "wb-canary",
        );
        let tungsten = RawLinearFrame::new_synthetic_cfa_for_test(
            width,
            height,
            pattern,
            data,
            TEST_CAM,
            [2.25, 1.0, 1.7, 1.0],
            "wb-canary",
        );
        let a = demosaic_to_camera_linear(&neutral, DemosaicIntent::Reference, None).unwrap();
        let b = demosaic_to_camera_linear(&tungsten, DemosaicIntent::Reference, None).unwrap();
        if pattern == XTRANS {
            assert_eq!(
                a.pixels, b.pixels,
                "{pattern}: WB leaked into the non-WB demosaic seam"
            );
        } else {
            // Bayer RCD brackets WB internally and divides it back out:
            // interpolated channels respond to WB, while measured photosites
            // stay in camera-native linear scale (never WB-premultiplied).
            let cfa = neutral.cfa().expect("synthetic CFA");
            let mut max_measured_dev = 0.0f32;
            let mut sum_a = [0.0f64; 3];
            let mut sum_b = [0.0f64; 3];
            for y in 0..height {
                for x in 0..width {
                    let idx = y * width + x;
                    let f =
                        crate::operators::demosaic_bayer_rcd::fc(cfa, y as i32, x as i32) as usize;
                    max_measured_dev =
                        max_measured_dev.max((a.pixels[idx][f] - b.pixels[idx][f]).abs());
                    for c in 0..3 {
                        sum_a[c] += f64::from(a.pixels[idx][c]);
                        sum_b[c] += f64::from(b.pixels[idx][c]);
                    }
                }
            }
            assert!(
                max_measured_dev <= 1.0e-6,
                "{pattern}: WB leaked into camera-linear output scale (measured dev {max_measured_dev})"
            );
            for c in 0..3 {
                let ratio = sum_b[c] / sum_a[c].max(1e-9);
                assert!(
                    (ratio - 1.0).abs() < 0.05,
                    "{pattern}: ch{c} mean shifted by WB factor (ratio {ratio:.4})"
                );
            }
        }
    }
}

#[test]
fn the_model_table_wins_over_the_maker_fallback() {
    assert_eq!(
        scene_grey_norm_ev_for_metadata("Canon", "EOS 5D Mark III", None),
        0.83
    );
    assert_eq!(
        scene_grey_norm_ev_for_metadata("Sony", "ILCE-7M2", None),
        0.82
    );
    assert_eq!(scene_grey_norm_ev_for_metadata("Nikon", "Z 9", None), 0.67);
    // The anchor: the D750 keeps the value it had before the table existed.
    assert_eq!(scene_grey_norm_ev_for_metadata("Nikon", "D750", None), 0.50);
    // Unlisted bodies fall back per maker, and an unknown maker to zero.
    assert_eq!(scene_grey_norm_ev_for_metadata("Nikon", "D850", None), 0.48);
    assert_eq!(
        scene_grey_norm_ev_for_metadata("Canon", "EOS R3", None),
        0.83
    );
    assert_eq!(scene_grey_norm_ev_for_metadata("Leica", "M11", None), 0.0);
}
