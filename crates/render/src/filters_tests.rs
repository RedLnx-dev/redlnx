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

// ---- EIGF (darktable eigf.h port) ----

/// Golden case from an independent Python oracle: a 32×32
/// ramp [0.05,0.55] + a dark blob (0.03), σ=12, feathering=1.0.
/// `eigf_filter_self` must match the oracle's box-aligned port within tolerance,
/// locking the var/(avg·pixel) normalisation and upsample-avg/var structure.
fn eigf_golden_input() -> Vec<f32> {
    let (w, h) = (32usize, 32usize);
    let mut img = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut v = 0.05 + 0.50 * (x + y) as f32 / (w + h - 2) as f32;
            let dx = x as isize - (w / 3) as isize;
            let dy = y as isize - (h / 2) as isize;
            if dx * dx + dy * dy <= 16 {
                v = 0.03;
            }
            img[y * w + x] = v;
        }
    }
    img
}

#[test]
fn eigf_matches_darktable_oracle_golden() {
    const TOL: f32 = 2e-3; // declared oracle-fidelity tolerance (f32 box-order)
    let img = eigf_golden_input();
    let out = eigf_filter_self(&img, 32, 32, 12.0, 1.0);
    // [idx] = oracle value (eigf_oracle.py GOLDEN print)
    let want = [
        (0usize, 0.11780f32),
        (33, 0.13035),
        (100, 0.15721),
        (257, 0.16827),
        (400, 0.27321),
        (512, 0.21493),
        (700, 0.38698),
        (900, 0.29252),
        (1023, 0.42784),
    ];
    let mut worst = 0.0f32;
    for (i, w) in want {
        let d = (out[i] - w).abs();
        worst = worst.max(d);
        assert!(
            d <= TOL,
            "eigf golden[{i}]: got {} want {w} (Δ {d:.2e} > {TOL:.0e})",
            out[i]
        );
    }
    println!("eigf vs darktable oracle: worst |Δ| = {worst:.3e}");
}

// Deterministic LCG fill in [0,1) — no rand dep, reproducible test input.
fn lcg_fill(n: usize, mut seed: u64) -> Vec<f32> {
    let mut v = vec![0.0f32; n];
    for x in v.iter_mut() {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *x = ((seed >> 40) as f32) / (1u64 << 24) as f32;
    }
    v
}

// ---- box_blur_3pass equivalence ----
//
// Reference: the H,V,H,V,H,V order with a per-row parallel vertical pass
// (`box_blur_v_ref`), reusing the module's `box_blur_h`. `box_blur_3pass` runs
// H,H,H | transpose | V,V,V | transpose; box filters commute, so the two agree
// to f32 round-off (measured ~6e-8, 1 ULP). A transpose/index bug diverges far
// beyond the epsilon.
fn box_blur_v_ref(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if w == 0 || h == 0 {
        return src.to_vec();
    }
    let win = (2 * r + 1) as f64;
    let hm1 = h as isize - 1;
    let mut out = vec![0.0f32; w * h];
    let mut acc = vec![0.0f64; w];
    for k in -(r as isize)..=(r as isize) {
        let yi = k.clamp(0, hm1) as usize;
        acc.par_iter_mut()
            .zip(src[yi * w..yi * w + w].par_iter())
            .for_each(|(a, &s)| *a += s as f64);
    }
    out[0..w]
        .par_iter_mut()
        .zip(acc.par_iter())
        .for_each(|(o, &a)| *o = (a / win) as f32);
    for y in 1..h {
        let leave = ((y as isize - 1) - r as isize).clamp(0, hm1) as usize;
        let enter = (y as isize + r as isize).clamp(0, hm1) as usize;
        let lrow = &src[leave * w..leave * w + w];
        let erow = &src[enter * w..enter * w + w];
        let orow = &mut out[y * w..y * w + w];
        acc.par_iter_mut()
            .zip(erow.par_iter())
            .zip(lrow.par_iter())
            .zip(orow.par_iter_mut())
            .for_each(|(((a, &e), &l), o)| {
                *a += e as f64 - l as f64;
                *o = (*a / win) as f32;
            });
    }
    out
}

fn box_blur_3pass_ref(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let radii = compute_box_radii_for_sigma(sigma, 3);
    let mut current = src.to_vec();
    for &r in &radii {
        if r == 0 {
            continue;
        }
        current = box_blur_h(&current, w, h, r);
        current = box_blur_v_ref(&current, w, h, r);
    }
    current
}

fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max)
}

#[test]
fn box_blur_matches_reference_random() {
    // Square / non-square / non-tile-aligned dims and sigmas from the small-σ
    // guided-filter path to the big-σ clarity/dehaze path. EPS is ~100× the
    // observed round-off.
    const EPS: f32 = 1e-4;
    let cases = [(64usize, 64usize), (257, 129), (200, 8), (8, 200), (37, 53)];
    for (w, h) in cases {
        let src = lcg_fill(w * h, 0x51A7E + (w * 131 + h) as u64);
        for sigma in [2.0f32, 3.0, 8.0, 40.0, 80.0] {
            let got = box_blur_3pass(&src, w, h, sigma);
            let want = box_blur_3pass_ref(&src, w, h, sigma);
            let d = max_abs_diff(&got, &want);
            assert!(
                d < EPS,
                "box_blur_3pass diverged from reference: {w}x{h} σ={sigma} maxdiff={d:e}"
            );
        }
    }
}
