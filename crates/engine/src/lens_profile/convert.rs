// File - convert.rs - lensfun DB coefficients -> engine half-diagonal applicative.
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
// A lensfun calibration stores distortion/TCA in the hugin half-height
// normalisation (distortion also carries the PanoTools d = 1−Σ shrink),
// evaluated by lensfun in "System 1" (radius in units of the real focal
// length). The render engine normalises the radius to the half-diagonal
// (r = 1 at the image corner). The engine coefficients are derived with the
// same two lensfun coordinate steps the Python oracle uses:
//
//   1. rescale : DB hugin half-height (+ d-shrink) -> System 1 (focal). lensfun
//                mod-coord.cpp rescale_polynomial_coefficients (distortion);
//                mod-subpix.cpp EnableTCACorrection (TCA: c·=hs, b·=hs²).
//   2. ×gⁿ     : System 1 (focal) -> engine half-diagonal. g = half_diag_mm /
//                real_focal (lensfun modifier.cpp NormScale corner value).
//
// On the same sensor real_focal and crop cancel (hs·g == hypot(aspect,1)), so
// the net is `raw · hypot(aspect,1)ⁿ / d-power`; both steps stay explicit so
// the rescale matches lensfun and the golden exercises each. The aspect is the
// calibration aspect (DB <aspect-ratio>, default 3:2): the half-diagonal is
// aspect-invariant given crop. Validated DB->engine <1e-5 against the oracle
// golden.
//
// On the same sensor PA vignetting is not rescaled: lensfun already
// normalises it to the image corner, as the engine does.
//
// Math runs in f64 (as lensfun/oracle); the final cast to f32 stays within
// the 1e-5 tolerance.

use redlnx_render::operators::geometry::lens::{LateralCa, RadialDistortion, VignettingPa};

use super::db::{DistKind, DistortionCal, TcaCal, TcaKind, VignettingCal};

/// Full-frame sensor diagonal in mm (lensfun's `hypot(36, 24)` reference).
const FF_DIAG_MM: f64 = 43.266_615_305_567_87; // (36² + 24²).sqrt()

/// hugin_scaling `hs` = real_focal / (half-HEIGHT in mm). Lifts hugin
/// half-height coeffs into System-1 (focal) normalisation, power by power.
fn hugin_scaling(real_focal: f64, crop: f64, aspect: f64) -> f64 {
    let half_height_mm = FF_DIAG_MM / crop / aspect.hypot(1.0) / 2.0;
    real_focal / half_height_mm
}

/// `g`: a System-1 (focal-normalised) radius equals `g · r_diag`, with r_diag
/// the engine half-diagonal radius. So a focal coefficient on rⁿ converts to
/// half-diagonal by × gⁿ. g = (half-diagonal in mm) / real_focal — depends only
/// on crop (sensor diagonal), not aspect.
fn focal_to_diagonal_scale(real_focal: f64, crop: f64) -> f64 {
    let half_diag_mm = FF_DIAG_MM / crop / 2.0;
    half_diag_mm / real_focal
}

/// Verbatim lensfun `rescale_polynomial_coefficients` (mod-coord.cpp): DB hugin
/// half-height (+ PanoTools d-shrink) -> System-1 (focal) distortion coeffs.
/// `terms` are the model's native terms; returns the rescaled terms in place.
fn rescale_distortion(
    kind: DistKind,
    terms: [f64; 3],
    real_focal: f64,
    crop: f64,
    aspect: f64,
) -> [f64; 3] {
    let hs = hugin_scaling(real_focal, crop, aspect);
    let mut t = terms;
    match kind {
        DistKind::Poly3 => {
            let d = 1.0 - t[0];
            t[0] *= hs * hs / (d * d * d);
        }
        DistKind::Poly5 => {
            t[0] *= hs * hs;
            t[1] *= hs * hs * hs * hs;
        }
        DistKind::PtLens => {
            let d = 1.0 - t[0] - t[1] - t[2];
            t[0] *= hs.powi(3) / d.powi(4);
            t[1] *= hs * hs / d.powi(3);
            t[2] *= hs / (d * d);
        }
    }
    t
}

/// DB distortion calibration -> engine [RadialDistortion] in half-diagonal
/// applicative normalisation. `aspect` is the calibration aspect.
/// Converts using the calibration's sensor and the actual image sensor separately.
pub fn distortion_for_crop(
    cal: &DistortionCal,
    crop: f64,
    aspect: f64,
    image_crop: f64,
) -> RadialDistortion {
    let real_focal = cal.real_focal();
    let foc = rescale_distortion(cal.kind, cal.terms, real_focal, crop, aspect);
    let g = focal_to_diagonal_scale(real_focal, image_crop);
    match cal.kind {
        DistKind::Poly3 => RadialDistortion::Poly3 {
            k1: (foc[0] * g * g) as f32,
        },
        DistKind::Poly5 => RadialDistortion::Poly5 {
            k1: (foc[0] * g * g) as f32,
            k2: (foc[1] * g.powi(4)) as f32,
        },
        DistKind::PtLens => RadialDistortion::PtLens {
            a: (foc[0] * g.powi(3)) as f32,
            b: (foc[1] * g * g) as f32,
            c: (foc[2] * g) as f32,
        },
    }
}

/// DB TCA calibration -> engine [LateralCa]. lensfun TCA is System-1 with NO
/// PanoTools shrink: poly3 rescale is c·=hs, b·=hs² (v untouched), then ×gⁿ.
/// Net: v unchanged, c·S, b·S² with S = hs·g. linear kr/kb are r⁰ constants.
pub fn tca_for_crop(cal: &TcaCal, crop: f64, aspect: f64, image_crop: f64) -> LateralCa {
    match cal.kind {
        TcaKind::Linear => LateralCa::Linear {
            kr: cal.kr as f32,
            kb: cal.kb as f32,
        },
        TcaKind::Poly3 => {
            let real_focal = cal.real_focal();
            let s = hugin_scaling(real_focal, crop, aspect)
                * focal_to_diagonal_scale(real_focal, image_crop);
            LateralCa::Poly3 {
                vr: cal.vr as f32,
                cr: (cal.cr * s) as f32,
                br: (cal.br * s * s) as f32,
                vb: cal.vb as f32,
                cb: (cal.cb * s) as f32,
                bb: (cal.bb * s * s) as f32,
            }
        }
    }
}

/// PA uses the calibration diagonal; the image diagonal changes with sensor crop.
/// Lensfun mod-color.cpp and modifier.cpp yield (calibration_crop / image_crop)^n.
pub fn vignetting_for_crop(cal: &VignettingCal, crop: f64, image_crop: f64) -> VignettingPa {
    let scale = crop / image_crop;
    VignettingPa {
        k1: (cal.k1 * scale.powi(2)) as f32,
        k2: (cal.k2 * scale.powi(4)) as f32,
        k3: (cal.k3 * scale.powi(6)) as f32,
    }
}

// ── interpolation (linear, clamped) ─────────────────────────────────────────

/// Linear interpolation of an N-term coefficient vector between two anchors,
/// clamped to the end anchors outside `[x0, x1]`. Mirrors the oracle.
fn lerp_terms<const N: usize>(t0: [f64; N], t1: [f64; N], frac: f64) -> [f64; N] {
    let mut out = [0.0; N];
    for i in 0..N {
        out[i] = t0[i] + (t1[i] - t0[i]) * frac;
    }
    out
}

/// Pick / interpolate a distortion calibration for `focal` (linear in focal,
/// clamped). If the bracketing entries differ in model, returns the nearest
/// entry unchanged.
pub fn interp_distortion(cals: &[DistortionCal], focal: f64) -> Option<DistortionCal> {
    let (lo, hi) = bracket(cals, focal, |c| c.focal)?;
    if lo.idx == hi.idx || lo.cal.kind != hi.cal.kind {
        return Some(nearest(cals, focal, |c| c.focal));
    }
    let frac = (focal - lo.cal.focal) / (hi.cal.focal - lo.cal.focal);
    Some(DistortionCal {
        kind: lo.cal.kind,
        focal,
        real_focal: None, // interpolated focal; conversion uses `focal` (cancels)
        terms: lerp_terms(lo.cal.terms, hi.cal.terms, frac),
    })
}

/// Pick / interpolate a TCA calibration for `focal` (linear, clamped).
pub fn interp_tca(cals: &[TcaCal], focal: f64) -> Option<TcaCal> {
    let (lo, hi) = bracket(cals, focal, |c| c.focal)?;
    if lo.idx == hi.idx || lo.cal.kind != hi.cal.kind {
        return Some(nearest(cals, focal, |c| c.focal));
    }
    let frac = (focal - lo.cal.focal) / (hi.cal.focal - lo.cal.focal);
    let p = [
        lo.cal.vr, lo.cal.vb, lo.cal.cr, lo.cal.cb, lo.cal.br, lo.cal.bb,
    ];
    let q = [
        hi.cal.vr, hi.cal.vb, hi.cal.cr, hi.cal.cb, hi.cal.br, hi.cal.bb,
    ];
    let r = lerp_terms(p, q, frac);
    Some(TcaCal {
        kind: lo.cal.kind,
        focal,
        real_focal: None,
        vr: r[0],
        vb: r[1],
        cr: r[2],
        cb: r[3],
        br: r[4],
        bb: r[5],
        kr: 1.0,
        kb: 1.0,
    })
}

/// Pick / interpolate a vignetting calibration for `aperture` at the focal
/// nearest `focal` and the distance nearest `DISTANCE_PREF`: only aperture is
/// interpolated (linear in f-number); focal and distance snap to nearest.
const DISTANCE_PREF: f64 = 1000.0; // far focus ≈ infinity (general photography)

pub fn interp_vignetting(
    cals: &[VignettingCal],
    focal: f64,
    aperture: f64,
) -> Option<VignettingCal> {
    if cals.is_empty() {
        return None;
    }
    // Snap to the nearest calibrated focal, then the nearest distance bin.
    let focal_pick = cals
        .iter()
        .min_by(|a, b| (a.focal - focal).abs().total_cmp(&(b.focal - focal).abs()))?
        .focal;
    let at_focal: Vec<&VignettingCal> = cals.iter().filter(|c| c.focal == focal_pick).collect();
    let dist_pick = at_focal
        .iter()
        .min_by(|a, b| {
            (a.distance - DISTANCE_PREF)
                .abs()
                .total_cmp(&(b.distance - DISTANCE_PREF).abs())
        })?
        .distance;
    let mut grid: Vec<&VignettingCal> = at_focal
        .into_iter()
        .filter(|c| c.distance == dist_pick)
        .collect();
    grid.sort_by(|a, b| a.aperture.total_cmp(&b.aperture));
    let interp = interp_aperture(&grid, aperture);
    Some(VignettingCal {
        focal: focal_pick,
        aperture,
        distance: dist_pick,
        k1: interp[0],
        k2: interp[1],
        k3: interp[2],
    })
}

fn interp_aperture(grid: &[&VignettingCal], aperture: f64) -> [f64; 3] {
    if grid.is_empty() {
        return [0.0; 3];
    }
    if aperture <= grid[0].aperture {
        return [grid[0].k1, grid[0].k2, grid[0].k3];
    }
    let last = grid[grid.len() - 1];
    if aperture >= last.aperture {
        return [last.k1, last.k2, last.k3];
    }
    for w in grid.windows(2) {
        let (a0, a1) = (w[0], w[1]);
        if a0.aperture <= aperture && aperture <= a1.aperture {
            let frac = (aperture - a0.aperture) / (a1.aperture - a0.aperture);
            return lerp_terms([a0.k1, a0.k2, a0.k3], [a1.k1, a1.k2, a1.k3], frac);
        }
    }
    [last.k1, last.k2, last.k3]
}

// ── small bracketing helpers ────────────────────────────────────────────────

struct Anchor<'a, T> {
    idx: usize,
    cal: &'a T,
}

/// Bracketing anchors around `x` by key; clamps to ends. None if empty.
fn bracket<'a, T, F: Fn(&T) -> f64>(
    items: &'a [T],
    x: f64,
    key: F,
) -> Option<(Anchor<'a, T>, Anchor<'a, T>)> {
    if items.is_empty() {
        return None;
    }
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| key(&items[a]).total_cmp(&key(&items[b])));
    let first = order[0];
    let last = *order.last().unwrap();
    if x <= key(&items[first]) {
        return Some((
            Anchor {
                idx: first,
                cal: &items[first],
            },
            Anchor {
                idx: first,
                cal: &items[first],
            },
        ));
    }
    if x >= key(&items[last]) {
        return Some((
            Anchor {
                idx: last,
                cal: &items[last],
            },
            Anchor {
                idx: last,
                cal: &items[last],
            },
        ));
    }
    for w in order.windows(2) {
        let (i0, i1) = (w[0], w[1]);
        if key(&items[i0]) <= x && x <= key(&items[i1]) {
            return Some((
                Anchor {
                    idx: i0,
                    cal: &items[i0],
                },
                Anchor {
                    idx: i1,
                    cal: &items[i1],
                },
            ));
        }
    }
    Some((
        Anchor {
            idx: last,
            cal: &items[last],
        },
        Anchor {
            idx: last,
            cal: &items[last],
        },
    ))
}

fn nearest<T: Clone, F: Fn(&T) -> f64>(items: &[T], x: f64, key: F) -> T {
    items
        .iter()
        .min_by(|a, b| (key(a) - x).abs().total_cmp(&(key(b) - x).abs()))
        .cloned()
        .expect("nearest on non-empty")
}
