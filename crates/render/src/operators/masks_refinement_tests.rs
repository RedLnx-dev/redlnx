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
// Golden coverage for mask selection morphology, its percentage geometry, and
// Combined ordering. Frozen maps come from the independent Python oracle; the
// wiring checks keep leaf refinement before folds and parent refinement after.

use super::masks_refinement::{dilate_weight_map, erode_weight_map};
use super::masks_refinement_goldens::CASES;
use crate::pipeline::{RenderContext, render_with};
use crate::preview::{prepare_preview_base, render_from_base};
use redlnx_common::{DevelopSettings, Mask, MaskAdjustments, MaskSelectionRefinement, RadialMask};
use redlnx_core::RawLinearFrame;

#[test]
fn morphology_matches_frozen_stdlib_oracle() {
    for case in CASES {
        let mut actual = case.input.to_vec();
        if case.expand_px > 0 {
            actual = dilate_weight_map(&actual, case.width, case.height, case.expand_px as usize);
        } else if case.expand_px < 0 {
            actual = erode_weight_map(&actual, case.width, case.height, (-case.expand_px) as usize);
        }
        if case.border_px > 0 {
            let dilated = dilate_weight_map(&actual, case.width, case.height, case.border_px);
            let eroded = erode_weight_map(&actual, case.width, case.height, case.border_px);
            actual = dilated
                .iter()
                .zip(eroded.iter())
                .map(|(outer, inner)| (outer - inner).clamp(0.0, 1.0))
                .collect();
        }
        if case.feather_px > 0 {
            actual = crate::filters::gaussian_blur(
                &actual,
                case.width,
                case.height,
                case.feather_px as f32 / 3.0,
            );
        }
        assert_map_close(&actual, case.expected, case.name);
    }
}

#[test]
fn preview_and_export_share_refined_mask_wiring() {
    let frame = synthetic_frame(40, 30);
    let context = RenderContext {
        max_dimension: Some(20),
        exif_orientation: Some(1),
        ..RenderContext::default()
    };
    let mut adjustments = DevelopSettings::default();
    adjustments.masks.push(Mask::Radial(RadialMask {
        radius: 0.2,
        feather: 0.0,
        adjustments: MaskAdjustments {
            selection_refinement: refinement(5.0, 5.0, 5.0),
            exposure: 1.0,
            ..MaskAdjustments::default()
        },
        ..RadialMask::default()
    }));

    let base = prepare_preview_base(&frame, &context).unwrap();
    let preview = render_from_base(&base, &adjustments).unwrap();
    let export = render_with(&frame, &adjustments, &context).unwrap();

    assert_eq!(
        (preview.width, preview.height),
        (export.width, export.height)
    );
    assert_eq!(preview.pixels, export.pixels);
}

fn refinement(expand_pct: f32, border_pct: f32, feather_pct: f32) -> MaskSelectionRefinement {
    MaskSelectionRefinement {
        expand_pct,
        border_pct,
        feather_pct,
    }
}

fn synthetic_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width - 1) as f32;
            let fy = y as f32 / (height - 1) as f32;
            rgb.extend_from_slice(&[0.2 + 0.6 * fx, 0.2 + 0.6 * fy, 0.2 + 0.3 * (fx + fy)]);
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        [
            [0.4124, 0.3576, 0.1805, 0.0],
            [0.2126, 0.7152, 0.0722, 0.0],
            [0.0193, 0.1192, 0.9505, 0.0],
        ],
        [2.0, 1.0, 1.5, 1.0],
        "TestCam",
    )
}

fn assert_map_close(actual: &[f32], expected: &[f32], label: &str) {
    assert_eq!(actual.len(), expected.len(), "{label}");
    for (index, (actual, expected)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (actual - expected).abs() <= 2.0e-6,
            "{label} pixel {index}: {actual} != {expected}"
        );
    }
}
