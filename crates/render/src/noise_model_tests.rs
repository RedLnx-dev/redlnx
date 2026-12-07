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
fn measured_profile_interpolates_and_overrides_analytic() {
    // A two-bucket synthetic profile with deliberately huge coeffs so the
    // measured path is unmistakably different from the analytic fallback.
    let prof = CameraNoiseProfile {
        make: "Acme".into(),
        model: "Z1".into(),
        buckets: vec![(100, 0.0, 0.0), (1600, 0.04, 0.04)],
    };
    let measured = MeasuredProfiles::with_profiles(vec![prof]);

    // Below range clamps to first bucket (clean).
    assert_eq!(
        resolve_coeffs(&measured, Some("Acme"), Some("Z1"), 50),
        NoiseCoeffs { a: 0.0, b: 0.0 }
    );
    // Mid-range interpolates (log-ISO midpoint between 100 and 1600 is 400).
    let mid = resolve_coeffs(&measured, Some("Acme"), Some("Z1"), 400);
    assert!(
        mid.a > 0.0 && mid.a < 0.04,
        "interp inside bracket: {mid:?}"
    );
    // Above range clamps to last bucket.
    assert_eq!(
        resolve_coeffs(&measured, Some("Acme"), Some("Z1"), 6400),
        NoiseCoeffs { a: 0.04, b: 0.04 }
    );
    // Unmeasured body falls through to analytic (no panic, no zero-jump).
    let unknown = resolve_coeffs(&measured, Some("Other"), Some("X9"), 1600);
    assert_eq!(unknown, analytic_coeffs(1600));
}
