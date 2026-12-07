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

//! WB solve in log2-chroma space (luma-orthogonal by G-normalisation),
//! mapped to (Δmired, Δtint) sliders through the numeric 2×2 Jacobian of the
//! REAL CAT16 adaptation (`crate::color` primitives, the same math as
//! `operators/basic/white_balance.rs`) — oracle `solver.py::solve_wb` +
//! `engine_model.py::wb_jacobian`.

use redlnx_render::color::{cat16_adapt_rgb, illuminant_white_xyz, mat3_mul_vec3};

use super::{CAP_MIRED, CAP_TINT, SetPhotoStats};

/// Declared oracle convention: the Jacobian is evaluated about a 5500K
/// as-shot anchor. The delta stays RELATIVE — `SetMatchDelta::apply_to`
/// re-anchors it on the frame's real as-shot kelvin.
const WB_ANCHOR_K: f32 = 5500.0;
const JAC_EPS: f64 = 1.0;

/// (log2 R/G, log2 B/G) shift the WB correction imprints on a neutral when
/// the Temperature slider sits `mired` off the as-shot anchor (`-tint` sign
/// as in the operator's slider→as-shot orientation).
fn log_chroma_response(mired: f64, tint: f64) -> [f64; 2] {
    let slider_k = 1e6 / (1e6 / WB_ANCHOR_K as f64 + mired);
    let slider_white = illuminant_white_xyz(slider_k as f32, -(tint as f32));
    let as_shot_white = illuminant_white_xyz(WB_ANCHOR_K, 0.0);
    let m = cat16_adapt_rgb(slider_white, as_shot_white);
    let n = mat3_mul_vec3(&m, [1.0, 1.0, 1.0]);
    [
        (n[0] as f64 / n[1] as f64).log2(),
        (n[2] as f64 / n[1] as f64).log2(),
    ]
}

fn wb_jacobian() -> [[f64; 2]; 2] {
    let mp = log_chroma_response(JAC_EPS, 0.0);
    let mm = log_chroma_response(-JAC_EPS, 0.0);
    let tp = log_chroma_response(0.0, JAC_EPS);
    let tm = log_chroma_response(0.0, -JAC_EPS);
    [
        [
            (mp[0] - mm[0]) / (2.0 * JAC_EPS),
            (tp[0] - tm[0]) / (2.0 * JAC_EPS),
        ],
        [
            (mp[1] - mm[1]) / (2.0 * JAC_EPS),
            (tp[1] - tm[1]) / (2.0 * JAC_EPS),
        ],
    ]
}

/// Single-shot linear WB solve (the oracle's declared spec: cast collapse
/// 84.7%; a fixed-point second iteration would deviate from the golden and
/// belongs to a re-spec'd oracle first). Returns (mired, tint, clamped).
pub(super) fn solve_wb(photo: &SetPhotoStats, anchor: &SetPhotoStats) -> (f32, f32, bool) {
    let t = [
        (anchor.log_rg - photo.log_rg) as f64,
        (anchor.log_bg - photo.log_bg) as f64,
    ];
    let j = wb_jacobian();
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    if det.abs() < 1e-18 {
        return (0.0, 0.0, false);
    }
    let sol = [
        (j[1][1] * t[0] - j[0][1] * t[1]) / det,
        (j[0][0] * t[1] - j[1][0] * t[0]) / det,
    ];
    let mired = sol[0].clamp(-(CAP_MIRED as f64), CAP_MIRED as f64) as f32;
    let tint = sol[1].clamp(-(CAP_TINT as f64), CAP_TINT as f64) as f32;
    let clamped = sol[0].abs() > CAP_MIRED as f64 || sol[1].abs() > CAP_TINT as f64;
    (mired, tint, clamped)
}
