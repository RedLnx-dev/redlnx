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
use redlnx_core::RawLinearFrame;

const BAYER_PATTERN: &str = "RGGB";
const WB: [f32; 4] = [2.1, 1.0, 1.5, f32::NAN];
const CAM_TO_XYZ: [[f32; 4]; 3] = [
    [1.0065111, 0.44159356, 0.01945548, 0.0],
    [0.34699893, 1.005157, -0.3350132, 0.0],
    [0.023373617, -0.14973979, 1.7745401, 0.0],
];

fn synth(w: usize, h: usize) -> Vec<f32> {
    let mut d = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let g = (x + y) as f32 / (w + h) as f32;
            let hf = ((x * 3 + y * 5) % 7) as f32 / 7.0;
            let mf = ((x / 16 + y / 16) % 4) as f32 / 4.0;
            let s = 0.10 + 0.55 * g + 0.22 * hf + 0.10 * mf;
            d[y * w + x] = s.clamp(0.03, 0.97);
        }
    }
    d
}

#[test]
fn dual_bayer_golden() {
    let (w, h) = (256usize, 256usize);
    let data = synth(w, h);
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        BAYER_PATTERN,
        data,
        CAM_TO_XYZ,
        WB,
        "Sony",
    );
    let cfa = frame.cfa().expect("synthetic CFA frame").clone();
    let out = demosaic(&frame, &cfa);
    assert_eq!(out.len(), w * h, "output pixel count");
    for px in &out {
        for v in px {
            assert!(
                v.is_finite() && *v >= 0.0 && *v < 3.0,
                "dual out of range: {v}"
            );
        }
    }

    let base = 128 * w + 128;
    let idxs = [base, base + 1, base + w, base + w + 1];
    for (k, &idx) in idxs.iter().enumerate() {
        let p = out[idx];
        eprintln!("DUAL block[{k}] = [{:.6}, {:.6}, {:.6}]", p[0], p[1], p[2]);
    }
    if GOLDEN_BLOCK[0][0] == 0.0 {
        return; // capture pass
    }
    for (k, &idx) in idxs.iter().enumerate() {
        let got = out[idx];
        for c in 0..3 {
            let d = (got[c] - GOLDEN_BLOCK[k][c]).abs();
            assert!(
                d <= 2.0e-4,
                "dual golden pixel {k} ch{c}: got {} expect {} (Δ{})",
                got[c],
                GOLDEN_BLOCK[k][c],
                d
            );
        }
    }
}

const GOLDEN_BLOCK: [[f32; 3]; 4] = [
    [0.445874, 0.527424, 0.466159],
    [0.455609, 0.532388, 0.476087],
    [0.406889, 0.384311, 0.417870],
    [0.481317, 0.479975, 0.471434],
];
