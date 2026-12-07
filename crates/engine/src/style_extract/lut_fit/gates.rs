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
// Capture LUT gates: fitted-signature parity with the bake (G2) and a
// hue-selective edit that the distributional bake cannot express (G3).
// Both use deterministic synthetic pixel pairs and fixed output tolerances.

use redlnx_common::utils::smoothstep;
use redlnx_render::oklab::{linear_srgb_to_oklab, oklab_to_linear_srgb};
use redlnx_render::{LinearImage, Lut3D, bake_lut_from_chain};

use super::*;
use crate::style_extract::lut::{DEFAULT_LUT_SIZE, bake_look_lut};
use crate::style_extract::neutral::NeutralReference;
use crate::style_extract::signature::{signature_from_linear, synth_look_pixels};

// ---------------------------------------------------------------- helpers

/// Deterministic low-discrepancy corpus over the RGB cube: Halton
/// sequence, bases (2, 3, 5), 3D-equidistributed (an additive-recurrence
/// sequence with a poorly chosen constant collapses onto a lower-dimensional
/// sheet). `start` decorrelates train vs held-out sets.
fn halton_corpus(n: usize, start: u64) -> Vec<[f32; 3]> {
    fn halton(mut i: u64, base: u64) -> f32 {
        let mut f = 1.0f64;
        let mut r = 0.0f64;
        while i > 0 {
            f /= base as f64;
            r += f * (i % base) as f64;
            i /= base;
        }
        r as f32
    }
    (0..n as u64)
        .map(|i| {
            let j = start + i + 1; // Halton index 0 is the origin — skip
            [halton(j, 2), halton(j, 3), halton(j, 5)]
        })
        .collect()
}

fn pairs_from<F: Fn([f32; 3]) -> [f32; 3]>(corpus: &[[f32; 3]], map: F) -> Vec<PixelPair> {
    corpus.iter().map(|&x| (x, map(x))).collect()
}

/// The per-HUE edit the distributional bake CANNOT express: desaturate
/// greens (OkLab hue 110-150 deg, 25 deg smooth shoulders) to 30%
/// chroma, leave everything else untouched.
fn hue_selective_map(x: [f32; 3]) -> [f32; 3] {
    let lab = linear_srgb_to_oklab(x[0], x[1], x[2]);
    let hue = lab[2].atan2(lab[1]).to_degrees();
    let w = green_weight(hue);
    let keep = 1.0 - 0.7 * w;
    clamp01(oklab_to_linear_srgb(lab[0], lab[1] * keep, lab[2] * keep))
}

/// 1 inside the green band, smooth shoulders to 0 outside.
fn green_weight(hue_deg: f32) -> f32 {
    const LO: f32 = 110.0;
    const HI: f32 = 150.0;
    const SHOULDER: f32 = 25.0;
    let rise = smoothstep(0.0, 1.0, (hue_deg - (LO - SHOULDER)) / SHOULDER);
    let fall = 1.0 - smoothstep(0.0, 1.0, (hue_deg - HI) / SHOULDER);
    (rise * fall).clamp(0.0, 1.0)
}

/// Node-exact bake of an analytic map — the trilinear quantisation
/// floor any 33^3 LUT lives above.
fn floor_lut<F: Fn([f32; 3]) -> [f32; 3] + Sync>(map: F, size: usize) -> Lut3D {
    bake_lut_from_chain(
        |img: &mut LinearImage| {
            for px in &mut img.pixels {
                *px = map(*px);
            }
        },
        size,
    )
}

// ------------------------------------------------------------------ gates

// G2, parity with the bake: on the synth_look_pixels family the
// fitted LUT reproduces the target signature at least as well as
// bake_look_lut, under the bake's own gate-2a/2b tolerances
// (lut.rs: tonal anchors 0.04 OkLab L, cast_b 0.03; saturation
// ordering directional).
#[test]
fn g2_fitted_matches_signature_within_bake_tolerances() {
    let neutral = NeutralReference::default();
    let target = signature_from_linear(&synth_look_pixels(4000, 0.14, 0.05, 1.4));

    // True per-pixel pairs: synth_look_pixels is index-aligned by
    // construction (same base ramp), so neutral[i] -> look[i] is a real
    // correspondence. Chroma-diverse inputs (gain 0.5..2.4) cover the
    // probe's rings; each target applies the SAME edit (lift 0.14,
    // warm 0.05, sat x1.4 of its input's chroma).
    let mut pairs: Vec<PixelPair> = Vec::new();
    for gain in [0.5f32, 1.0, 1.6, 2.4] {
        let inputs = synth_look_pixels(60_000, 0.0, 0.0, gain);
        let looks = synth_look_pixels(60_000, 0.14, 0.05, gain * 1.4);
        pairs.extend(inputs.into_iter().zip(looks));
    }
    let fitted = fit_lut(&pairs, DEFAULT_LUT_SIZE, &FitOptions::default());

    let out = signature_from_linear(&apply_lut(&fitted, &neutral.probe()));
    eprintln!(
        "G2 parity: black {:.3}/{:.3} mid {:.3}/{:.3} white {:.3}/{:.3} cast_b {:+.3}/{:+.3} (fitted/target)",
        out.black,
        target.black,
        out.mid,
        target.mid,
        out.white,
        target.white,
        out.cast_b,
        target.cast_b,
    );

    assert!(
        (out.black - target.black).abs() < 0.04,
        "black {:.3} vs {:.3}",
        out.black,
        target.black
    );
    assert!(
        (out.mid - target.mid).abs() < 0.04,
        "mid {:.3} vs {:.3}",
        out.mid,
        target.mid
    );
    assert!(
        (out.white - target.white).abs() < 0.04,
        "white {:.3} vs {:.3}",
        out.white,
        target.white
    );
    assert!(
        (out.cast_b - target.cast_b).abs() < 0.03,
        "cast_b {:+.3} vs {:+.3}",
        out.cast_b,
        target.cast_b
    );

    // Gate 2b shape: saturation ordering is preserved directionally.
    let fit_for = |sat: f32| {
        let mut pairs: Vec<PixelPair> = Vec::new();
        for gain in [0.5f32, 1.0, 1.6, 2.4] {
            let inputs = synth_look_pixels(30_000, 0.0, 0.0, gain);
            let looks = synth_look_pixels(30_000, 0.0, 0.0, gain * sat);
            pairs.extend(inputs.into_iter().zip(looks));
        }
        fit_lut(&pairs, DEFAULT_LUT_SIZE, &FitOptions::default())
    };
    let probe = neutral.probe();
    let low = signature_from_linear(&apply_lut(&fit_for(0.6), &probe));
    let high = signature_from_linear(&apply_lut(&fit_for(1.8), &probe));
    assert!(
        high.mean_chroma > low.mean_chroma,
        "saturation ordering lost: low {:.3} high {:.3}",
        low.mean_chroma,
        high.mean_chroma
    );
}

// G3, hue selectivity: a greens-only desaturation is invisible to the
// per-luma-band bake but captured by the fit. Measured on the green-hue
// subset where the edit acts.
//
// Declared gates: fitted p95 < 0.01 ΔE OkLab on greens (below visibility;
// measured 0.0071, the node-exact floor is printed for scale) and fitted
// p95 < baked p50 (the bake's median error exceeds the fit's p95; measured
// ~16:1).
#[test]
fn g3_fitted_captures_hue_selective_edit_bake_cannot() {
    let corpus = halton_corpus(1_200_000, 0);
    let pairs = pairs_from(&corpus, hue_selective_map);
    let fitted = fit_lut(&pairs, DEFAULT_LUT_SIZE, &FitOptions::default());

    // The bake path, as build_prior_with_pairs bakes a group: signature of
    // the edited pixels -> distributional transfer from the canonical
    // neutral -> baked LUT.
    let edited: Vec<[f32; 3]> = corpus.iter().map(|&x| hue_selective_map(x)).collect();
    let baked = bake_look_lut(
        &NeutralReference::default(),
        &signature_from_linear(&edited),
        DEFAULT_LUT_SIZE,
    );

    // Evaluate on held-out GREEN pixels (the hue band the edit targets).
    let greens: Vec<[f32; 3]> = halton_corpus(60_000, 10_000_000)
        .into_iter()
        .filter(|&p| {
            let lab = linear_srgb_to_oklab(p[0], p[1], p[2]);
            let chroma = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
            chroma > 0.04 && green_weight(lab[2].atan2(lab[1]).to_degrees()) > 0.99
        })
        .collect();
    assert!(greens.len() > 500, "eval subset too thin: {}", greens.len());
    let want: Vec<[f32; 3]> = greens.iter().map(|&x| hue_selective_map(x)).collect();

    let (fit_p50, fit_p95) = delta_e_percentiles(&apply_lut(&fitted, &greens), &want);
    let (bake_p50, bake_p95) = delta_e_percentiles(&apply_lut(&baked, &greens), &want);
    let floor = floor_lut(hue_selective_map, DEFAULT_LUT_SIZE);
    let (floor_p50, floor_p95) = delta_e_percentiles(&apply_lut(&floor, &greens), &want);

    eprintln!(
        "G3 hue-selective (greens, n={}): fitted ΔE p50 {fit_p50:.4} p95 {fit_p95:.4} | baked ΔE p50 {bake_p50:.4} p95 {bake_p95:.4} | floor ΔE p50 {floor_p50:.4} p95 {floor_p95:.4}",
        greens.len()
    );

    assert!(fit_p95 < 0.01, "fitted p95 {fit_p95:.4} over 0.01");
    assert!(
        fit_p95 < bake_p50,
        "no strict dominance: fitted p95 {fit_p95:.4} vs baked p50 {bake_p50:.4}"
    );
}
