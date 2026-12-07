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

// Published profile constants authored at full literature precision.
#![allow(clippy::excessive_precision)]

use super::*;

fn approx(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() < eps
}

// Writer -> reader round-trip: the colorants we wrote are the ones read back,
// and adapting them back to D65 reproduces the profile's published matrix.
#[test]
fn generated_profile_roundtrips_colorants() {
    for p in [
        OutputProfile::AdobeRgb,
        OutputProfile::DisplayP3,
        OutputProfile::Rec2020,
    ] {
        let bytes = build_matrix_profile(p);
        let parsed = parse_matrix_profile(&bytes).expect("generated profile parses");
        // Adapt D50 colorants back to D65 and compare to the source matrix.
        let m_d65 = mat3_mul_mat3(&BRADFORD_D50_TO_D65, &parsed.rgb_to_xyz_d50);
        let want = p.rgb_to_xyz();
        for i in 0..3 {
            for j in 0..3 {
                assert!(
                    approx(m_d65[i][j], want[i][j], 1e-3),
                    "{p:?} colorant[{i}][{j}] {} vs {}",
                    m_d65[i][j],
                    want[i][j]
                );
            }
        }
    }
}

/// The shipped sRGB asset must interpret as the sRGB curve, not as an
/// assumed gamma: white stays white, mid-grey lands on the sRGB EOTF.
#[test]
fn input_reader_uses_the_profiles_own_srgb_curve() {
    let profile = parse_input_profile(SRGB_ICC).expect("sRGB asset is an input profile");
    let white = profile.decode_to_linear_srgb([1.0, 1.0, 1.0]);
    for c in white {
        assert!(approx(c, 1.0, 3e-3), "white drifted: {white:?}");
    }
    let grey = profile.decode_to_linear_srgb([0.5, 0.5, 0.5]);
    let want = crate::color::srgb_decode(0.5);
    for c in grey {
        assert!(
            approx(c, want, 1e-3),
            "mid-grey {} vs sRGB EOTF {want} (curve type {:?})",
            c,
            profile.red
        );
    }
}

/// A natively D50 profile (ProPhoto's published primaries) is not adapted a
/// second time: its white must land on sRGB white.
#[test]
fn input_reader_accepts_a_d50_matrix_profile() {
    // Lindbloom / ROMM RGB published D50 colorants.
    let prophoto_d50 = [
        [0.7976749, 0.1351917, 0.0313534],
        [0.2880402, 0.7118741, 0.0000857],
        [0.0000000, 0.0000000, 0.8252100],
    ];
    let bytes = d50_test_profile(prophoto_d50, 2.2, "ProPhoto fixture");
    let profile = parse_input_profile(&bytes).expect("D50 profile parses");
    // White (all device channels 1) is D50 in PCS: adapting D50 -> D65 and
    // then to sRGB must give ~neutral white.
    let white = profile.decode_to_linear_srgb([1.0, 1.0, 1.0]);
    for c in white {
        assert!(approx(c, 1.0, 5e-3), "white drifted: {white:?}");
    }
}

/// Bytes that claim to be a profile but are not are malformed, never a
/// silent "assume sRGB" success.
#[test]
fn input_reader_reports_broken_bytes_as_malformed() {
    for broken in [
        &b"not a profile"[..],
        &[0u8; 200][..],
        &{
            let mut header = vec![0u8; 132];
            header[36..40].copy_from_slice(b"acsp");
            header[16..20].copy_from_slice(b"RGB ");
            header[20..24].copy_from_slice(b"XYZ ");
            put_u32(&mut header, 0, 9999);
            header
        }[..],
    ] {
        let error = parse_input_profile(broken).expect_err("must not parse");
        assert!(
            matches!(error, IccInputError::Malformed(_)),
            "expected Malformed, got {error:?}"
        );
    }
}
