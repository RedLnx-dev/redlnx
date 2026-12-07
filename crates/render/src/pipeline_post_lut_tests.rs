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
use crate::PostLut;
use crate::operators::lut3d::{Lut3D, apply_3d_lut};
use std::sync::Arc;

const SYNTH_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [0.4124, 0.3576, 0.1805, 0.0],
    [0.2126, 0.7152, 0.0722, 0.0],
    [0.0193, 0.1192, 0.9505, 0.0],
];

fn synthetic_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width.max(2) - 1) as f32;
            let fy = y as f32 / (height.max(2) - 1) as f32;
            rgb.push(0.10 + 0.55 * fx);
            rgb.push(0.10 + 0.55 * fy);
            rgb.push(0.10 + 0.30 * (fx + fy));
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        SYNTH_CAM_TO_XYZ,
        [1.0, 1.0, 1.0, 1.0],
        "TestCam",
    )
}

#[test]
fn scene_linear_render_uses_supplied_subject_raster() {
    use crate::operators::masks_semantic::{MaskRasterSource, RasterRef, SemanticMaskKind};

    struct FullSubject(Vec<f32>);
    impl MaskRasterSource for FullSubject {
        fn raster(&self, _id: &str, kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
            (kind == SemanticMaskKind::Subject).then_some(RasterRef {
                width: 48,
                height: 32,
                weights: &self.0,
            })
        }
    }

    let frame = synthetic_frame(48, 32);
    let mut adj = DevelopSettings::default();
    let mut subject = redlnx_common::SubjectMask::default();
    subject.adjustments.exposure = 2.0;
    adj.masks.push(redlnx_common::Mask::Subject(subject));
    let ctx = RenderContext::default();
    let without = render_scene_linear(&frame, &adj, &ctx).unwrap();
    let with =
        render_scene_linear_rasters(&frame, &adj, &ctx, &FullSubject(vec![1.0; 48 * 32])).unwrap();
    assert_ne!(
        with.pixels, without.pixels,
        "TIFF-32f masks must reach the scene-linear operator"
    );
}

fn grading_lut() -> Lut3D {
    let mut lut = Lut3D::identity(8);
    for e in &mut lut.data {
        e[0] *= 0.92;
        e[2] = (e[2] * 1.05).min(1.0);
    }
    lut
}

/// `post_luts = [L]` must be bit-identical to rendering without post LUTs and
/// applying L afterwards: for sRGB output the seam is the last step.
#[test]
fn post_lut_equals_render_then_apply() {
    let frame = synthetic_frame(48, 32);
    let adj = DevelopSettings::default();
    let ctx = RenderContext::default();
    let lut = grading_lut();

    let mut expected = render_with(&frame, &adj, &ctx).expect("plain render");
    apply_3d_lut(&mut expected, &lut);

    let post = [PostLut {
        lut: Arc::new(lut),
        weight: 1.0,
    }];
    let got =
        render_with_profile_luts(&frame, &adj, &ctx, crate::color::OutputProfile::Srgb, &post)
            .expect("post-lut render");

    assert_eq!(
        got.pixels, expected.pixels,
        "post_luts seam drifted from render+apply"
    );
}
