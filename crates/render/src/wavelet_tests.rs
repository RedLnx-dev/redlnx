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

/// Golden against an independent pure-Python B3-spline à-trous oracle. Fixture: 8x6 deterministic input, 4 octaves, no edge weight,
/// probed at fixed indices. Tol 2e-5 covers f32 vs f64.
// Literals are the oracle's 8-decimal print, kept verbatim for traceability.
#[allow(clippy::excessive_precision)]
#[test]
fn golden_matches_reference_oracle() {
    let (w, h) = (8, 6);
    // Input formula is byte-for-byte the oracle's `_fixture_input`.
    let plane: Vec<f32> = (0..w * h)
        .map(|i| ((i * 37 % 101) as f32) / 101.0 + 0.1 * ((i % 7) as f32))
        .collect();
    let pyr = decompose(&plane, w, h, 4, None);
    let probes = [0usize, 7, 8, 19, 23, 31, 40, 47];
    // Values printed by `python atrous_reference.py` (see the oracle README).
    let expected_details: [[f32; 8]; 4] = [
        [
            -0.40122989,
            -0.06046179,
            0.35054920,
            0.53085937,
            0.00964186,
            -0.06223314,
            0.17921179,
            -0.12611386,
        ],
        [
            -0.21770414,
            -0.07777912,
            -0.03110426,
            0.14716322,
            -0.10519950,
            -0.02151825,
            0.09075062,
            0.05856260,
        ],
        [
            -0.09868870,
            -0.02780018,
            -0.03315303,
            0.02753727,
            -0.02381399,
            -0.01190423,
            0.07698335,
            0.01884280,
        ],
        [
            -0.02661964,
            -0.01245210,
            -0.00765180,
            0.00000717,
            -0.00652180,
            -0.00337036,
            0.03512419,
            0.00394756,
        ],
    ];
    let expected_residual: [f32; 8] = [
        0.74424237, 0.74284962, 0.75205297, 0.75482900, 0.75163600, 0.75546162, 0.77139540,
        0.76258269,
    ];
    const TOL: f32 = 2e-5;
    for (s, exp) in expected_details.iter().enumerate() {
        for (p, &idx) in probes.iter().enumerate() {
            let got = pyr.details[s][idx];
            assert!(
                (got - exp[p]).abs() < TOL,
                "detail[{s}] @ {idx}: rust {got} vs oracle {} (Δ {})",
                exp[p],
                (got - exp[p]).abs()
            );
        }
    }
    for (p, &idx) in probes.iter().enumerate() {
        let got = pyr.residual[idx];
        assert!(
            (got - expected_residual[p]).abs() < TOL,
            "residual @ {idx}: rust {got} vs oracle {} (Δ {})",
            expected_residual[p],
            (got - expected_residual[p]).abs()
        );
    }
}
