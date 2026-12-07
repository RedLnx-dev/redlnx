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
// The target-aware Output Transform, locked per limit profile.
//
// Selecting opRGB / Display P3 / Rec.2020 must change the gamut the
// transform closes on, not merely the container, and sRGB must come out of the
// parameterised path bit for bit as from the single-profile one.
//
// The absolute reference is `output_gamut_golden`, f64 values from the CTL
// oracle: two RedLnx implementations agreeing would not prove either right.

use super::output_gamut_golden::CASES;
use super::*;
use crate::color::mat3_mul_vec3;

const PROFILES: [OutputProfile; 4] = [
    OutputProfile::Srgb,
    OutputProfile::AdobeRgb,
    OutputProfile::DisplayP3,
    OutputProfile::Rec2020,
];

/// D65 chromaticity of the working and of every output white.
const WHITE_XY: [f32; 2] = [0.312_72, 0.329_03];

fn distance_from_white(profile: OutputProfile, rgb: [f32; 3]) -> f32 {
    let xyz = mat3_mul_vec3(&profile.rgb_to_xyz(), rgb);
    let sum = xyz[0] + xyz[1] + xyz[2];
    if sum.abs() < 1e-9 {
        return 0.0;
    }
    let xy = [xyz[0] / sum, xyz[1] / sum];
    ((xy[0] - WHITE_XY[0]).powi(2) + (xy[1] - WHITE_XY[1]).powi(2)).sqrt()
}

/// Absolute lock against the CTL oracle, per profile. The measured f32-vs-f64
/// spread is 5.7e-7 (Rec.2020) to 9.8e-7 (opRGB) across the 78 cases; the
/// bound sits ~200x above that so cross-platform libm cannot trip it, and four
/// orders below the 1e-2 a swapped table or matrix row produces.
#[test]
fn output_transform_matches_the_ctl_oracle_for_every_profile() {
    const TOLERANCE: f32 = 2e-4;
    for (slot, profile) in PROFILES.iter().enumerate() {
        let mut worst = 0.0_f32;
        let mut worst_label = "";
        for case in &CASES {
            let got = output_transform_fwd_for_profile(
                case.input[0],
                case.input[1],
                case.input[2],
                *profile,
            );
            let want = case.output[slot];
            for c in 0..3 {
                let delta = (got[c] - want[c]).abs();
                if delta > worst {
                    worst = delta;
                    worst_label = case.label;
                }
                assert!(
                    delta <= TOLERANCE,
                    "{} {} ch{c}: got {} want {} (Δ {delta:.2e})",
                    profile.token(),
                    case.label,
                    got[c],
                    want[c]
                );
            }
        }
        println!(
            "[odt-golden] {}: {} cases, worst |Δ| = {worst:.3e} ({worst_label})",
            profile.token(),
            CASES.len()
        );
    }
}

/// A colour inside Rec.2020 but outside sRGB keeps more chroma when the
/// transform closes on a wider gamut. Both results are clamped to their own cube
/// first, as the encoders do: an un-clamped negative channel would make the sRGB
/// run read more saturated than it can ever be shown.
#[test]
fn colours_outside_srgb_keep_more_chroma_on_a_wider_target() {
    let wide: Vec<_> = CASES
        .iter()
        .filter(|case| case.label.starts_with("wide-"))
        .collect();
    assert!(
        wide.len() >= 6,
        "need at least six wide probes, got {}",
        wide.len()
    );

    for case in wide {
        let mut distances = [0.0_f32; 4];
        for (slot, profile) in PROFILES.iter().enumerate() {
            let out = output_transform_fwd_for_profile(
                case.input[0],
                case.input[1],
                case.input[2],
                *profile,
            );
            let clamped = [
                out[0].clamp(0.0, 1.0),
                out[1].clamp(0.0, 1.0),
                out[2].clamp(0.0, 1.0),
            ];
            distances[slot] = distance_from_white(*profile, clamped);
        }
        println!(
            "[odt-wide] {}: srgb {:.4} adobe {:.4} p3 {:.4} rec2020 {:.4}",
            case.label, distances[0], distances[1], distances[2], distances[3]
        );
        assert!(
            distances[3] > distances[0] * 1.02,
            "{}: Rec.2020 kept no more chroma than sRGB ({:.5} vs {:.5})",
            case.label,
            distances[3],
            distances[0]
        );
        assert!(
            distances[2] > distances[0],
            "{}: Display P3 kept no more chroma than sRGB ({:.5} vs {:.5})",
            case.label,
            distances[2],
            distances[0]
        );
    }
}
