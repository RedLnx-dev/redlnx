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

// SPDX-License-Identifier: AGPL-3.0-only
//
// DNG dual-illuminant ColorMatrix interpolation.
//
// Port of the DNG 1.4.0.0 colour pipeline from the Adobe DNG SDK
// (`source/dng_color_spec.cpp`; DNG Specification chapter 6 "Mapping Camera
// Color Space to CIE XYZ Space"): sensor calibration math, no third-party
// profile shipped. The SDK notice, kept as its license requires:
//   Copyright 2006-2019 Adobe Systems Incorporated. All Rights Reserved.
//   NOTICE: Adobe permits you to use, modify, and distribute this file in
//   accordance with the terms of the Adobe license agreement accompanying it.
// This product includes DNG technology under license by Adobe Systems
// Incorporated.
//
// The illuminant→temperature table is ported from RawTherapee
// `rtengine/dcp.cc` `calibrationIlluminantToTemperature` (GPL-3 → AGPL-3 ok).
//
// Cameras embed two `ColorMatrix` calibrations keyed by CalibrationIlluminant
// (typically StdA ~2856K and D65 ~6504K). Using the D65 matrix alone leaves a
// per-maker cast under other light; the two are interpolated in mired at the
// as-shot correlated colour temperature. A caller-supplied DCP ForwardMatrix
// overrides the result; a single-illuminant body keeps its one matrix.
//
// darktable (`src/common/exif.cc`, "FIXME interpolate the matrixes") and
// dcraw/LibRaw (`adobe_coeff`) use a single matrix; the DNG SDK and
// RawTherapee are the references for the algorithm.

use rawler::imgop::xyz::Illuminant;
use std::collections::HashMap;

use super::wb_math;

/// CIE D50 chromaticity (DNG SDK iteration seed; `dng_color_spec::NeutralToXY`).
const D50_XY: (f32, f32) = (0.345_67, 0.358_50);
/// Iteration cap + convergence epsilon, matching `dng_color_spec.cpp`.
const MAX_PASSES: u32 = 30;
const CONVERGE_EPS: f32 = 1e-7;

/// Canonical correlated colour temperature (Kelvin) for a DNG
/// CalibrationIlluminant. Ported verbatim from RawTherapee `dcp.cc`
/// `calibrationIlluminantToTemperature` (GPL-3), itself matching the DNG
/// SDK illuminant→temperature mapping. `None` = no usable temperature (e.g.
/// `Unknown`), which makes that matrix ineligible for interpolation.
pub(crate) fn calibration_illuminant_cct(illum: Illuminant) -> Option<f32> {
    use Illuminant::*;
    Some(match illum {
        // Daylight / Flash / Fine Weather / Standard light B / D55 → 5500K.
        Daylight | Flash | FineWeather | B | D55 => 5500.0,
        // Fluorescent / Cool white fluorescent → 4230K.
        Fluorescent | CoolWhiteFluorescent => 4230.0,
        // Tungsten / Standard light A → 2850K.
        Tungsten | A => 2850.0,
        CloudyWeather => 6500.0,
        Shade => 7500.0,
        DaylightFluorescent => 6350.0,
        DaylightWhiteFluorescent => 4750.0,
        WhiteFluorescent => 3450.0,
        C => 6770.0,
        D65 => 6500.0,
        D75 => 7500.0,
        D50 => 5000.0,
        IsoStudioTungsten => 3200.0,
        Unknown => return None,
    })
}

/// CIE XYZ → (x, y) chromaticity. `None` when the tristimulus sum is ~0.
fn xyz_to_xy(xyz: [f32; 3]) -> Option<(f32, f32)> {
    let sum = xyz[0] + xyz[1] + xyz[2];
    if sum.abs() < 1e-9 {
        return None;
    }
    Some((xyz[0] / sum, xyz[1] / sum))
}

/// Invert a 3×3 (classic adjugate/determinant). `None` if near-singular. Mirrors
/// `wb_color::invert_xyz_to_cam_3x3`'s det guard but on a plain 3×3 (the DNG
/// iteration needs cam←XYZ = inverse(XYZ→cam) as a 3×3, not the 3×4 form).
fn invert_3x3(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    Some([
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * inv_det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv_det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv_det,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * inv_det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv_det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv_det,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * inv_det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv_det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv_det,
        ],
    ])
}

/// 3×3 · 3×1.
fn mat3_vec3(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// DNG interpolation weight on the LOW-temperature matrix for a white at `wt`
/// Kelvin, given the bracket [`t_lo`, `t_hi`] (t_lo < t_hi). Linear in
/// reciprocal temperature (mired), clamped to the bracket — exactly
/// `dng_color_spec::FindXYZtoCamera`'s `g`. Returns 1.0 at/below the warm end
/// (full low-temp matrix), 0.0 at/above the cool end.
fn low_matrix_weight(wt: f32, t_lo: f32, t_hi: f32) -> f32 {
    if wt <= t_lo {
        return 1.0;
    }
    if wt >= t_hi {
        return 0.0;
    }
    let inv = 1.0 / wt;
    let inv_lo = 1.0 / t_lo;
    let inv_hi = 1.0 / t_hi;
    let span = inv_lo - inv_hi;
    if span.abs() < 1e-12 {
        return 1.0;
    }
    ((inv - inv_hi) / span).clamp(0.0, 1.0)
}

/// Element-wise interpolate two equal-length flat ColorMatrices:
/// `g·lo + (1-g)·hi`. Operates on the flat 9- or 12-element vectors so 3- and
/// 4-channel (CYGM/RGGB-G2) cameras are handled uniformly.
fn lerp_flat(lo: &[f32], hi: &[f32], g: f32) -> Vec<f32> {
    lo.iter()
        .zip(hi.iter())
        .map(|(&a, &b)| g * a + (1.0 - g) * b)
        .collect()
}

/// Leading 3×3 (rows = first 3 camera channels, cols = XYZ) of a flat
/// ColorMatrix. The interpolation/iteration math only needs the RGB 3×3; the
/// optional 4th row (G2) rides along untouched in the flat lerp.
fn leading_3x3(flat: &[f32]) -> Option<[[f32; 3]; 3]> {
    if flat.len() < 9 {
        return None;
    }
    Some([
        [flat[0], flat[1], flat[2]],
        [flat[3], flat[4], flat[5]],
        [flat[6], flat[7], flat[8]],
    ])
}

/// The interpolated XYZ→cam 3×3 at a candidate white `xy`
/// (`dng_color_spec::FindXYZtoCamera`): xy→CCT (McCamy) → mired weight →
/// element-wise blend of the two leading 3×3s.
fn xyz_to_camera_at_white(
    xy: (f32, f32),
    lo3: [[f32; 3]; 3],
    t_lo: f32,
    hi3: [[f32; 3]; 3],
    t_hi: f32,
) -> Option<[[f32; 3]; 3]> {
    let cct = wb_math::mccamy_cct(xy.0, xy.1)?;
    let g = low_matrix_weight(cct, t_lo, t_hi);
    let mut out = [[0.0_f32; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = g * lo3[r][c] + (1.0 - g) * hi3[r][c];
        }
    }
    Some(out)
}

/// `dng_color_spec::NeutralToXY`: iterate to the white chromaticity that the
/// camera `neutral` (AsShotNeutral, camera RGB) maps to under the
/// white-dependent interpolated matrix. Seeds at D50, re-interpolates each pass,
/// inverts to cam→XYZ, maps the neutral to XYZ, converges in a handful of
/// passes. `None` on any singular/degenerate pass.
fn neutral_to_white_xy(
    neutral: [f32; 3],
    lo3: [[f32; 3]; 3],
    t_lo: f32,
    hi3: [[f32; 3]; 3],
    t_hi: f32,
) -> Option<(f32, f32)> {
    let mut xy = D50_XY;
    for _ in 0..MAX_PASSES {
        let m = xyz_to_camera_at_white(xy, lo3, t_lo, hi3, t_hi)?;
        let cam_to_xyz = invert_3x3(m)?;
        let xyz = mat3_vec3(cam_to_xyz, neutral);
        let next = xyz_to_xy(xyz)?;
        if (next.0 - xy.0).abs() + (next.1 - xy.1).abs() < CONVERGE_EPS {
            return Some(next);
        }
        xy = next;
    }
    Some(xy)
}

/// Interpolate the camera's dual-illuminant ColorMatrices at the as-shot white
/// and return the blended XYZ→cam as the canonical 4×3 (row 4 = 0 / G2
/// passthrough), the shape of `build_xyz_to_cam_from_color_matrix`.
///
/// `None` (the caller keeps the single matrix) when:
/// fewer than two temperature-bearing illuminants are present; the as-shot
/// `wb_coeffs` are degenerate; the two matrices differ in length; or any matrix
/// step is singular. `wb_coeffs` are rawler's `1/AsShotNeutral`, so the neutral
/// fed to the iteration is their reciprocal.
pub(crate) fn dual_illuminant_xyz_to_cam(
    color_matrix: &HashMap<Illuminant, Vec<f32>>,
    wb_coeffs: &[f32; 4],
) -> Option<[[f32; 3]; 4]> {
    // Collect temperature-bearing matrices, then take the warmest + coolest as
    // the bracket (DNG ships exactly two; min/max-temp is robust if a body ever
    // lists more). Equal lengths only (a malformed pair → fall back).
    let mut bracket: Vec<(f32, &Vec<f32>)> = color_matrix
        .iter()
        .filter(|(_, m)| m.len() % 3 == 0 && m.len() >= 9)
        .filter_map(|(illum, m)| calibration_illuminant_cct(*illum).map(|t| (t, m)))
        .collect();
    if bracket.len() < 2 {
        return None;
    }
    bracket.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let (t_lo, lo) = bracket.first().copied()?;
    let (t_hi, hi) = bracket.last().copied()?;
    if t_hi - t_lo < 1.0 || lo.len() != hi.len() {
        return None;
    }

    // AsShotNeutral = 1/wb_coeffs (rawler stores wb = 1/AsShotNeutral). The 4th
    // channel is ignored (3-channel iteration). Degenerate (all-zero) → bail.
    let neutral = [
        recip(wb_coeffs[0]),
        recip(wb_coeffs[1]),
        recip(wb_coeffs[2]),
    ];
    if neutral.iter().all(|&v| v == 0.0) {
        return None;
    }

    let lo3 = leading_3x3(lo)?;
    let hi3 = leading_3x3(hi)?;
    let white = neutral_to_white_xy(neutral, lo3, t_lo, hi3, t_hi)?;

    // Final blend weight at the converged white, applied to the FULL flat
    // vectors (carries any 4th G2 row), then repacked to the 4×3 form.
    let cct = wb_math::mccamy_cct(white.0, white.1)?;
    let g = low_matrix_weight(cct, t_lo, t_hi);
    let flat = lerp_flat(lo, hi, g);

    let mut out = [[0.0_f32; 3]; 4];
    let rows = (flat.len() / 3).min(4);
    for i in 0..rows {
        for j in 0..3 {
            out[i][j] = flat[i * 3 + j];
        }
    }
    Some(out)
}

type Mat3 = [[f64; 3]; 3];

/// DNG profile connection space white (D50, `dng_color_spec` `PCStoXY`).
const PCS_WHITE_XY: (f64, f64) = (0.3457, 0.3585);
const BRADFORD: Mat3 = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];

fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn apply(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| (0..3).map(|k| m[r][k] * v[k]).sum())
}

fn inverse(m: &Mat3) -> Option<Mat3> {
    let cof = |r: usize, c: usize| {
        let (r0, r1) = ((r + 1) % 3, (r + 2) % 3);
        let (c0, c1) = ((c + 1) % 3, (c + 2) % 3);
        m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
    };
    let det = (0..3).map(|c| m[0][c] * cof(0, c)).sum::<f64>();
    (det.abs() > 1e-12).then(|| std::array::from_fn(|r| std::array::from_fn(|c| cof(c, r) / det)))
}

fn xy_to_xyz((x, y): (f64, f64)) -> Option<[f64; 3]> {
    (y > 1e-6 && x > 0.0 && x + y < 1.0).then(|| [x / y, 1.0, (1.0 - x - y) / y])
}

/// The capture's camera white and the matrices that give a slider white its
/// camera neutral, the way the DNG SDK resolves `crs:Temperature`/`crs:Tint`:
/// the white's chromaticity becomes a camera neutral through the body's
/// ColorMatrices, interpolated in mired at the white's own temperature
/// (`dng_color_spec::FindXYZtoCamera`). A white balance edit therefore moves
/// along the camera's response, not along a fixed matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureWhite {
    /// XYZ → camera at the warmer and the cooler calibration illuminant; a
    /// single-matrix body repeats its matrix.
    xyz_to_camera: [Mat3; 2],
    calibration_kelvin: [f64; 2],
    white_xy: (f64, f64),
    /// Camera RGB → XYZ D50 the frame is decoded with. The ColorMatrix decode
    /// unless a calibration profile replaced it (see [`Self::decoded_with`]).
    decode: Mat3,
    /// That profile's ForwardMatrices, which decode a capture balanced to
    /// another white.
    forward: Option<Forward>,
}

/// A profile's ForwardMatrices (leading 3×3) at its two calibration
/// temperatures, in the profile's own order.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Forward {
    matrices: [Mat3; 2],
    kelvin: [f64; 2],
}

impl Forward {
    fn from_profile(profile: &super::DcpProfile) -> Option<Self> {
        let leading = |m: &[[f32; 4]; 3]| -> Mat3 {
            std::array::from_fn(|r| std::array::from_fn(|c| f64::from(m[r][c])))
        };
        let kelvin = profile.illuminants.map(|t| f64::from(t.unwrap_or(6500.0)));
        match &profile.forward {
            [Some(a), Some(b)] => Some(Self {
                matrices: [leading(a), leading(b)],
                kelvin,
            }),
            [Some(a), None] | [None, Some(a)] => Some(Self {
                matrices: [leading(a), leading(a)],
                kelvin: [6500.0; 2],
            }),
            [None, None] => None,
        }
    }

    /// The blend at `temperature`, linear in mired between the two
    /// calibrations ([`super::DcpProfile::weight`]).
    fn at(&self, temperature: f64) -> Mat3 {
        let [a, b] = self.kelvin;
        let g = if (a - b).abs() < 1.0 || !temperature.is_finite() || temperature <= 0.0 {
            1.0
        } else {
            ((1.0 / temperature - 1.0 / b) / (1.0 / a - 1.0 / b)).clamp(0.0, 1.0)
        };
        let [m1, m2] = &self.matrices;
        std::array::from_fn(|r| std::array::from_fn(|c| g * m1[r][c] + (1.0 - g) * m2[r][c]))
    }
}

impl CaptureWhite {
    /// From rawler's ColorMatrix map, the unit's channel calibration per
    /// illuminant (DNG CameraCalibration: XYZ → camera = diag(c) ·
    /// ColorMatrix) and its as-shot coefficients (`1/AsShotNeutral`). `None`
    /// without a usable matrix or neutral.
    pub(crate) fn from_color_matrices(
        color_matrix: &HashMap<Illuminant, Vec<f32>>,
        calibration: &HashMap<Illuminant, [f32; 3]>,
        wb_coeffs: &[f32; 4],
    ) -> Option<Self> {
        let (matrices, kelvin) = Self::calibrated_bracket(color_matrix, calibration)?;
        Self::new(matrices, kelvin, wb_coeffs)
    }

    /// The as-shot coefficients (`1/neutral`, G = 1) of a capture whose white
    /// is stated as a chromaticity (DNG `AsShotWhiteXY`): its camera neutral
    /// through the calibrated ColorMatrices interpolated at that white.
    pub(crate) fn coefficients_at(
        color_matrix: &HashMap<Illuminant, Vec<f32>>,
        calibration: &HashMap<Illuminant, [f32; 3]>,
        xy: (f32, f32),
    ) -> Option<[f32; 4]> {
        let (xyz_to_camera, calibration_kelvin) =
            Self::calibrated_bracket(color_matrix, calibration)?;
        let probe = Self {
            xyz_to_camera,
            calibration_kelvin,
            white_xy: PCS_WHITE_XY,
            decode: [[0.0; 3]; 3],
            forward: None,
        };
        let xy = (f64::from(xy.0), f64::from(xy.1));
        let neutral = apply(&probe.matrix_at(xy), xy_to_xyz(xy)?);
        if neutral.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return None;
        }
        let coefficient = |c: usize| (neutral[1] / neutral[c]) as f32;
        Some([coefficient(0), 1.0, coefficient(2), f32::NAN])
    }

    /// The warmer and the cooler calibrated XYZ → camera matrices with their
    /// temperatures; a single-matrix body repeats its matrix.
    fn calibrated_bracket(
        color_matrix: &HashMap<Illuminant, Vec<f32>>,
        calibration: &HashMap<Illuminant, [f32; 3]>,
    ) -> Option<([Mat3; 2], [f64; 2])> {
        // A ColorMatrix is first normalized so the PCS white reaches 1 on its
        // largest camera channel (DNG SDK `NormalizeColorMatrix`): files that
        // store them at another scale (phones) blend the pair otherwise, and the
        // white of the blend can oscillate between two readings.
        let pcs = xy_to_xyz(PCS_WHITE_XY)?;
        let calibrate = |illum: &Illuminant, m: [[f32; 3]; 3]| -> Mat3 {
            let c = calibration
                .get(illum)
                .filter(|c| c.iter().all(|v| v.is_finite() && *v > 0.0))
                .unwrap_or(&[1.0; 3]);
            let m: Mat3 = m.map(|row| row.map(f64::from));
            let peak = apply(&m, pcs).into_iter().fold(f64::MIN, f64::max);
            let scale = if peak > 0.0 && !(0.99..=1.01).contains(&peak) {
                1.0 / peak
            } else {
                1.0
            };
            std::array::from_fn(|r| m[r].map(|v| v * scale * f64::from(c[r])))
        };
        let mut bracket: Vec<(f64, Mat3)> = color_matrix
            .iter()
            .filter_map(|(illum, m)| {
                let m = calibrate(illum, leading_3x3(m)?);
                Some((f64::from(calibration_illuminant_cct(*illum)?), m))
            })
            .collect();
        bracket.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (warm, cool) = match (bracket.first(), bracket.last()) {
            (Some(warm), Some(cool)) => (*warm, *cool),
            _ => {
                let (illum, m) = color_matrix
                    .get_key_value(&Illuminant::D65)
                    .or_else(|| color_matrix.iter().next())?;
                let m = calibrate(illum, leading_3x3(m)?);
                ((6500.0, m), (6500.0, m))
            }
        };
        Some(([warm.1, cool.1], [warm.0, cool.0]))
    }

    /// A single unadapted camera → XYZ matrix (synthetic frames).
    pub(crate) fn from_cam_to_xyz(
        cam_to_xyz: &[[f32; 4]; 3],
        wb_coeffs: &[f32; 4],
    ) -> Option<Self> {
        let m: Mat3 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(cam_to_xyz[r][c])));
        let m = inverse(&m)?;
        Self::new([m, m], [6500.0, 6500.0], wb_coeffs)
    }

    fn new(
        xyz_to_camera: [Mat3; 2],
        calibration_kelvin: [f64; 2],
        wb_coeffs: &[f32; 4],
    ) -> Option<Self> {
        let neutral = [0, 1, 2].map(|c| f64::from(recip(wb_coeffs[c])));
        if neutral.contains(&0.0) {
            return None;
        }
        let mut capture = Self {
            xyz_to_camera,
            calibration_kelvin,
            white_xy: PCS_WHITE_XY,
            decode: [[0.0; 3]; 3],
            forward: None,
        };
        capture.white_xy = capture.neutral_to_xy(neutral)?;
        capture.decode = capture.camera_to_pcs(capture.white_xy)?;
        Some(capture)
    }

    /// The same capture decoded with `cam_to_xyz`, and with `profile`'s
    /// ForwardMatrices when the decode came from that profile: the rebalance
    /// must undo the decode the frame really went through and decode again with
    /// the same calibration, or a white other than the capture's comes out
    /// tinted by the gap between two calibrations. A singular matrix is ignored.
    pub(crate) fn decoded_with(
        mut self,
        cam_to_xyz: &[[f32; 4]; 3],
        profile: Option<&super::DcpProfile>,
    ) -> Self {
        let m: Mat3 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(cam_to_xyz[r][c])));
        if m.iter().flatten().all(|v| v.is_finite()) && inverse(&m).is_some() {
            self.decode = m;
            self.forward = profile.and_then(Forward::from_profile);
        }
        self
    }

    /// `FindXYZtoCamera`: the ColorMatrix blend at a white chromaticity.
    fn matrix_at(&self, xy: (f64, f64)) -> Mat3 {
        let [warm, cool] = self.calibration_kelvin;
        let temperature = super::dng_temperature::xy_to_temperature_tint(xy.0, xy.1).0;
        let g = if cool - warm < 1.0 || temperature <= warm {
            1.0
        } else if temperature >= cool {
            0.0
        } else {
            (1.0 / temperature - 1.0 / cool) / (1.0 / warm - 1.0 / cool)
        };
        let [a, b] = &self.xyz_to_camera;
        std::array::from_fn(|r| std::array::from_fn(|c| g * a[r][c] + (1.0 - g) * b[r][c]))
    }

    /// `NeutralToXY`: the white whose camera response is `neutral`.
    fn neutral_to_xy(&self, neutral: [f64; 3]) -> Option<(f64, f64)> {
        let mut last = PCS_WHITE_XY;
        for pass in 0..MAX_PASSES {
            let xyz = apply(&inverse(&self.matrix_at(last))?, neutral);
            let sum: f64 = xyz.iter().sum();
            if !sum.is_finite() || sum.abs() < 1e-12 {
                return None;
            }
            let mut next = (xyz[0] / sum, xyz[1] / sum);
            if (next.0 - last.0).abs() + (next.1 - last.1).abs() < 1e-7 {
                return Some(next);
            }
            if pass == MAX_PASSES - 1 {
                // A two-value oscillation: settle between them, as the SDK does.
                next = ((next.0 + last.0) * 0.5, (next.1 + last.1) * 0.5);
            }
            last = next;
        }
        Some(last)
    }

    /// Camera RGB → XYZ D50 for a capture balanced to `xy`, scaled so its camera
    /// neutral with G = 1 lands on the D50 white, as RedLnx decodes a capture:
    /// the profile's ForwardMatrix at the white's temperature over the camera
    /// neutral when the frame has one, else the ColorMatrix adapted to D50.
    fn camera_to_pcs(&self, xy: (f64, f64)) -> Option<Mat3> {
        let white = xy_to_xyz(xy)?;
        let pcs = xy_to_xyz(PCS_WHITE_XY)?;
        let xyz_to_camera = self.matrix_at(xy);
        if let Some(forward) = &self.forward {
            let neutral = apply(&xyz_to_camera, white);
            if neutral.iter().any(|v| !v.is_finite() || *v <= 0.0) {
                return None;
            }
            let temperature = super::dng_temperature::xy_to_temperature_tint(xy.0, xy.1).0;
            let balance: Mat3 = std::array::from_fn(|r| {
                std::array::from_fn(|c| if r == c { neutral[1] / neutral[r] } else { 0.0 })
            });
            return Some(mul(&forward.at(temperature), &balance));
        }
        let green = apply(&xyz_to_camera, white)[1];
        let (src, dst) = (apply(&BRADFORD, white), apply(&BRADFORD, pcs));
        let scale: Mat3 = std::array::from_fn(|r| {
            std::array::from_fn(|c| if r == c { dst[r] / src[r] * green } else { 0.0 })
        });
        let adapt = mul(&inverse(&BRADFORD)?, &mul(&scale, &BRADFORD));
        Some(mul(&adapt, &inverse(&xyz_to_camera)?))
    }

    /// Capture white chromaticity.
    pub fn white_xy(&self) -> (f64, f64) {
        self.white_xy
    }

    /// The capture white as the `crs:` "As Shot" Temperature/Tint pair.
    pub fn temperature_tint(&self) -> (f64, f64) {
        super::dng_temperature::xy_to_temperature_tint(self.white_xy.0, self.white_xy.1)
    }

    /// XYZ D50 → XYZ D50 map that turns the capture, decoded at its own white,
    /// into the same capture decoded at the white `xy`: back to camera RGB
    /// through the decode the frame went through, then decoded with the same
    /// calibration at `xy` (DNG specification, chapter 6). A surface whose
    /// camera response is the neutral of `xy` comes out on the D50 white, with
    /// green at the decode's own scale. Identity at the capture white.
    pub fn rebalance_d50(&self, xy: (f64, f64)) -> Option<[[f32; 3]; 3]> {
        let undecode = inverse(&self.decode)?;
        let green = apply(&undecode, xy_to_xyz(PCS_WHITE_XY)?)[1];
        let m = mul(&self.camera_to_pcs(xy)?, &undecode).map(|row| row.map(|v| v / green));
        m.iter()
            .flatten()
            .all(|v| v.is_finite())
            .then(|| m.map(|row| row.map(|v| v as f32)))
    }

    /// The white that [`Self::rebalance_d50`] needs to make `xyz_d50` (a colour
    /// of the capture decoded at its own white) neutral: the eyedropper solve.
    pub fn white_neutralizing(&self, xyz_d50: [f32; 3]) -> Option<(f64, f64)> {
        let camera = apply(&inverse(&self.decode)?, xyz_d50.map(f64::from));
        if camera.iter().any(|c| !c.is_finite() || *c <= 0.0) {
            return None;
        }
        self.neutral_to_xy(camera)
    }
}

/// Safe reciprocal (non-finite/≤0 → 0), so a NaN 4th coeff or a dead channel
/// drops out. Same as `wb_color::coeff_reciprocal`.
fn recip(c: f32) -> f32 {
    if c.is_finite() && c > 1e-6 {
        1.0 / c
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "dng_color_tests.rs"]
mod tests;
