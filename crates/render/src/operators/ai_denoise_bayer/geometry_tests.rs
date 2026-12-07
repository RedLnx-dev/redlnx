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
use redlnx_core::{BayerCfaPattern, BayerModelSource};

fn source(pattern: BayerCfaPattern, width: usize, height: usize) -> BayerModelSource {
    let values = (0..width * height)
        .map(|index| index as f32 / (width * height).max(1) as f32)
        .collect();
    BayerModelSource::from_normalized_for_test(width, height, pattern, values)
}

#[test]
fn all_phases_and_odd_dimensions_cover_the_full_active_frame() {
    for pattern in [
        BayerCfaPattern::Rggb,
        BayerCfaPattern::Grbg,
        BayerCfaPattern::Gbrg,
        BayerCfaPattern::Bggr,
    ] {
        for (width, height) in [(1024, 1024), (1025, 777), (333, 2051)] {
            let source = source(pattern, width, height);
            let mut stitcher = Stitcher::new(&source);
            for origin in tile_origins(&source).unwrap() {
                let mut output = vec![0.0; 3 * SENSOR_TILE * SENSOR_TILE];
                for y in 0..SENSOR_TILE {
                    for x in 0..SENSOR_TILE {
                        let canonical_x = origin.x + x as isize;
                        let canonical_y = origin.y + y as isize;
                        let index = y * SENSOR_TILE + x;
                        output[index] = canonical_x as f32;
                        output[SENSOR_TILE * SENSOR_TILE + index] = canonical_y as f32;
                        output[2 * SENSOR_TILE * SENSOR_TILE + index] = 1.0;
                    }
                }
                stitcher.add_tile(origin, &output).unwrap();
            }
            let image = stitcher.finish().unwrap();
            assert_eq!(
                (image.width as usize, image.height as usize),
                (width, height)
            );
            assert!(image.pixels.iter().flatten().all(|value| value.is_finite()));
            let (red_x, red_y) = pattern.red_offset();
            for (x, y) in [
                (0, 0),
                (width - 1, height - 1),
                (width.min(736) - 1, height.min(736) - 1),
                (width.min(832) - 1, height.min(832) - 1),
                (width.min(928) - 1, height.min(928) - 1),
            ] {
                let pixel = image.pixels[y * width + x];
                assert!((pixel[0] - (x as isize - red_x as isize) as f32).abs() < 0.001);
                assert!((pixel[1] - (y as isize - red_y as isize) as f32).abs() < 0.001);
                assert!((pixel[2] - 1.0).abs() < 1.0e-6);
            }
        }
    }
}

#[test]
fn malformed_or_non_finite_buffers_fail_before_the_model_seam() {
    let source = source(BayerCfaPattern::Rggb, 8, 8);
    assert!(pack_tile(&source, TileOrigin { x: 0, y: 0 }, &mut [0.0; 7]).is_err());
    assert!(
        pack_tile(
            &source,
            TileOrigin { x: 1, y: 0 },
            &mut vec![0.0; 4 * 512 * 512]
        )
        .is_err()
    );

    let invalid = BayerModelSource::from_normalized_for_test(
        2,
        2,
        BayerCfaPattern::Rggb,
        vec![0.0, f32::NAN, 0.0, 0.0],
    );
    assert!(validate_source(&invalid).is_err());

    let mut stitcher = Stitcher::new(&source);
    assert!(
        stitcher
            .add_tile(TileOrigin { x: 0, y: 0 }, &[0.0; 3])
            .is_err()
    );
    let mut output = vec![0.0; 3 * SENSOR_TILE * SENSOR_TILE];
    output[1] = f32::INFINITY;
    assert!(
        stitcher
            .add_tile(TileOrigin { x: 0, y: 0 }, &output)
            .is_err()
    );
}
