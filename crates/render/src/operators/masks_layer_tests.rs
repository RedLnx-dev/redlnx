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
// Golden contracts for top-level mask-layer ordering. These use exact semantic
// weights so a regression cannot hide behind geometry or raster resampling.

use super::*;
use crate::operators::masks_semantic::RasterRef;
use redlnx_common::{NativePointColorSample, SkyMask, SubjectMask};

#[derive(Debug)]
struct Raster {
    weights: Vec<f32>,
}

struct Source {
    top: Raster,
    lower: Raster,
}

impl MaskRasterSource for Source {
    fn raster(&self, id: &str, _kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
        let raster = match id {
            "top" => &self.top,
            "lower" => &self.lower,
            _ => return None,
        };
        Some(RasterRef {
            width: raster.weights.len() as u32,
            height: 1,
            weights: &raster.weights,
        })
    }
}

fn image() -> LinearImage {
    LinearImage {
        width: 4,
        height: 1,
        pixels: vec![[0.25; 3]; 4],
    }
}

fn subject(id: &str, exposure: f32, density: f32) -> Mask {
    Mask::Subject(SubjectMask {
        id: id.into(),
        density,
        adjustments: MaskAdjustments {
            exposure,
            ..Default::default()
        },
        ..Default::default()
    })
}

fn sky(id: &str, exposure: f32) -> Mask {
    Mask::Sky(SkyMask {
        id: id.into(),
        adjustments: MaskAdjustments {
            exposure,
            ..Default::default()
        },
        ..Default::default()
    })
}

fn render(masks: &[Mask], source: &Source) -> LinearImage {
    let mut out = image();
    apply_with_rasters(&mut out, masks, DetailScale::NATIVE, source);
    out
}

fn assert_value(actual: [f32; 3], expected: f32) {
    for channel in actual {
        assert!(
            (channel - expected).abs() <= 1e-6,
            "{actual:?} != {expected}"
        );
    }
}

#[test]
fn neutral_top_restores_base_and_soft_density_is_applied_once() {
    let source = Source {
        top: Raster {
            weights: vec![1.0, 1.0, 1.0, 1.0],
        },
        lower: Raster {
            weights: vec![1.0; 4],
        },
    };
    let dark = sky("lower", -1.0);
    let neutral = subject("top", 0.0, 100.0);
    let soft_bright = subject("top", 1.0, 50.0);

    assert_value(render(&[neutral, dark.clone()], &source).pixels[0], 0.25);
    assert_value(render(&[soft_bright], &source).pixels[0], 0.375);
    assert_value(
        render(&[subject("top", 0.0, 50.0), dark], &source).pixels[0],
        0.1875,
    );
}

#[test]
fn native_skin_candidate_is_not_polluted_by_lower_masks() {
    const SIDE: usize = 32;
    let line = crate::operators::colour::skin_tone::skin_line_deg();
    let (sin, cos) = (line + 9.0).to_radians().sin_cos();
    let skin = crate::oklab::oklab_to_linear_rgb(0.45, 0.08 * cos, 0.08 * sin);
    let source = Source {
        top: Raster {
            weights: vec![1.0; SIDE * SIDE],
        },
        lower: Raster {
            weights: vec![1.0; SIDE * SIDE],
        },
    };
    let top = Mask::Subject(SubjectMask {
        id: "top".into(),
        density: 100.0,
        adjustments: MaskAdjustments {
            native_point_colors: vec![NativePointColorSample {
                id: "skin".into(),
                sample_rgb: skin,
                range: 100.0,
                skin_tone: 100.0,
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    });
    let lower = sky("lower", 2.0);
    let render = |masks: &[Mask]| {
        let mut out = LinearImage {
            width: SIDE as u32,
            height: SIDE as u32,
            pixels: vec![skin; SIDE * SIDE],
        };
        apply_with_rasters(&mut out, masks, DetailScale::NATIVE, &source);
        out
    };
    let isolated = render(std::slice::from_ref(&top));
    // The editor's verdict is the operator's own: the rotation it reports is
    // the one the render applied.
    let Mask::Subject(subject) = &top else {
        unreachable!()
    };
    let frame = LinearImage {
        width: SIDE as u32,
        height: SIDE as u32,
        pixels: vec![skin; SIDE * SIDE],
    };
    let analysis = skin_tone_analysis(
        (&frame, &frame),
        std::slice::from_ref(&top),
        "top",
        subject.adjustments.native_point_colors.first(),
        &source,
        None,
        DetailScale::NATIVE,
    )
    .expect("the mask resolves");
    let hue = |rgb: [f32; 3]| {
        let lab = crate::oklab::linear_rgb_to_oklab(rgb[0], rgb[1], rgb[2]);
        lab[2].atan2(lab[1]).to_degrees()
    };
    let planned = crate::operators::colour::skin_tone::planned_rotation_deg(&analysis, 100.0);
    assert!((hue(isolated.pixels[0]) - hue(skin) - planned).abs() < 0.05);
    let stacked = render(&[top, lower]);
    assert_ne!(isolated.pixels[0], skin, "skin correction must engage");
    assert_eq!(
        stacked.pixels, isolated.pixels,
        "lower masks must not enter native skin statistics or correction"
    );
}
