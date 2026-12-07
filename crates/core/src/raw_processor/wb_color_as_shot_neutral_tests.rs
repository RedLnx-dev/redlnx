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

use super::{compute_camera_neutral_estimate, compute_camera_neutral_xyz};

/// A well-conditioned, generic camera→XYZ matrix (3×4, 4th col = G2 = 0) so
/// the McCamy step is valid. Stand-in for a real DNG `ColorMatrix`.
fn cam_to_xyz() -> [[f32; 4]; 3] {
    [
        [0.45, 0.36, 0.18, 0.0],
        [0.22, 0.71, 0.07, 0.0],
        [0.02, 0.11, 0.95, 0.0],
    ]
}

/// For a DNG, rawler stores `wb_coeffs = 1/AsShotNeutral`
/// (`rawler-0.7.2 decoders/dng.rs:291`). This mirrors that, so a test can
/// feed a known vendor `AsShotNeutral` straight into the estimate.
fn wb_coeffs_from_as_shot_neutral(asn: [f32; 3]) -> [f32; 4] {
    [1.0 / asn[0], 1.0 / asn[1], 1.0 / asn[2], f32::NAN]
}

#[test]
fn dng_as_shot_neutral_drives_the_estimate() {
    let m = cam_to_xyz();
    let asn = [0.78_f32, 1.0, 1.55];
    let xyz = compute_camera_neutral_xyz(&wb_coeffs_from_as_shot_neutral(asn), &m).unwrap();
    let mapped: [f32; 3] =
        std::array::from_fn(|i| m[i][0] * asn[0] + m[i][1] * asn[1] + m[i][2] * asn[2]);
    for i in 0..3 {
        assert!((xyz[i] - mapped[i]).abs() < 1e-6);
    }
    let (cct, _tint, conf) =
        compute_camera_neutral_estimate(&wb_coeffs_from_as_shot_neutral(asn), &m);
    assert!(
        cct > 0 && conf > 0.0,
        "a valid AsShotNeutral + matrix must give a real as-shot estimate, got cct={cct}"
    );

    // AsShotNeutral is a neutral *ratio*: scaling it uniformly leaves the
    // as-shot chromaticity unchanged, so the estimate MUST be invariant —
    // proof the tag's ratio (not its absolute magnitude) drives the result.
    let scaled = [asn[0] * 2.0, asn[1] * 2.0, asn[2] * 2.0];
    let (cct_scaled, _, _) =
        compute_camera_neutral_estimate(&wb_coeffs_from_as_shot_neutral(scaled), &m);
    assert_eq!(
        cct, cct_scaled,
        "uniform AsShotNeutral scale must not change the estimate ({cct} vs {cct_scaled})"
    );

    // A different AsShotNeutral (different ratio = warmer light) must move
    // the estimate — proof the vendor tag drives it, not a constant.
    let warm = [1.30_f32, 1.0, 0.70];
    let (cct_warm, _, _) =
        compute_camera_neutral_estimate(&wb_coeffs_from_as_shot_neutral(warm), &m);
    assert_ne!(
        cct, cct_warm,
        "a different AsShotNeutral must change the estimate ({cct} vs {cct_warm})"
    );
}
