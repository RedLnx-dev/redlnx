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

fn approx_eq_mat(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3], eps: f32) -> bool {
    (0..3).all(|i| (0..3).all(|j| (a[i][j] - b[i][j]).abs() < eps))
}

// The hardcoded LIN_REC2020_TO_LIN_SRGB must equal the derivation
// from the published forward matrices (catches any transcription error).
#[test]
fn rec2020_to_srgb_matches_derivation() {
    let derived = mat3_mul_mat3(&XYZ_D65_TO_SRGB, &inv3(&XYZ_D65_TO_LIN_REC2020).unwrap());
    assert!(
        approx_eq_mat(&LIN_REC2020_TO_LIN_SRGB, &derived, 1e-4),
        "LIN_REC2020_TO_LIN_SRGB drifted from derivation: hardcoded {LIN_REC2020_TO_LIN_SRGB:?} vs derived {derived:?}"
    );
}

// The table replaces a power per channel, so it has to be the same
// function, not a close one: check every code transition at the ULP below,
// at, and above it, plus the inputs the export feeds it (negatives,
// signed zero, the toe knee, clipped highlights, inf, NaN).
#[test]
fn srgb_quantize_u8_matches_the_scalar_oetf_at_every_transition() {
    fn previous(value: f32) -> f32 {
        f32::from_bits(value.to_bits().saturating_sub(1))
    }
    fn next(value: f32) -> f32 {
        f32::from_bits(value.to_bits().saturating_add(1))
    }
    let scalar = |value: f32| (srgb_encode(value) * 255.0).round().clamp(0.0, 255.0) as u8;
    for value in [
        f32::NEG_INFINITY,
        -1.0,
        -0.0,
        0.0,
        0.003_130_8,
        0.5,
        1.0,
        2.0,
        f32::INFINITY,
        f32::NAN,
    ] {
        assert_eq!(srgb_quantize_u8(value), scalar(value), "on {value}");
    }
    for &threshold in &SRGB_U8_QUANTIZER.get().unwrap().thresholds {
        for value in [previous(threshold), threshold, next(threshold)] {
            assert_eq!(srgb_quantize_u8(value), scalar(value), "around {threshold}");
        }
    }
}

// The generic primaries->XYZ builder must reproduce the published sRGB
// matrix, and the derived working->sRGB must equal the locked constant. This
// ties every OutputProfile matrix to a known-good anchor (no hand-typing).
#[test]
fn output_profile_srgb_matches_published() {
    let srgb_rgb_to_xyz = rgb_to_xyz_d65_from_primaries(OutputProfile::Srgb.primaries_xy());
    let published_srgb_to_xyz = inv3(&XYZ_D65_TO_SRGB).unwrap();
    assert!(
        approx_eq_mat(&srgb_rgb_to_xyz, &published_srgb_to_xyz, 2e-3),
        "primaries builder drifted from published sRGB: {srgb_rgb_to_xyz:?} vs {published_srgb_to_xyz:?}"
    );
    let rec2020_to_xyz = inv3(&XYZ_D65_TO_LIN_REC2020).unwrap();
    let derived = mat3_mul_mat3(&inv3(&srgb_rgb_to_xyz).unwrap(), &rec2020_to_xyz);
    assert!(
        approx_eq_mat(&derived, &LIN_REC2020_TO_LIN_SRGB, 2e-3),
        "derived working->sRGB drifted from locked constant: {derived:?}"
    );
    // The sRGB profile returns the locked constant verbatim (byte-identical).
    assert_eq!(
        OutputProfile::Srgb.working_to_output(),
        LIN_REC2020_TO_LIN_SRGB
    );
    assert_eq!(OutputProfile::Srgb.srgb_to_output(), IDENTITY3);
}

/// The watermark leaves the linear buffer, blends encoded, and comes back.
/// A transfer pair that is not an exact inverse would tint every pixel the
/// mark touches — a shift no watermark test would attribute to colour.
#[test]
fn transfer_round_trips_for_every_profile() {
    for p in [
        OutputProfile::Srgb,
        OutputProfile::AdobeRgb,
        OutputProfile::DisplayP3,
        OutputProfile::Rec2020,
    ] {
        for step in 0..=100 {
            let linear = step as f32 / 100.0;
            let back = p.eotf(p.oetf(linear));
            assert!(
                (back - linear).abs() < 1e-4,
                "{p:?}: {linear} -> {back} through oetf/eotf"
            );
        }
    }
}
