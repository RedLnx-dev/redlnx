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

fn textured_neutral(gain: [f32; 3], exposure: f32) -> LinearImage {
    LinearImage {
        width: 256,
        height: 256,
        pixels: (0..256 * 256)
            .map(|i| {
                let lum = (0.05 + ((i * 37 + i / 256 * 17) % 101) as f32 / 400.0) * exposure;
                gain.map(|v| v * lum)
            })
            .collect(),
    }
}

#[test]
fn unsafe_samples_and_uniform_scene_do_not_invent_a_white() {
    for value in [
        [0.0; 3],
        [1.0; 3],
        [f32::NAN; 3],
        [-0.1; 3],
        [0.2, 0.3, 0.2],
    ] {
        let image = LinearImage {
            width: 128,
            height: 128,
            pixels: vec![value; 128 * 128],
        };
        assert!(estimate_from_statistics(&statistics_cpu(&image, 4).unwrap()).is_none());
    }
    let saturated = textured_neutral([0.1, 1.0, 0.1], 1.0);
    assert!(estimate_from_statistics(&statistics_cpu(&saturated, 4).unwrap()).is_none());
}

#[test]
fn incompatible_lighting_is_rejected_but_local_outliers_are_tolerated() {
    let mut image = textured_neutral([1.2, 1.0, 0.8], 1.0);
    let other = textured_neutral([0.8, 1.0, 1.2], 1.0);
    for y in 0..256 {
        for x in 0..128 {
            image.pixels[y * 256 + x] = other.pixels[y * 256 + x];
        }
    }
    assert!(estimate_from_statistics(&statistics_cpu(&image, 4).unwrap()).is_none());
    let mut image = textured_neutral([1.2, 1.0, 0.8], 1.0);
    for y in 0..256 {
        for x in 0..48 {
            image.pixels[y * 256 + x] = other.pixels[y * 256 + x];
        }
    }
    let estimate = estimate_from_statistics(&statistics_cpu(&image, 4).unwrap()).unwrap();
    assert!((estimate.sample_rgb[0] - 1.2).abs() < 1e-5);
    assert!(estimate.confidence < 1.0);
    let basic = Method::Auto
        .estimate(&statistics_cpu(&image, 4).unwrap())
        .unwrap();
    assert!(
        (basic.sample_rgb[0] - 1.2).abs() > 0.03,
        "Pro must reject the local outliers that bias the basic patch mean"
    );
}
