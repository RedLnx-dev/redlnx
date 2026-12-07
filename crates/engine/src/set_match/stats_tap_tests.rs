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

/// Deterministic pseudo-random synthetic scene: smooth EV gradient +
/// hash-noise texture + chroma cast, spanning shadows to highlights.
/// Plain LCG — reproducible across runs and platforms by construction.
fn synth_image(width: u32, height: u32) -> LinearImage {
    let mut state = 0x2545F4914F6CDD1Du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    let (w, h) = (width as usize, height as usize);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let g = 0.02 + 0.5 * (x as f32 / w as f32) * (y as f32 / h as f32);
            let noise = 0.85 + 0.3 * next();
            let base = g * noise;
            pixels.push([base * 1.06, base, base * 0.92]);
        }
    }
    LinearImage {
        width,
        height,
        pixels,
    }
}

/// Declared ε for full-res vs 384-px stats: EV quantiles and
/// the log-chroma vectorscope reading. Measured on fixtures from 801x601
/// to 6000x4000 → max |Δev_q| ≈ 0.006 stops, |Δlog| = 0 (uniform cast);
/// thresholds keep a ~5x margin while staying well below the solver's
/// convergence scale (0.015 EV RMSE).
const EPS_EV: f32 = 0.03;
const EPS_LOG: f32 = 0.01;

#[test]
fn full_res_and_384_stats_agree_within_declared_epsilon() {
    let image = synth_image(1997, 1333);
    let full = extract_setmatch_stats_full("fixture", &image, 0.35);
    let small = extract_setmatch_stats("fixture", &image, 0.35);
    for (probe, (f, s)) in full.ev_q.iter().zip(small.ev_q).enumerate() {
        assert!((f - s).abs() <= EPS_EV, "ev_q[{probe}] full {f} vs 384 {s}");
    }
    assert!((full.log_rg - small.log_rg).abs() <= EPS_LOG);
    assert!((full.log_bg - small.log_bg).abs() <= EPS_LOG);
}
