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

// The 26 golden vectors: (name, linear Rec.2020 RGB, [J, M, h]). Source: an
// f64 numpy oracle (~1e-15 round-trip), copied verbatim.
const GOLDEN: &[(&str, [f32; 3], [f32; 3])] = &[
    ("black", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    (
        "mid-grey 0.18",
        [0.18, 0.18, 0.18],
        [44.93860783, 0.0, 180.0],
    ),
    ("neutral 0.5", [0.5, 0.5, 0.5], [72.49245075, 0.0, 0.0]),
    ("display white", [1.0, 1.0, 1.0], [100.0, 0.0, 0.0]),
    ("HDR grey 4.0", [4.0, 4.0, 4.0], [188.38771828, 0.0, 0.0]),
    (
        "R prim sat",
        [1.0, 0.0, 0.0],
        [55.47859441, 116.80194297, 23.02496650],
    ),
    (
        "G prim sat",
        [0.0, 1.0, 0.0],
        [73.73559760, 103.86158689, 148.23885387],
    ),
    (
        "B prim sat",
        [0.0, 0.0, 1.0],
        [42.61880865, 55.82944153, 269.57597677],
    ),
    (
        "cyan",
        [0.0, 1.0, 1.0],
        [84.21286092, 62.21534353, 192.09974691],
    ),
    (
        "magenta",
        [1.0, 0.0, 1.0],
        [69.83495112, 96.90716740, 341.41554614],
    ),
    (
        "yellow",
        [1.0, 1.0, 0.0],
        [91.39830028, 70.02740154, 105.70081973],
    ),
    (
        "skin-ish",
        [0.45, 0.28, 0.20],
        [58.64140600, 18.91721332, 34.55674172],
    ),
    (
        "sky blue",
        [0.15, 0.30, 0.65],
        [58.11639379, 25.78476102, 240.68152491],
    ),
    (
        "foliage green",
        [0.12, 0.35, 0.10],
        [51.16072691, 36.03602265, 151.32237976],
    ),
    (
        "deep shadow grey",
        [0.01, 0.01, 0.01],
        [11.44825591, 0.0, 0.0],
    ),
    (
        "near-black tint",
        [0.02, 0.012, 0.008],
        [13.30537486, 5.73691010, 36.21504631],
    ),
    (
        "hi colored R",
        [4.0, 0.5, 0.5],
        [121.19572880, 145.50864882, 16.22646010],
    ),
    (
        "hi colored B",
        [0.5, 0.5, 4.0],
        [103.11513576, 75.93211194, 273.63111507],
    ),
    (
        "orange mid",
        [0.6, 0.3, 0.05],
        [61.01093755, 40.29000408, 58.28146489],
    ),
    (
        "purple",
        [0.35, 0.10, 0.50],
        [51.57060164, 40.31230861, 328.09099297],
    ),
    (
        "warm hi-key",
        [0.9, 0.8, 0.65],
        [90.45019018, 8.90988330, 60.38955465],
    ),
    (
        "teal mid",
        [0.10, 0.40, 0.38],
        [57.49106709, 30.74802366, 190.01208045],
    ),
    (
        "crimson",
        [0.55, 0.04, 0.10],
        [47.04455086, 73.06169748, 8.98582550],
    ),
    (
        "near-gamut R",
        [0.98, 0.01, 0.01],
        [55.73999536, 112.42270270, 21.26505260],
    ),
    (
        "low sat warm",
        [0.30, 0.26, 0.22],
        [53.91758422, 5.75828778, 49.05500529],
    ),
    (
        "bright yellow-grn",
        [0.80, 0.95, 0.10],
        [87.92982335, 53.25864036, 114.10809322],
    ),
];

// Smallest angular distance between two hue degrees, accounting for wrap.
fn hue_delta(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

// Forward == golden. J and M compared with a hybrid abs+rel f32 tolerance;
// hue only where M is meaningful (achromatic hue is sign-of-zero noise — the
// golden itself lists h=180 for mid-grey 0.18 vs h=0 for neutral 0.5, both M=0).
#[test]
fn forward_matches_golden() {
    let mut max_j = 0.0_f32;
    let mut max_m = 0.0_f32;
    let mut max_h = 0.0_f32;
    for (name, rgb, want) in GOLDEN {
        let got = linear_rec2020_to_jmh(rgb[0], rgb[1], rgb[2]);
        let ej = (got[0] - want[0]).abs();
        let em = (got[1] - want[1]).abs();
        max_j = max_j.max(ej);
        max_m = max_m.max(em);
        // Measured max f32 error vs the f64 golden: |ΔJ|≈1.5e-5, |ΔM|≈3.1e-5,
        // |Δh|≈1.2e-4°. Tolerances are ~30x over that — tight enough to catch a
        // mistyped constant (which shifts values by >>1e-3), loose enough for
        // cross-platform libm `powf`/`atan2` differences.
        assert!(
            ej <= 1e-3 + 1e-5 * want[0].abs(),
            "{name}: J {} vs {}",
            got[0],
            want[0]
        );
        assert!(
            em <= 1e-3 + 1e-5 * want[1].abs(),
            "{name}: M {} vs {}",
            got[1],
            want[1]
        );
        if want[1] > 1.0 {
            let eh = hue_delta(got[2], want[2]);
            max_h = max_h.max(eh);
            assert!(eh <= 1e-2, "{name}: h {} vs {} (Δ {eh})", got[2], want[2]);
        }
    }
    println!("forward vs golden: max|ΔJ|={max_j:.2e} max|ΔM|={max_m:.2e} max|Δh|deg={max_h:.2e}");
}
