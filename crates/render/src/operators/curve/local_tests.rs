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

fn lifted_payload() -> LocalCurvePayload {
    LocalCurvePayload {
        main: vec![
            "0, 0".into(),
            "64, 96".into(),
            "192, 208".into(),
            "255, 255".into(),
        ],
        ..LocalCurvePayload::default()
    }
}

fn scene(width: u32, height: u32) -> LinearImage {
    let count = (width * height) as usize;
    LinearImage {
        width,
        height,
        pixels: (0..count)
            .map(|index| {
                let t = index as f32 / count as f32;
                [0.05 + 0.9 * t, 0.4 - 0.3 * t, 0.15 + 0.5 * t * t]
            })
            .collect(),
    }
}

fn layer(payload: Option<&LocalCurvePayload>, refine: f32, weight: f32, count: usize) -> Layer {
    let resolved = payload.and_then(|payload| {
        resolve(&MaskAdjustments {
            curves: Some(payload.clone()),
            curve_refine_saturation: refine,
            ..MaskAdjustments::default()
        })
    });
    Layer {
        weights: vec![weight; count].into(),
        tables: resolved.as_ref().map(|(tables, _)| tables.clone()),
        refine_saturation: resolved.map_or(100.0, |(_, refine)| refine),
    }
}

fn stack(image: &LinearImage, layers: Vec<Layer>) -> Stack {
    Stack {
        width: image.width,
        height: image.height,
        layers,
        ..Stack::default()
    }
}

#[test]
fn a_selection_that_does_not_match_the_frame_refuses_the_whole_row() {
    let base = scene(8, 8);
    let mut image = base.clone();
    let mut mismatched = stack(
        &base,
        vec![layer(
            Some(&lifted_payload()),
            100.0,
            1.0,
            base.pixel_count(),
        )],
    );
    mismatched.width += 1;
    assert!(!engages(&image, &mismatched));
    apply(&mut image, &mismatched);
    assert_eq!(image.pixels, base.pixels);
}

/// An absent/incompatible automatic plan must be refused before the weights
/// are oriented. An asymmetric stack and a non-neutral orientation prove the
/// return leaves the whole stack untouched (no partial transport).
#[test]
fn a_refused_auto_plan_leaves_an_oriented_asymmetric_stack_intact() {
    use crate::operators::detail::DetailScale;

    let (w, h) = (3u32, 2u32);
    let weights: Vec<f32> = (0..(w * h) as usize).map(|index| index as f32).collect();
    let capture = Capture {
        active: true,
        source: (w, h),
        native: Some((6000, 4000)),
        stack: Mutex::new(Stack {
            width: w,
            height: h,
            ..Stack::default()
        }),
        resolved: Mutex::new(None),
    };
    capture.push(&MaskAdjustments::default(), weights.clone());

    let auto = redlnx_common::TransformSettings {
        upright_mode: redlnx_common::UprightMode::Auto,
        ..Default::default()
    };
    let error = capture
        .apply_geometry(Some(6), &auto, DetailScale::NATIVE)
        .expect_err("Upright-auto without the frame's plan must refuse");
    assert!(error.to_string().contains("Upright-auto"), "{error}");

    let stack = capture.snapshot().expect("active");
    assert_eq!(
        (stack.width, stack.height),
        (w, h),
        "the refusal must not have oriented the stack"
    );
    assert_eq!(
        stack.layers[0]
            .weights
            .host()
            .expect("host weights")
            .as_ref(),
        weights.as_slice(),
        "the refusal must not have touched a single weight"
    );
}
