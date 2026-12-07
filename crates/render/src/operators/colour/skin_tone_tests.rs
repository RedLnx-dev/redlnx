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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Domain goldens for conservative skin-cloud admission and hue correction.
// Explicit sRGB patches lock the primaries conversion independently of fixtures.

#![allow(clippy::excessive_precision)]

use super::*;
use crate::color::{LIN_REC2020_TO_LIN_SRGB, inv3, mat3_mul_vec3, srgb_decode};
use crate::oklab::linear_srgb_to_oklab;

fn frame(pixels: Vec<[f32; 3]>) -> LinearImage {
    LinearImage {
        width: pixels.len() as u32,
        height: 1,
        pixels,
    }
}

fn lab_of(pixel: [f32; 3]) -> [f32; 3] {
    linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2])
}

fn srgb_patch(codes: [u8; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let linear_srgb = codes.map(|code| srgb_decode(code as f32 / 255.0));
    let srgb_to_rec2020 = inv3(&LIN_REC2020_TO_LIN_SRGB).expect("matrix is invertible");
    let working = mat3_mul_vec3(&srgb_to_rec2020, linear_srgb);
    let direct = linear_srgb_to_oklab(linear_srgb[0], linear_srgb[1], linear_srgb[2]);
    (linear_srgb, working, direct)
}

fn standard_srgb_oklab(rgb: [f32; 3]) -> [f32; 3] {
    let l = 0.412_221_46 * rgb[0] + 0.536_332_55 * rgb[1] + 0.051_445_995 * rgb[2];
    let m = 0.211_903_5 * rgb[0] + 0.680_699_5 * rgb[1] + 0.107_396_96 * rgb[2];
    let s = 0.088_302_46 * rgb[0] + 0.281_718_85 * rgb[1] + 0.629_978_7 * rgb[2];
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

#[test]
fn explicit_srgb_patches_lock_the_primaries_oracle() {
    let patches = [
        ([115, 82, 68], [0.470_097_17, 0.049_718_23, 43.956_86]),
        ([194, 150, 130], [0.709_179_31, 0.060_389_58, 45.623_62]),
        ([214, 126, 44], [0.675_346_56, 0.142_241_95, 58.710_36]),
    ];
    let mut max_l_error = 0.0_f32;
    let mut max_chroma_error = 0.0_f32;
    let mut max_hue_error = 0.0_f32;
    let mut min_wrong_hue_error = f32::INFINITY;
    for (index, (codes, expected)) in patches.into_iter().enumerate() {
        let (linear_srgb, working, direct) = srgb_patch(codes);
        let through_working = lab_of(working);
        let standard = standard_srgb_oklab(linear_srgb);
        let values = [
            standard[0],
            (standard[1].powi(2) + standard[2].powi(2)).sqrt(),
            standard[2].atan2(standard[1]).to_degrees(),
        ];
        let direct_values = [
            direct[0],
            (direct[1].powi(2) + direct[2].powi(2)).sqrt(),
            direct[2].atan2(direct[1]).to_degrees(),
        ];
        assert!((values[0] - expected[0]).abs() <= 5e-4);
        assert!((values[1] - expected[1]).abs() <= 5e-4);
        assert!(
            (values[2] - expected[2]).abs() <= 0.05,
            "patch={index} actual={values:?} expected={expected:?}"
        );
        max_l_error = max_l_error.max((values[0] - expected[0]).abs());
        max_chroma_error = max_chroma_error.max((values[1] - expected[1]).abs());
        max_hue_error = max_hue_error.max((values[2] - expected[2]).abs());
        for channel in 0..3 {
            let tolerance = if channel == 2 { 0.05 } else { 5e-4 };
            let working_values = [
                through_working[0],
                (through_working[1].powi(2) + through_working[2].powi(2)).sqrt(),
                through_working[2].atan2(through_working[1]).to_degrees(),
            ];
            assert!((working_values[channel] - direct_values[channel]).abs() <= tolerance);
        }
        if index < 2 {
            let wrong = lab_of(linear_srgb);
            let wrong_hue = wrong[2].atan2(wrong[1]).to_degrees();
            let wrong_hue_error = (wrong_hue - expected[2]).abs();
            min_wrong_hue_error = min_wrong_hue_error.min(wrong_hue_error);
            assert!(wrong_hue_error > 8.0);
        }
    }
    eprintln!(
        "skin patch oracle max L={max_l_error:.9} C={max_chroma_error:.9} hue={max_hue_error:.9}deg wrong-primaries-min={min_wrong_hue_error:.6}deg"
    );
}

#[test]
fn corrected_skin_patches_and_unmasked_orange_are_bit_identical() {
    let (_, dark, _) = srgb_patch([115, 82, 68]);
    let (_, light, _) = srgb_patch([194, 150, 130]);
    for patch in [dark, light] {
        let mut image = frame(vec![patch; MIN_SKIN_SAMPLES]);
        let weights = vec![1.0; MIN_SKIN_SAMPLES];
        let before = image.pixels.clone();
        apply(&mut image, &weights, 100.0);
        assert_eq!(image.pixels, before);
    }

    let (_, orange, _) = srgb_patch([214, 126, 44]);
    let mut pixels = vec![light; MIN_SKIN_SAMPLES];
    pixels.push(orange);
    let mut weights = vec![1.0; MIN_SKIN_SAMPLES];
    weights.push(0.0);
    let mut image = frame(pixels.clone());
    apply(&mut image, &weights, 100.0);
    assert_eq!(image.pixels[MIN_SKIN_SAMPLES], orange);
}
