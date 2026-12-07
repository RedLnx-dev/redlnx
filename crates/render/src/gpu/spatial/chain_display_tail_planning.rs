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
use crate::operators::colour::tone_curve_unified::ToneCurveParams;
use crate::operators::lut3d::Lut3D;
use std::sync::Arc;

fn tone(levers: [f32; 4]) -> tone_log_gpu::ToneLogParams {
    let [highlights, shadows, whites, blacks] = levers;
    tone_log_gpu::ToneLogParams {
        highlights,
        shadows,
        whites,
        blacks,
        exposure_ev: 1.25,
    }
}

fn chroma() -> ChromaScaleParams {
    ChromaScaleParams {
        chroma_contrast: 0.0,
        exposure_ev: 0.0,
        zones: crate::operators::colour::chroma_lever::TonalZoneTable::EMPTY,
    }
}

fn curve() -> UnifiedToneCurve {
    UnifiedToneCurve::build(
        &ToneCurveParams {
            exposure_ev: 1.25,
            contrast: 0.55,
            ..ToneCurveParams::NEUTRAL
        },
        true,
    )
}

fn engaged_tables() -> DisplayCurveTables {
    DisplayCurveTables {
        dcp: None,
        profile: Some([vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]]),
        tone: Some([vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]].concat()),
        point: Some([vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]]),
    }
}

fn engaged_looks() -> Vec<PostLut> {
    vec![PostLut {
        lut: Arc::new(Lut3D::identity(2)),
        weight: 1.0,
    }]
}

fn kinds(run: &ChainRun) -> Vec<ChainOpKind> {
    run.kinds()
}

/// Both neutral: the run enters at the CAM ODT — no ToneLog payload exists
/// anywhere in it — and still carries every non-identity curve row and the
/// look LUTs past it.
#[test]
fn tone_and_chroma_neutral_enter_at_cam_odt_carrying_curves_and_looks() {
    let run = plan_display_tail(
        tone([0.0; 4]),
        &curve(),
        chroma(),
        &engaged_tables(),
        &engaged_looks(),
        OutputProfile::Srgb,
        None,
    );
    assert_eq!(
        kinds(&run),
        vec![
            ChainOpKind::CamOdt,
            ChainOpKind::CurveDomain,
            ChainOpKind::ProfileCurve,
            ChainOpKind::ToneCurve,
            ChainOpKind::PointCurves,
            ChainOpKind::CurveDomain,
            ChainOpKind::PostLut,
        ]
    );
}
