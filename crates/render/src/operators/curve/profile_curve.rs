// File - profile_curve.rs - the camera-profile baseline tone curve, display-referred, under the user curve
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
// The tonal half of a camera profile. It runs at the display-referred seam,
// under the user tone curve: profile first, user edits on top.
//
// It lives here, not in `camera_profile_presets.rs`: presets run upstream of
// the CAM ODT and must stay character-only, or they tone the frame twice. Here
// the ODT has finished, the buffer is display-linear [0,1], and the curve
// cannot re-enter the tonescale.
//
// Not included: the profile's LookTable (3D LUT) colour work, the residual the
// point curve does not explain (<=1.7 DN, systematic above x=0.65).
//
// No slider, env or UI: the curve is a function of the selected profile only,
// which keeps it out of the preview cache key (`camera_profile` is already
// there). Neutral has no curve; imported DCPs supply their own rendering.
//
// X-Trans-safe: a per-channel LUT with no spatial kernel.

use redlnx_common::{PointCurve, ToneCurvePoint, ToneCurveSettings};

use super::point_curves;
use crate::operators::colour::camera_profile_presets::CameraProfileBaseline;
use crate::pipeline::LinearImage;

/// Standard's baseline curve, sRGB-encoded on a 0-255 axis (the domain
/// `point_curves` applies its LUTs in and the reference was measured in),
/// written as `n / 255` to keep the measured numbers.
///
/// Measured: percentile pairs between the curve-free base and reference
/// renders of the same RAW, 11 scenes. Percentiles are equivariant under a
/// monotone map, and all scenes fall on one curve (leave-one-out residual
/// median 2.2 DN), so a static curve fits. Fit on [0, 0.95]; above, the curve
/// closes into white because clipping belongs to the levers.
///
/// Valid only on top of the per-model scene-grey baseline (a per-maker lift
/// gave 4.8 DN, body exposure differences): refitting on renders made without
/// it bakes exposure into the profile.
///
/// The fit gave `17, 50, 119, 202, 249` at the inner abscissas; the cameras'
/// own embedded JPEGs (seven RAWs, Standard style)
/// give `16, 47, 119, 196, 244` (the 215 point rests on two scenes). The values
/// below are corrected by eye on seven scenes over six bodies: shadows opened
/// (+3 DN at the foot, median per-scene correction +4 DN at x=25) and the
/// shoulder lowered by about half of the one measured request (-20/-29 DN at
/// 165/215 on a D5100 frame) so a backlit frame stops clipping 21 % above
/// 250 DN.
///
/// Shape: the foot goes down (-7 DN around x=0.24) so blacks do not float, the
/// crossing sits near 80 DN, the shoulder rises up to +25 DN before white. The
/// mid is not pinned: where the base sits at 127 DN the reference sits at ~143.
const STANDARD_POINTS: [(f32, f32); 7] = [
    (0.0, 0.0),
    (25.0 / 255.0, 20.0 / 255.0),
    (60.0 / 255.0, 53.0 / 255.0),
    (110.0 / 255.0, 119.0 / 255.0),
    (165.0 / 255.0, 190.0 / 255.0),
    (215.0 / 255.0, 238.0 / 255.0),
    (1.0, 1.0),
];

/// Standard Compatible's curve: the fit above before the by-eye correction, the
/// tone an imported develop was made on. Measured on reference renders. On zero-slider reference
/// renders over six bodies it leaves 1.4 L* RMS on neutrals where the Standard
/// points leave 2.4. Same per-model scene-grey condition as Standard.
const STANDARD_COMPATIBLE_POINTS: [(f32, f32); 7] = [
    (0.0, 0.0),
    (25.0 / 255.0, 17.0 / 255.0),
    (60.0 / 255.0, 50.0 / 255.0),
    (110.0 / 255.0, 119.0 / 255.0),
    (165.0 / 255.0, 202.0 / 255.0),
    (215.0 / 255.0, 249.0 / 255.0),
    (1.0, 1.0),
];

/// Landscape and Portrait are Standard's curve plus offsets at its inner
/// abscissas, so a retune of
/// Standard carries them along. Measured reference Landscape/Portrait curves
/// sat within 3 DN of the unretuned Standard; the offsets are set by eye, not
/// measured.
const fn over_standard(offsets: [f32; 5]) -> [(f32, f32); 7] {
    let mut points = STANDARD_POINTS;
    let mut i = 0;
    while i < offsets.len() {
        points[i + 1].1 += offsets[i] / 255.0;
        i += 1;
    }
    points
}

/// A firmer S than Standard: foot 3-5 DN deeper, shoulder 3 DN higher.
const LANDSCAPE_POINTS: [(f32, f32); 7] = over_standard([-3.0, -5.0, -1.0, 3.0, 3.0]);
/// Softer than Standard: 1 DN up through the mids, shoulder 2 DN down.
const PORTRAIT_POINTS: [(f32, f32); 7] = over_standard([1.0, 1.0, 1.0, -2.0, -2.0]);

/// Camera ACROS + the Monochrome tone settings: measured on reference renders
/// of 7 Fuji scenes (1536 px sRGB) against the native character-only baseline.
/// Leave-one-scene-out median residual 1.87 DN.
const MONOCHROME_POINTS: [(f32, f32); 7] = [
    (0.0, 0.0),
    (25.0 / 255.0, 13.0 / 255.0),
    (60.0 / 255.0, 44.0 / 255.0),
    (110.0 / 255.0, 118.0 / 255.0),
    (165.0 / 255.0, 200.0 / 255.0),
    (215.0 / 255.0, 251.0 / 255.0),
    (1.0, 1.0),
];

/// The baseline curve of a profile, or `None` when the profile carries none.
/// `None` skips the operator, so a Neutral render stays bit-identical.
fn points_for(baseline: CameraProfileBaseline) -> Option<&'static [(f32, f32)]> {
    match baseline {
        CameraProfileBaseline::Standard => Some(&STANDARD_POINTS),
        CameraProfileBaseline::StandardCompatible => Some(&STANDARD_COMPATIBLE_POINTS),
        CameraProfileBaseline::Landscape => Some(&LANDSCAPE_POINTS),
        CameraProfileBaseline::Portrait => Some(&PORTRAIT_POINTS),
        CameraProfileBaseline::Monochrome => Some(&MONOCHROME_POINTS),
        CameraProfileBaseline::Neutral => None,
    }
}

/// Calibrated native points; Neutral has no baseline curve.
pub(crate) fn baseline_settings(baseline: CameraProfileBaseline) -> Option<ToneCurveSettings> {
    let points = points_for(baseline)?;
    Some(ToneCurveSettings {
        point_curve: PointCurve {
            points: points
                .iter()
                .map(|(i, o)| ToneCurvePoint::new(*i, *o))
                .collect(),
            ..PointCurve::default()
        },
        ..ToneCurveSettings::default()
    })
}

pub fn apply(image: &mut LinearImage, baseline: CameraProfileBaseline) {
    let Some(settings) = baseline_settings(baseline) else {
        return;
    };
    point_curves::apply_baked_channel_luts(
        image,
        &point_curves::baked_profile_luts(&settings),
        false,
    );
}
