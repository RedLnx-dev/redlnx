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

//! Seam v1 transfer curves: the golden table of the seam fit,
//! included as-is, plus piecewise-linear node evaluation.
//!
//! The class lives in the table. Never edit a curve by hand: regenerate the
//! golden through the fit.

// The golden stays unedited (no lint attrs); its tuple type trips
// `type_complexity`, allowed here at the include site.
#[allow(clippy::type_complexity)]
mod golden {
    include!("seam_v1_golden.inc.rs");
}
pub use golden::SEAM_V1;

/// One golden row evaluated at an input value `v` (`crs:` grammar).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveEval {
    /// Class code from the table: 0 = (a) translated, 1 = (b)
    /// declared-approximate, 2 = (c) passthrough + flag.
    pub class: u8,
    /// Primary output `w(v)`: linear interpolation on the fitted nodes;
    /// beyond the fitted domain the boundary-segment slope extrapolates
    /// (see [`CurveEval::out_of_domain`]).
    pub w: f32,
    /// The single admitted off-diagonal term: the RedLnx lever the secondary
    /// contribution targets (`""` = none).
    pub secondary_lever: &'static str,
    /// Secondary contribution at `v`, interpolated on the same nodes.
    pub secondary_w: f32,
    /// `v` fell outside the fitted node domain, so `w` is an extrapolation;
    /// the caller flags it in the [`super::SeamReport`].
    pub out_of_domain: bool,
}

/// Evaluate the golden curve of `lever` at `v`. `None` when the lever has no
/// row in the v1 table.
pub fn eval(lever: &str, v: f32) -> Option<CurveEval> {
    let (_, class, nodes_v, nodes_w, secondary_lever, secondary_w) =
        SEAM_V1.iter().find(|entry| entry.0 == lever)?;
    let (w, out_of_domain) = interp(nodes_v, nodes_w, v);
    let (sec, _) = interp(nodes_v, secondary_w, v);
    Some(CurveEval {
        class: *class,
        w,
        secondary_lever,
        secondary_w: sec,
        out_of_domain,
    })
}

/// Piecewise-linear interpolation over the (padded) node arrays. The fit
/// emitter pads short curves by repeating the last node, so the effective
/// node count is the strictly-increasing prefix. Outside the fitted domain
/// the boundary segment's slope extrapolates (monotone by construction of
/// the isotone-projected fit); the second return flags that case.
fn interp(nodes_v: &[f32; 5], nodes_w: &[f32; 5], v: f32) -> (f32, bool) {
    let mut n = 1;
    while n < 5 && nodes_v[n] > nodes_v[n - 1] {
        n += 1;
    }
    if n == 1 {
        return (nodes_w[0], v != nodes_v[0]);
    }
    let last = n - 1;
    let out_of_domain = v < nodes_v[0] || v > nodes_v[last];
    let seg = if v <= nodes_v[0] {
        0
    } else if v >= nodes_v[last] {
        last - 1
    } else {
        (0..last)
            .find(|&i| v >= nodes_v[i] && v <= nodes_v[i + 1])
            .unwrap_or(last - 1)
    };
    let t = (v - nodes_v[seg]) / (nodes_v[seg + 1] - nodes_v[seg]);
    (
        nodes_w[seg] + t * (nodes_w[seg + 1] - nodes_w[seg]),
        out_of_domain,
    )
}
