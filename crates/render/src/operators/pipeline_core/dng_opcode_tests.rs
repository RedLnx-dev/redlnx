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
use redlnx_core::{DngOpcodeLists, DngOpcodeStage};

const TEST_CAM: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

fn gain_opcode(map: DngGainMap) -> DngOpcode {
    DngOpcode {
        min_version: 0x0103_0000,
        flags: 0,
        kind: DngOpcodeKind::GainMap(map),
    }
}

fn warp_opcode(warp: DngWarpRectilinear) -> DngOpcode {
    DngOpcode {
        min_version: 0x0103_0000,
        flags: 0,
        kind: DngOpcodeKind::WarpRectilinear(warp),
    }
}

fn vignette_opcode(vignette: DngFixVignetteRadial) -> DngOpcode {
    DngOpcode {
        min_version: 0x0103_0000,
        flags: 0,
        kind: DngOpcodeKind::FixVignetteRadial(vignette),
    }
}

#[test]
fn gain_map_bilinear_golden_and_empty_list_identity() {
    let base = RawLinearFrame::new_synthetic_cfa_for_test(
        4,
        4,
        "RGGB",
        vec![0.25; 16],
        TEST_CAM,
        [1.0; 4],
        "TEST",
    );
    let mut identity = base.clone();
    apply_stage2(&mut identity, false);
    assert!(
        base.data()
            .iter()
            .zip(identity.data())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );

    let map = DngGainMap {
        top: 0,
        left: 0,
        bottom: 4,
        right: 4,
        plane: 0,
        planes: 1,
        row_pitch: 1,
        col_pitch: 1,
        map_points_v: 2,
        map_points_h: 2,
        map_spacing_v: 0.75,
        map_spacing_h: 0.75,
        map_origin_v: 0.125,
        map_origin_h: 0.125,
        map_planes: 1,
        gains: vec![1.0, 2.0, 3.0, 4.0],
    };
    let mut lists = DngOpcodeLists::default();
    lists.list2.push(gain_opcode(map));
    let mut corrected = base.with_dng_opcodes_for_test(lists);
    assert_eq!(
        corrected.dng_opcodes().stage(DngOpcodeStage::List2).len(),
        1
    );
    apply_stage2(&mut corrected, false);

    assert_eq!(
        corrected.raw_value(0, 0).unwrap().to_bits(),
        0.25f32.to_bits()
    );
    assert_eq!(
        corrected.raw_value(3, 0).unwrap().to_bits(),
        0.5f32.to_bits()
    );
    assert_eq!(
        corrected.raw_value(0, 3).unwrap().to_bits(),
        0.75f32.to_bits()
    );
    assert_eq!(
        corrected.raw_value(3, 3).unwrap().to_bits(),
        1.0f32.to_bits()
    );
    assert!((corrected.raw_value(1, 1).unwrap() - 0.5).abs() < 1e-6);
}

#[test]
fn warp_rectilinear_radial_and_tangential_golden() {
    let width = 9;
    let height = 9;
    let pixels = (0..height)
        .flat_map(|_| {
            (0..width).map(|x| {
                let value = x as f32 / (width - 1) as f32;
                [value, value, value]
            })
        })
        .collect();
    let mut image = LinearImage {
        width,
        height,
        pixels,
    };
    let warp = DngWarpRectilinear {
        coefficients: vec![[0.5, 0.0, 0.0, 0.0, 0.0, 0.05]],
        center_x: 0.5,
        center_y: 0.5,
    };
    let mut lists = DngOpcodeLists::default();
    lists.list3.push(warp_opcode(warp));
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        width as usize,
        height as usize,
        "RGGB",
        vec![0.0; (width * height) as usize],
        TEST_CAM,
        [1.0; 4],
        "TEST",
    )
    .with_dng_opcodes_for_test(lists);

    apply_stage3(&mut image, &frame, false);

    assert_eq!((image.width, image.height), (width, height));
    let value = image.pixels[(4 * width) as usize][0];
    assert!(
        (value - 0.341_157_65).abs() < 1e-6,
        "warped value was {value}"
    );
    assert!(
        image
            .pixels
            .iter()
            .flatten()
            .all(|value| (0.0..=1.0).contains(value))
    );
}

#[test]
fn fix_vignette_radial_known_gain_golden() {
    let width = 9;
    let height = 9;
    let mut image = LinearImage {
        width,
        height,
        pixels: vec![[0.25; 3]; (width * height) as usize],
    };
    let vignette = DngFixVignetteRadial {
        coefficients: [1.0, 0.0, 0.0, 0.0, 0.0],
        center_x: 0.5,
        center_y: 0.5,
    };
    let mut lists = DngOpcodeLists::default();
    lists.list3.push(vignette_opcode(vignette));
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        width as usize,
        height as usize,
        "RGGB",
        vec![0.0; (width * height) as usize],
        TEST_CAM,
        [1.0; 4],
        "TEST",
    )
    .with_dng_opcodes_for_test(lists);

    apply_stage3(&mut image, &frame, false);

    assert_eq!(image.pixels[(4 * width + 4) as usize], [0.25; 3]);
    let corner = image.pixels[0][0];
    assert!((corner - 0.447_530_87).abs() < 1e-6, "corner was {corner}");
}
