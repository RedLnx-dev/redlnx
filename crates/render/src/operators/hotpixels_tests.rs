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

const XTRANS: &str = "GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG";
const IDENTITY_M: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

fn bayer_frame(width: usize, height: usize) -> RawLinearFrame {
    // Per-colour flat field: R=0.10, G=0.20, B=0.30 — no false positives
    // by construction (every same-colour neighbourhood is uniform).
    let cfa = rawler::CFA::new("RGGB");
    let data: Vec<f32> = (0..width * height)
        .map(|i| match cfa.color_at(i / width, i % width) {
            0 => 0.02,
            2 => 0.06,
            _ => 0.04,
        })
        .collect();
    RawLinearFrame::new_synthetic_cfa_for_test(
        width,
        height,
        "RGGB",
        data,
        IDENTITY_M,
        [2.0, 1.0, 1.5, 0.0],
        "Synthetic",
    )
}

fn xtrans_frame(width: usize, height: usize) -> RawLinearFrame {
    let cfa = rawler::CFA::new(XTRANS);
    let data: Vec<f32> = (0..width * height)
        .map(|i| match cfa.color_at(i / width, i % width) {
            0 => 0.02,
            2 => 0.06,
            _ => 0.04,
        })
        .collect();
    RawLinearFrame::new_synthetic_cfa_for_test(
        width,
        height,
        XTRANS,
        data,
        IDENTITY_M,
        [2.0, 1.0, 1.5, 0.0],
        "Synthetic",
    )
}

#[test]
fn injected_bayer_hot_pixels_are_detected_and_replaced() {
    let mut frame = bayer_frame(32, 32);
    // One hot photosite per colour, positions known.
    for &(x, y) in &[(10, 10), (13, 9), (17, 13)] {
        assert!(frame.set_raw_value(x, y, 0.95));
    }
    let fixes = detect(&frame);
    let mut got: Vec<(usize, usize)> = fixes.iter().map(|f| (f.x, f.y)).collect();
    got.sort_unstable();
    assert_eq!(got, vec![(10, 10), (13, 9), (17, 13)]);
    // Replacement = brightest dimmer same-colour neighbour = the flat
    // field value of that colour (uniform neighbourhood).
    let cfa = frame.cfa().unwrap().clone();
    apply_fixes(&mut frame, &fixes);
    for fix in &fixes {
        let expected = match cfa.color_at(fix.y, fix.x) {
            0 => 0.02,
            2 => 0.06,
            _ => 0.04,
        };
        assert_eq!(frame.raw_value(fix.x, fix.y), Some(expected));
    }
    // Second pass finds nothing: the frame is clean after correction.
    assert!(detect(&frame).is_empty());
}

#[test]
fn injected_xtrans_hot_pixels_are_detected_via_pattern_offsets() {
    let mut frame = xtrans_frame(36, 36);
    for &(x, y) in &[(9, 9), (17, 20)] {
        assert!(frame.set_raw_value(x, y, 0.95));
    }
    let fixes = detect(&frame);
    let mut got: Vec<(usize, usize)> = fixes.iter().map(|f| (f.x, f.y)).collect();
    got.sort_unstable();
    assert_eq!(got, vec![(9, 9), (17, 20)]);
    apply_fixes(&mut frame, &fixes);
    assert!(detect(&frame).is_empty());
}

#[test]
fn scene_supported_highlights_stay_bright_but_isolated_defects_are_removed() {
    for pattern in ["RGGB", XTRANS] {
        let mut frame = RawLinearFrame::new_synthetic_cfa_for_test(
            24,
            24,
            pattern,
            vec![0.0; 24 * 24],
            IDENTITY_M,
            [2.0, 1.0, 1.5, 0.0],
            "Synthetic",
        );
        frame.set_raw_value(8, 8, 0.95);
        let isolated = detect(&frame);
        assert_eq!(isolated.len(), 1);
        assert_eq!(isolated[0].value, 0.0);

        // The adjacent, differently coloured photosite represents scene
        // signal that the same-colour detector alone would turn black.
        let cfa = frame.cfa().unwrap();
        assert_ne!(cfa.color_at(8, 8), cfa.color_at(8, 9));
        frame.set_raw_value(9, 8, 0.2);
        assert!(detect(&frame).is_empty());
        assert_eq!(frame.raw_value(8, 8), Some(0.95));

        frame.set_raw_value(9, 8, 0.0);
        apply_fixes(&mut frame, &isolated);
        assert_eq!(frame.raw_value(8, 8), Some(0.0));
    }
}
