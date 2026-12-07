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
fn rcd_bayer_golden() {
    let (w, h) = (256usize, 256usize);
    let data = synth(w, h);
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        BAYER_PATTERN,
        data.clone(),
        CAM_TO_XYZ,
        WB,
        "Sony",
    );
    let cfa = frame.cfa().expect("synthetic CFA frame").clone();
    let out = demosaic(&frame, &cfa);
    assert_eq!(out.len(), w * h, "output pixel count");

    // Measured channel preserved exactly (step 0 copies the sample straight
    // through; PPG border likewise passes the measured channel unchanged).
    let mut max_meas_dev = 0.0f32;
    for y in 12..(h - 12) {
        for x in 12..(w - 12) {
            let px = out[y * w + x];
            for v in &px {
                assert!(
                    v.is_finite() && *v >= 0.0 && *v < 3.0,
                    "RCD out of range: {v}"
                );
            }
            let f = fc(&cfa, y as i32, x as i32) as usize;
            max_meas_dev = max_meas_dev.max((px[f] - data[y * w + x]).abs());
        }
    }
    assert!(
        max_meas_dev <= 1.0e-6,
        "RCD measured-channel not preserved: max dev {} ({} LSB)",
        max_meas_dev,
        max_meas_dev * 65535.0
    );

    // Value lock: interior 2x2 RGB block at (128,128) — inside the RCD region.
    let base = 128 * w + 128;
    let idxs = [base, base + 1, base + w, base + w + 1];
    for (k, &idx) in idxs.iter().enumerate() {
        let p = out[idx];
        eprintln!("RCD block[{k}] = [{:.6}, {:.6}, {:.6}]", p[0], p[1], p[2]);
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
                "RCD golden pixel {k} ch{c}: got {} expect {} (Δ{})",
                got[c],
                GOLDEN_BLOCK[k][c],
                d
            );
        }
    }
}

fn synth_danger(w: usize, h: usize) -> Vec<f32> {
    let mut d = synth(w, h);
    for (i, v) in d.iter_mut().enumerate() {
        match i % 17 {
            0 => *v = 0.0,
            1 => *v = 1.0,
            2 => *v = f32::EPSILON,
            _ => {}
        }
    }
    d
}

#[test]
fn rcd_oracle_border_is_bit_exact() {
    let (w, h) = (256usize, 256usize);
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        BAYER_PATTERN,
        synth(w, h),
        CAM_TO_XYZ,
        WB,
        "Sony",
    );
    let cfa = frame.cfa().unwrap().clone();
    let out = demosaic(&frame, &cfa);
    for &(y, x, expected) in ORACLE_BORDER_BITS {
        assert_eq!(out[y * w + x].map(f32::to_bits), expected, "({x},{y})");
    }
}

/// Tile-seam lock. The RCD valid interiors abut every TILEVALID pixels; a
/// tile overlap one short of the halo its write region reads consumes
/// per-tile scratch zeros only in a band around those joins, so an interior
/// sample cannot catch that defect.
#[test]
fn rcd_tile_seam_matches_oracle() {
    let (w, h) = (256usize, 256usize);
    let frame = RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        BAYER_PATTERN,
        synth_danger(w, h),
        CAM_TO_XYZ,
        WB,
        "Sony",
    );
    let cfa = frame.cfa().unwrap().clone();
    let out = demosaic(&frame, &cfa);
    for &(y, x, expected) in SEAM_SITES {
        let got = out[y * w + x];
        for c in 0..3 {
            let d = (got[c] - expected[c]).abs();
            assert!(
                d <= 2.0e-4,
                "RCD seam pixel ({x},{y}) ch{c}: got {} expect {} (Δ{})",
                got[c],
                expected[c],
                d
            );
        }
    }
}

/// Captured from darktable's RCD (release-5.6.0), which the RCD interior matches bit-for-bit. Sites sit on
/// the tile joins at 102 and 194; a BORDER one short moves them 1.1e-3..3.5e-3.
const SEAM_SITES: &[(usize, usize, [f32; 3])] = &[
    (196, 109, [0.320364, 0.634780, 0.279807]),
    (102, 135, [0.278596, 0.561733, 0.239576]),
    (44, 197, [0.319006, 0.597458, 0.294069]),
    (135, 102, [0.193828, 0.436018, 0.203734]),
];

const GOLDEN_BLOCK: [[f32; 3]; 4] = [
    [0.437857, 0.527028, 0.463235],
    [0.451021, 0.533217, 0.474817],
    [0.401491, 0.376074, 0.411495],
    [0.482416, 0.480925, 0.471434],
];

const ORACLE_BORDER_BITS: &[(usize, usize, [u32; 3])] = &[
    (7, 10, [0x3e40_f622, 0x3e39_773a, 0x3e91_4e16]),
    (10, 7, [0x3e84_f620, 0x3e19_486a, 0x3e4a_1b6e]),
    (248, 10, [0x3f0b_e31c, 0x3f0b_e31c, 0x3f0b_e31d]),
    (10, 248, [0x3f0b_e31c, 0x3f0b_e31c, 0x3f0b_e31d]),
    (7, 248, [0x3f04_e3ee, 0x3f03_0435, 0x3f1d_4d71]),
    (248, 7, [0x3f17_2177, 0x3ef5_f102, 0x3f07_2d43]),
];
