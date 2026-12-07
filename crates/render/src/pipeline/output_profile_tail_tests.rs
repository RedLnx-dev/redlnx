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
// Goldens for the display tail's output profile: what each of the four targets
// must and must not do to the pixels.
//
// The fixture's camera matrix is the Rec.2020 one, so the frame carries colour
// no sRGB container holds. That is the only way to tell a tail that closes on
// the requested gamut from one that closes on sRGB and re-containers: both
// write valid files.

use super::*;
use crate::PostLut;
use crate::color::{OutputProfile, XYZ_D65_TO_SRGB, mat3_mul_mat3, mat3_mul_vec3};
use crate::operators::lut3d::Lut3D;
use std::sync::Arc;

const WIDE: [OutputProfile; 3] = [
    OutputProfile::AdobeRgb,
    OutputProfile::DisplayP3,
    OutputProfile::Rec2020,
];

/// Above the ~1e-4 residual between the locked sRGB matrix and the one derived
/// from published primaries, far below a colour really outside the cube.
const OUTSIDE_TOL: f32 = 1.0e-3;

fn rec2020_camera_matrix() -> [[f32; 4]; 3] {
    let m = OutputProfile::Rec2020.rgb_to_xyz();
    [
        [m[0][0], m[0][1], m[0][2], 0.0],
        [m[1][0], m[1][1], m[1][2], 0.0],
        [m[2][0], m[2][1], m[2][2], 0.0],
    ]
}

/// A hue sweep at rising reach: rows walk the saturation the tail has to decide
/// about, columns walk the hue circle through the primaries and secondaries.
fn saturated_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let reach = 0.30 + 0.60 * y as f32 / (height.max(2) - 1) as f32;
        for x in 0..width {
            let hue = x as f32 / width as f32;
            let (r, g, b) = match (hue * 6.0) as u32 {
                0 => (1.0, hue * 6.0, 0.0),
                1 => (2.0 - hue * 6.0, 1.0, 0.0),
                2 => (0.0, 1.0, hue * 6.0 - 2.0),
                3 => (0.0, 4.0 - hue * 6.0, 1.0),
                4 => (hue * 6.0 - 4.0, 0.0, 1.0),
                _ => (1.0, 0.0, 6.0 - hue * 6.0),
            };
            rgb.push(r * reach);
            rgb.push(g * reach);
            rgb.push(b * reach);
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        rec2020_camera_matrix(),
        [1.0, 1.0, 1.0, 1.0],
        "TestCam",
    )
}

fn look() -> Vec<PostLut> {
    let mut lut = Lut3D::identity(9);
    for (i, e) in lut.data.iter_mut().enumerate() {
        let t = i as f32 / 728.0;
        e[0] = (e[0] * 0.88 + 0.06 * t).clamp(0.0, 1.0);
        e[2] = (e[2] * 1.10).min(1.0);
    }
    vec![PostLut {
        lut: Arc::new(lut),
        weight: 1.0,
    }]
}

/// Fraction of pixels whose colour, expressed in linear sRGB, falls outside the
/// sRGB cube — i.e. colour the sRGB container could not have carried.
fn outside_srgb_fraction(image: &LinearImage, profile: OutputProfile) -> f32 {
    let to_srgb = mat3_mul_mat3(&XYZ_D65_TO_SRGB, &profile.rgb_to_xyz());
    let outside = image
        .pixels
        .iter()
        .filter(|px| {
            mat3_mul_vec3(&to_srgb, **px)
                .iter()
                .any(|&c| !(-OUTSIDE_TOL..=1.0 + OUTSIDE_TOL).contains(&c))
        })
        .count();
    outside as f32 / image.pixels.len() as f32
}

fn render(profile: OutputProfile, adj: &DevelopSettings, luts: &[PostLut]) -> LinearImage {
    render_with_profile_luts(
        &saturated_frame(64, 24),
        adj,
        &RenderContext::default(),
        profile,
        luts,
    )
    .expect("render")
}

/// A wide export keeps colour outside sRGB and stays inside its own gamut. A
/// tail closing on sRGB zeroes the first assert, and nothing else would notice:
/// an sRGB-gamut file in Rec.2020 is a valid Rec.2020 file.
#[test]
fn a_wide_render_keeps_colour_the_srgb_container_cannot_hold() {
    let adj = DevelopSettings::default();
    assert_eq!(
        outside_srgb_fraction(&render(OutputProfile::Srgb, &adj, &[]), OutputProfile::Srgb),
        0.0,
        "the sRGB export must be inside sRGB by construction"
    );
    for profile in WIDE {
        let image = render(profile, &adj, &[]);
        let outside = outside_srgb_fraction(&image, profile);
        println!(
            "[gamut-position] {}: {:.2}% of the frame is outside sRGB (the export gamut holds \
             colour the sRGB boundary would have compressed away)",
            profile.token(),
            100.0 * outside
        );
        assert!(
            outside > 0.02,
            "{}: only {:.4}% of the frame is outside sRGB — the tail closed on the wrong gamut",
            profile.token(),
            100.0 * outside
        );
        assert!(
            image
                .pixels
                .iter()
                .all(|px| px.iter().all(|&c| (0.0..=1.0).contains(&c))),
            "{}: the export left its own [0,1] cube",
            profile.token()
        );
    }
}

/// An engaged look is sRGB-baked, so its render must reproduce the sRGB
/// composition bit-exactly (look in its own cube, then remap); any drift means
/// the cube was sampled on foreign coordinates.
#[test]
fn an_engaged_look_reproduces_the_srgb_composition_exactly() {
    let adj = DevelopSettings::default();
    let luts = look();
    for profile in WIDE {
        let mut expected = render(OutputProfile::Srgb, &adj, &luts);
        remap_srgb_to_output(&mut expected, profile);
        assert_eq!(
            render(profile, &adj, &luts).pixels,
            expected.pixels,
            "{}: the compatibility path drifted from the sRGB look composition",
            profile.token()
        );
    }
}

/// A seam row the resident run already applied is not applied again.
/// `DisplaySeamCovered` is the only applied-state authority; a covered row
/// leaves the pixels unchanged and still reports zero in the breakdown (covered
/// is not vanished).
#[test]
fn covered_seam_rows_are_never_applied_twice() {
    let source = LinearImage {
        width: 2,
        height: 1,
        pixels: vec![[0.2, 0.4, 0.6], [0.7, 0.5, 0.3]],
    };

    // A user point curve that definitely moves display values.
    let mut curved = DevelopSettings::default();
    curved.tone_curve_settings.point_curve = redlnx_common::PointCurve {
        points: vec![
            redlnx_common::ToneCurvePoint::new(0.0, 0.0),
            redlnx_common::ToneCurvePoint::new(0.5, 0.7),
            redlnx_common::ToneCurvePoint::new(1.0, 1.0),
        ],
        ..redlnx_common::PointCurve::default()
    };
    curved.tone_curve_settings.use_point_curve = true;

    let run = |adj: &DevelopSettings, covered: DisplaySeamCovered, post_luts: &[PostLut]| {
        let mut image = source.clone();
        let mut timings = Vec::new();
        apply_display_referred_seam(
            &mut image,
            adj,
            CameraProfileBaseline::Neutral,
            post_luts,
            OutputProfile::Srgb,
            crate::display_domain::DisplayLinearDomain::Output(OutputProfile::Srgb),
            covered,
            None,
            &mut timings,
        );
        (image, timings)
    };

    // Curve row: covered → untouched and reported at zero; open → moved.
    let (covered, timings) = run(
        &curved,
        DisplaySeamCovered {
            curves: true,
            local_curves: false,
            post_luts: false,
        },
        &[],
    );
    assert_eq!(
        covered.pixels, source.pixels,
        "a covered curve row ran a second time"
    );
    assert!(
        timings
            .iter()
            .any(|(name, micros)| *name == "curve_rows_gpu" && *micros == 0),
        "a covered row must report zero, not vanish: {timings:?}"
    );
    let (open, _) = run(&curved, DisplaySeamCovered::default(), &[]);
    assert_ne!(
        open.pixels, source.pixels,
        "the control curve moved nothing, so the guard above is vacuous"
    );

    // Post-LUT row: covered (curve also covered) → untouched; open → moved.
    let red_half = Lut3D::from_samples(
        2,
        [0.0; 3],
        [1.0; 3],
        (0..8)
            .map(|i| {
                let r = (i & 1) as f32;
                let g = ((i >> 1) & 1) as f32;
                let b = ((i >> 2) & 1) as f32;
                [r * 0.5, g, b]
            })
            .collect(),
    )
    .expect("2^3 samples");
    let post = [PostLut {
        lut: Arc::new(red_half),
        weight: 1.0,
    }];

    let (covered, timings) = run(
        &DevelopSettings::default(),
        DisplaySeamCovered {
            curves: true,
            local_curves: false,
            post_luts: true,
        },
        &post,
    );
    assert_eq!(
        covered.pixels, source.pixels,
        "a covered post-LUT row ran a second time"
    );
    // The zero-report for a covered post-LUT row is emitted by the GPU arm; the
    // CPU-only build skips it silently (the pixel contract above still holds).
    #[cfg(feature = "gpu")]
    assert!(
        timings
            .iter()
            .any(|(name, micros)| *name == "post_lut_gpu" && *micros == 0),
        "a covered post-LUT row must report zero: {timings:?}"
    );
    #[cfg(not(feature = "gpu"))]
    let _ = &timings;
    let (open, _) = run(
        &DevelopSettings::default(),
        DisplaySeamCovered {
            curves: true,
            local_curves: false,
            post_luts: false,
        },
        &post,
    );
    assert_ne!(
        open.pixels, source.pixels,
        "the control LUT moved nothing, so the guard above is vacuous"
    );
}
