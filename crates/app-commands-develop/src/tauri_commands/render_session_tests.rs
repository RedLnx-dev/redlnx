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
#[test]
fn develop_edit_state_deserialises_the_js_snapshot_shape() {
    let adjustments = serde_json::to_value(DevelopSettings::default()).unwrap();
    let json = serde_json::json!({
        "adjustments": adjustments,
        "mood": { "axes": { "Luce": 0.5 } },
        "displayCm": true,
        "lrSeamV1": true,
        "baselineHold": true,
        "drag": "exposure",
        "fullRes": false,
        "refineEligible": true
    });
    let state: DevelopEditState =
        serde_json::from_value(json).expect("JS snapshot shape must deserialise");
    assert!(state.display_cm);
    assert!(state.lr_seam_v1);
    assert!(state.baseline_hold);
    assert_eq!(state.drag.as_deref(), Some("exposure"));
    assert!(!state.full_res);
    assert!(state.refine_eligible);
}

#[test]
fn cancelled_bayer_source_decode_rearms_from_provisional_pixels() {
    use redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus;

    let adjustments = serde_json::to_value(DevelopSettings::default()).unwrap();
    let mut state: DevelopEditState =
        serde_json::from_value(serde_json::json!({ "adjustments": adjustments })).unwrap();
    state.denoise_strength = 50.0;

    assert!(bayer_refine_needed(
        &state,
        Some(BayerRefineStatus::Pending)
    ));
    assert!(
        !bayer_refine_base_reusable(RenderKind::DenoisePlane, BayerRefineStatus::Pending),
        "a retry must rebuild even when source decode survived cancellation"
    );
    assert!(!bayer_refine_needed(
        &state,
        Some(BayerRefineStatus::NotNeeded)
    ));
    assert!(!bayer_refine_needed(&state, Some(BayerRefineStatus::Final)));
}
