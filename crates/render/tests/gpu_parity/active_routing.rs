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
// Active-device routing contracts for supported chains and direct display seams.
// Adapter absence is a hard failure; CPU fallback is tested only at declared seams.

use std::sync::Arc;

use redlnx_common::{ToneCurvePoint, ToneCurveSettings};
use redlnx_render::PostLut;
use redlnx_render::color::OutputProfile;
#[cfg(feature = "render-audit")]
use redlnx_render::gpu::spatial::architecture_audit;
use redlnx_render::gpu::spatial::{self, chain};
use redlnx_render::operators::colour::camera_profile_presets::CameraProfileBaseline;
use redlnx_render::operators::colour::chroma_lever::ChromaScaleParams;
use redlnx_render::operators::colour::tone_curve_unified::ToneCurveParams;
use redlnx_render::operators::curve::display_curve_tables;
use redlnx_render::operators::lut3d::Lut3D;

use super::{chain_econ_adjustments, chain_econ_ctx, chain_econ_scene, harness};

fn tone_params() -> spatial::tone_log_gpu::ToneLogParams {
    spatial::tone_log_gpu::ToneLogParams {
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        exposure_ev: 0.5,
    }
}

fn chroma_params() -> ChromaScaleParams {
    ChromaScaleParams {
        chroma_contrast: 0.0,
        exposure_ev: 0.5,
        zones: redlnx_render::operators::colour::chroma_lever::TonalZoneTable::EMPTY,
    }
}

fn curve() -> redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve {
    redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve::build(
        &ToneCurveParams {
            exposure_ev: 0.5,
            contrast: 0.2,
            ..ToneCurveParams::NEUTRAL
        },
        true,
    )
}

#[test]
fn economically_negative_supported_run_executes_on_active_gpu() {
    let _ctx = harness::require_gpu();
    let mut image = chain_econ_scene(128, 96);
    let runs = chain::plan_economic(&chain_econ_adjustments(), &chain_econ_ctx(&image, 1.0));
    let run = runs.first().expect("engaged economic run");
    #[cfg(feature = "render-audit")]
    assert!(
        !architecture_audit::chain_economics::calibrated_gpu_is_faster(
            run,
            image.pixel_count(),
            false,
        )
    );

    let first = run.kinds()[0];
    let mut chains = chain::PlannedChains::new(runs, chain::ResidentLifetime::Run);
    assert!(chains.advance(first, &mut image));
    assert_eq!(
        chains.last_routing_reason(),
        Some(chain::GpuRoutingReason::GpuPlanned)
    );
    assert!(!chains.timings().is_zero());
}

/// The terminal seam as the app plans it: the CAM ODT, the profile / tone /
/// point curve stack and the look LUTs are one resident run that
/// executes on the active GPU and is handed over as the terminal frame. A CPU
/// curve or LUT row in between would show as a missing member here.
#[test]
fn display_terminal_carries_the_curve_stack_and_looks_in_one_gpu_run() {
    let _ctx = harness::require_gpu();
    let curve = curve();
    let mut settings = ToneCurveSettings::default();
    settings.parametric.highlights = 30.0;
    settings.parametric.shadows = -25.0;
    settings.point_curve.points = vec![
        ToneCurvePoint::new(0.0, 0.0),
        ToneCurvePoint::new(0.5, 0.62),
        ToneCurvePoint::new(1.0, 1.0),
    ];
    settings.rgb_curves.red = vec![
        ToneCurvePoint::new(0.0, 0.0),
        ToneCurvePoint::new(0.5, 0.56),
        ToneCurvePoint::new(1.0, 1.0),
    ];
    let tables = display_curve_tables(CameraProfileBaseline::Standard, &settings);
    let look = PostLut {
        lut: Arc::new(Lut3D::identity(2)),
        weight: 1.0,
    };

    let run = chain::plan_display_tail(
        tone_params(),
        &curve,
        chroma_params(),
        &tables,
        std::slice::from_ref(&look),
        OutputProfile::Srgb,
        None,
    );
    let kinds = run.kinds();
    for required in [
        chain::ChainOpKind::CamOdt,
        chain::ChainOpKind::ProfileCurve,
        chain::ChainOpKind::ToneCurve,
        chain::ChainOpKind::PointCurves,
        chain::ChainOpKind::PostLut,
    ] {
        assert!(
            kinds.contains(&required),
            "the terminal run is missing {required:?}: {kinds:?}"
        );
    }

    let first = kinds[0];
    let mut terminal = chain::PlannedChains::new(vec![run], chain::ResidentLifetime::Run);
    let image = chain_econ_scene(64, 48);
    assert!(
        terminal
            .advance_terminal(first, &image, &|| false)
            .is_some()
    );
    assert_eq!(
        terminal.last_routing_reason(),
        Some(chain::GpuRoutingReason::GpuPlanned)
    );
    assert!(!terminal.timings().is_zero());
}
