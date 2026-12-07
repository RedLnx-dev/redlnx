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
fn ui_round_trip_through_camera_profile_is_lossless_for_baseline() {
    // Round-trip invariant for the baseline UI selections: the profile each
    // one is written as must read back to the same UI bucket.
    for (ui, written) in [
        (UiSelection::Neutral, CameraProfile::AdobeNeutral),
        (UiSelection::Standard, CameraProfile::CanonStandard),
        (UiSelection::Landscape, CameraProfile::CanonLandscape),
        (UiSelection::Portrait, CameraProfile::CanonPortrait),
        (UiSelection::Monochrome, CameraProfile::ColorlessLnx),
    ] {
        let back = camera_profile_to_ui(&written);
        assert_eq!(ui, back, "round-trip drifted for {ui:?}");
    }
    // Custom and ExternalDcp keep their verbatim payload.
    let custom = UiSelection::Custom("Lumariver-Sony-A7IV-2024".into());
    assert_eq!(
        camera_profile_to_ui(&CameraProfile::Custom("Lumariver-Sony-A7IV-2024".into())),
        custom
    );
    // ExternalDcp is written as Custom(name); read back is Custom (the writer
    // has no way to know it was a file picker vs a manual paste).
    // What matters for the invariant: the verbatim string survives.
    match camera_profile_to_ui(&CameraProfile::Custom("MyLens.dcp".into())) {
        UiSelection::Custom(s) => assert_eq!(s, "MyLens.dcp"),
        other => panic!("ExternalDcp round-trip drifted to {other:?}"),
    }
}
