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

const XT_PATTERN: &str = "GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG";
const XT_WB: [f32; 4] = [1.6291391, 1.0, 2.566225, f32::NAN];
const XT_CAM_TO_XYZ: [[f32; 4]; 3] = [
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

fn assert_oracle_golden(passes: usize, golden_bits: [[u32; 3]; 4], ring_bits: [[u32; 3]; 4]) {
    let (w, h) = (528usize, 528usize);
    let data = synth(w, h);
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        XT_PATTERN,
        data.clone(),
        XT_CAM_TO_XYZ,
        XT_WB,
        "Fujifilm",
    );
    let cfa = frame.cfa().expect("synthetic CFA frame").clone();
    let out = if passes == 1 {
        demosaic_1pass(&frame, &cfa)
    } else {
        demosaic_3pass(&frame, &cfa)
    };
    assert_eq!(out.len(), w * h, "output pixel count");

    // Finite & in range; measured channel preserved exactly (non-WB kernel
    // copies the known sample straight through Markesteijn, no quantisation).
    let xtrans = build_xtrans_pattern(&cfa);
    let mut max_meas_dev = 0.0f32;
    for y in 20..(h - 20) {
        for x in 20..(w - 20) {
            let px = out[y * w + x];
            for v in &px {
                assert!(v.is_finite() && (0.0..=1.0).contains(v));
            }
            let f = fcol(y as i32, x as i32, &xtrans) as usize;
            max_meas_dev = max_meas_dev.max((px[f] - data[y * w + x]).abs());
        }
    }
    assert!(
        max_meas_dev <= 1.0e-5,
        "dt measured-channel not preserved: max dev {} ({} LSB)",
        max_meas_dev,
        max_meas_dev * 65535.0
    );

    // Value lock: interior 2x2 RGB block at (264,264).
    let base = 264 * w + 264;
    let idxs = [base, base + 1, base + w, base + w + 1];
    for (k, &idx) in idxs.iter().enumerate() {
        let got = out[idx];
        for c in 0..3 {
            let expected = f32::from_bits(golden_bits[k][c]);
            let d = (got[c] - expected).abs();
            assert!(
                d <= 1.0e-6,
                "dt {passes}-pass oracle pixel {k} ch{c}: got {} expect {} (Δ{})",
                got[c],
                expected,
                d
            );
        }
    }

    for (k, &(y, x)) in RING_SITES.iter().enumerate() {
        let got = out[y * w + x];
        for c in 0..3 {
            let expected = f32::from_bits(ring_bits[k][c]);
            let d = (got[c] - expected).abs();
            assert!(
                d <= 1.0e-6,
                "dt {passes}-pass ring pixel ({y},{x}) ch{c}: got {} expect {} (Δ{})",
                got[c],
                expected,
                d
            );
        }
    }
}

#[test]
fn xtrans_dt_1pass_oracle_golden() {
    assert_oracle_golden(1, GOLDEN_1PASS_BITS, RING_1PASS_BITS);
}

#[test]
fn xtrans_dt_3pass_oracle_golden() {
    assert_oracle_golden(3, GOLDEN_3PASS_BITS, RING_3PASS_BITS);
}

const GOLDEN_1PASS_BITS: [[u32; 3]; 4] = [
    [0x3ee8520e, 0x3f083a84, 0x3eef45ec],
    [0x3eb2166f, 0x3ed05bad, 0x3ec7c391],
    [0x3ec05193, 0x3ef08a7c, 0x3ed131e2],
    [0x3f0058a8, 0x3f108a7c, 0x3f0d8aaa],
];

const GOLDEN_3PASS_BITS: [[u32; 3]; 4] = [
    [0x3efb200e, 0x3f083a84, 0x3ee94c94],
    [0x3ec3deb8, 0x3ed05bad, 0x3eb36de9],
    [0x3ed553c9, 0x3ef08a7c, 0x3ec909b6],
    [0x3f05bacf, 0x3f108a7c, 0x3f0a006e],
];

// Ring sites, values from the darktable oracle: the argmax of the defect the
// border pass repairs, one per distance band from the edge. (511,79) sits at
// 16 — inside the 3-pass ring, outside the 1-pass one, so a wrong `pad_tile`
// shows on exactly one pass count.
const RING_SITES: [(usize, usize); 4] = [(127, 0), (384, 4), (192, 520), (511, 79)];

const RING_1PASS_BITS: [[u32; 3]; 4] = [
    [0x3e859b8d, 0x3ecbec7e, 0x3eb62609],
    [0x3ee7d517, 0x3e9aaaab, 0x3ecf15f3],
    [0x3f1f1dbf, 0x3ef11111, 0x3f12be2c],
    [0x3f14538d, 0x3f2bbdaf, 0x3f246a9c],
];

const RING_3PASS_BITS: [[u32; 3]; 4] = [
    [0x3e859b8d, 0x3ecbec7e, 0x3eb62609],
    [0x3ee7d517, 0x3e9aaaab, 0x3ecf15f3],
    [0x3f1f1dbf, 0x3ef11111, 0x3f12be2c],
    [0x3eeb87b8, 0x3f2bbdaf, 0x3f0889d5],
];
