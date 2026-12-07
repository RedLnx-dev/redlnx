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

use super::*;

#[test]
fn generation_and_photo_gate_reject_late_frames() {
    let state = OwnerState {
        photo_id: Some("new.raw".into()),
        last_key: Some(key("new.raw", 8, PreviewTier::Progressive2048)),
        ..Default::default()
    };
    assert!(!key_is_current(
        &state,
        &key("old.raw", 9, PreviewTier::Full)
    ));
    assert!(!key_is_current(
        &state,
        &key("new.raw", 7, PreviewTier::Full)
    ));
    assert!(key_is_current(
        &state,
        &key("new.raw", 8, PreviewTier::Full)
    ));
    assert!(!should_downgrade_session(PresentReason::KeyStale));
    assert!(!should_downgrade_session(PresentReason::RouteChanged));
    assert!(!should_downgrade_session(PresentReason::SurfaceTransient));
    assert!(should_downgrade_session(PresentReason::SurfaceLostTwice));
    assert!(should_downgrade_session(PresentReason::SurfaceValidation));
}

#[test]
fn transient_surface_refusal_keeps_session_and_resident_frame() {
    let resident = fact(3, PreviewTier::Progressive2048, 2048, 1365);
    let mut state = OwnerState {
        resident_fact: Some(resident),
        ..Default::default()
    };
    let current = ResidentSlot::new();
    current.park(7_u8);

    apply_present_refusal(&mut state, &current, PresentReason::SurfaceTransient);

    assert_eq!(state.resident_fact, Some(resident));
    assert!(state.downgrade.is_none());
    assert_eq!(current.map(|value| *value), Some(7));

    apply_present_refusal(&mut state, &current, PresentReason::SurfaceValidation);

    assert!(state.resident_fact.is_none());
    assert_eq!(
        state.downgrade,
        Some(RoutingReason::NativeFailedRetryCompressed)
    );
    assert!(current.take().is_none());
}

fn fact(coherence_id: u64, tier: PreviewTier, width: u32, height: u32) -> TierFact {
    TierFact {
        coherence_id,
        tier,
        width,
        height,
        canvas: (width, height),
        region: FrameRegion::full((width, height)),
        base_long: width.max(height),
    }
}

fn key(photo_id: &str, generation: u64, tier: PreviewTier) -> PreviewFrameKey {
    PreviewFrameKey::full(photo_id.into(), generation, generation, tier, 4, 3)
}
