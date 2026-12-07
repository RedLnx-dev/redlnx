#![allow(unused_imports)]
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

//! Split from raw_processor.rs for maintainability (behaviour/API-neutral).

use super::*;
use image::{GrayImage, Luma};
use palette::{FromColor, Lab, Lch, Srgb, Xyz};
use redlnx_common::{
    ColorDistribution, ExifMetadata, ExposureMetrics, FocusMetrics, HistogramData, ImageDimensions,
    ImageFeatures, SceneType,
};
use std::path::Path;

/// Repack rawler's `color_matrix` HashMap (Illuminant → flat 9/12 floats) into
/// the canonical 4×3 `xyz_to_cam` form. The matrix's rows are camera channels
/// (R, G, B, optional G2/CYGM), columns are X, Y, Z.
///
/// A dual-illuminant pair (e.g. StdA + D65) is interpolated at the as-shot
/// CCT (`dng_color::dual_illuminant_xyz_to_cam`); a single-illuminant body or
/// a degenerate as-shot neutral takes the single-matrix pick below.
///
/// All-zero when the map is empty, so the caller's validity check rejects it.
pub(crate) fn build_xyz_to_cam_from_color_matrix(
    color_matrix: &std::collections::HashMap<rawler::imgop::xyz::Illuminant, Vec<f32>>,
    wb_coeffs: &[f32; 4],
) -> [[f32; 3]; 4] {
    use rawler::imgop::xyz::Illuminant;
    // `None` with <2 calibration illuminants or a degenerate neutral.
    if let Some(interp) = super::dng_color::dual_illuminant_xyz_to_cam(color_matrix, wb_coeffs) {
        return interp;
    }
    let mut out = [[0.0_f32; 3]; 4];
    // Prefer D65 (the standard rawler/DNG illuminant) when present, else any
    // entry. Cameras typically ship one matrix per profile illuminant.
    let preferred = color_matrix
        .get(&Illuminant::D65)
        .or_else(|| color_matrix.values().next());
    let Some(flat) = preferred else {
        return out;
    };
    if flat.len() % 3 != 0 {
        return out;
    }
    let rows = (flat.len() / 3).min(4);
    for i in 0..rows {
        for j in 0..3 {
            out[i][j] = flat[i * 3 + j];
        }
    }
    out
}

/// Safe reciprocal for AWB coefficients: rawler reports NaN on the 4th channel
/// of 3-channel cameras; non-finite or zero maps to 0 and drops out of the
/// matrix-vector product.
pub(crate) fn coeff_reciprocal(c: f32) -> f32 {
    if c.is_finite() && c > 1e-6 {
        1.0 / c
    } else {
        0.0
    }
}

/// Invert the 3×3 leading submatrix of rawler's `xyz_to_cam` (which is stored
/// 4×3, with row 4 reserved for cameras that have a 4th sensor channel like
/// CYGM or RGGB G2). Returns a 3×4 matrix where the 4th column is zero, so
/// the call site can multiply against a 4-element camera-space vector.
///
/// All-NaN when the leading 3×3 is singular: callers check for NaN. (rawler's
/// pseudoinverse yields NaN on 3-channel cameras, hence direct inversion.)
pub(crate) fn invert_xyz_to_cam_3x3(xyz_to_cam: &[[f32; 3]; 4]) -> [[f32; 4]; 3] {
    let m = [
        [xyz_to_cam[0][0], xyz_to_cam[0][1], xyz_to_cam[0][2]],
        [xyz_to_cam[1][0], xyz_to_cam[1][1], xyz_to_cam[1][2]],
        [xyz_to_cam[2][0], xyz_to_cam[2][1], xyz_to_cam[2][2]],
    ];
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-9 {
        return [[f32::NAN; 4]; 3];
    }
    let inv_det = 1.0 / det;

    [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * inv_det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv_det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv_det,
            0.0,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * inv_det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv_det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv_det,
            0.0,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * inv_det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv_det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv_det,
            0.0,
        ],
    ]
}

/// Bradford cone-response matrix (Lindbloom) used by `adapt_cam_to_xyz_to_d50`.
const BRADFORD: [[f32; 3]; 3] = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];
/// Inverse of `BRADFORD` (Lindbloom).
const BRADFORD_INV: [[f32; 3]; 3] = [
    [0.9869929, -0.1470543, 0.1599627],
    [0.4323053, 0.5183603, 0.0492912],
    [-0.0085287, 0.0400428, 0.9684867],
];
/// CIE D50 white point in XYZ, same reference as `dcp.rs`'s D50 test.
const XYZ_D50: [f32; 3] = [0.9643, 1.0, 0.8251];

fn mul3x3(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0_f32; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

fn mul3x3_vec3(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Adapt the embedded cam→XYZ matrix from the scene white it actually maps
/// the capture neutral to (rawler's `ColorMatrix` is *not* white-adapted,
/// unlike the DCP `ForwardMatrix` path which bakes the adaptation via
/// `compose_forward_matrix_with_white_balance`'s `FM · diag(wb)`) onto D50,
/// via a Bradford CAT. The render tail assumes D50 input. Returns `cam_to_xyz`
/// bit-exact on any degenerate input (non-finite/near-zero wb or matrix,
/// degenerate scene white, singular Bradford LMS) so callers need no fallback
/// branch. Must run AFTER the as-shot-neutral estimate reads the unadapted
/// matrix (see `processor.rs`), never before.
pub(crate) fn adapt_cam_to_xyz_to_d50(
    cam_to_xyz: [[f32; 4]; 3],
    wb_coeffs: &[f32; 4],
) -> [[f32; 4]; 3] {
    let wb = [wb_coeffs[0], wb_coeffs[1], wb_coeffs[2]];
    if wb.iter().any(|v| !v.is_finite() || *v <= 1e-6)
        || cam_to_xyz.iter().flatten().any(|v| !v.is_finite())
    {
        return cam_to_xyz;
    }

    let cam_white = [
        coeff_reciprocal(wb_coeffs[0]),
        coeff_reciprocal(wb_coeffs[1]),
        coeff_reciprocal(wb_coeffs[2]),
        coeff_reciprocal(wb_coeffs[3]),
    ];
    let mut scene_white_xyz = [0.0_f32; 3];
    for (i, row) in scene_white_xyz.iter_mut().enumerate() {
        *row = (0..4).map(|j| cam_to_xyz[i][j] * cam_white[j]).sum();
    }
    if scene_white_xyz.iter().any(|v| !v.is_finite())
        || scene_white_xyz.iter().all(|v| v.abs() < 1e-6)
    {
        return cam_to_xyz;
    }

    let lms_scene = mul3x3_vec3(&BRADFORD, scene_white_xyz);
    if lms_scene.iter().any(|v| !v.is_finite() || *v <= 1e-6) {
        return cam_to_xyz;
    }
    let lms_d50 = mul3x3_vec3(&BRADFORD, XYZ_D50);

    // diag(lms_d50 / lms_scene) · BRADFORD: scale each BRADFORD row.
    let mut scaled_bradford = BRADFORD;
    for row in 0..3 {
        let scale = lms_d50[row] / lms_scene[row];
        for value in scaled_bradford[row].iter_mut() {
            *value *= scale;
        }
    }
    let cat = mul3x3(&BRADFORD_INV, &scaled_bradford);

    let mut out = cam_to_xyz;
    for c in 0..3 {
        for r in 0..3 {
            out[r][c] = cat[r][0] * cam_to_xyz[0][c]
                + cat[r][1] * cam_to_xyz[1][c]
                + cat[r][2] * cam_to_xyz[2][c];
        }
    }
    out
}

/// Capture white from the reciprocal camera AWB, before adaptation.
pub(crate) fn compute_camera_neutral_xyz(
    wb_coeffs: &[f32; 4],
    cam_to_xyz: &[[f32; 4]; 3],
) -> Option<[f32; 3]> {
    // Validate inputs: rawler returns the matrix as 3x4 (XYZ rows × camera
    // channels). If the camera has only 3 channels, the 4th column is zero.
    // wb_coeffs[3] may be NaN on 3-channel cameras (no G2) — we map NaN to
    // 0 so the unused channel drops out of the matrix-vector product.
    let cam_white = [
        coeff_reciprocal(wb_coeffs[0]),
        coeff_reciprocal(wb_coeffs[1]),
        coeff_reciprocal(wb_coeffs[2]),
        coeff_reciprocal(wb_coeffs[3]),
    ];
    if cam_white[..3].contains(&0.0) {
        return None;
    }

    // Sanity check the matrix: reject NaN (singular xyz_to_cam) or all-zero.
    let matrix_ok = cam_to_xyz
        .iter()
        .all(|row| row.iter().all(|v| v.is_finite()))
        && cam_to_xyz
            .iter()
            .any(|row| row.iter().any(|v| v.abs() > 1e-6));
    if !matrix_ok {
        return None;
    }

    // XYZ = cam_to_xyz · cam_white (3x4 by 4x1 = 3x1).
    let mut xyz = [0.0_f32; 3];
    for i in 0..3 {
        let mut acc = 0.0_f32;
        for j in 0..4 {
            acc += cam_to_xyz[i][j] * cam_white[j];
        }
        xyz[i] = acc;
    }
    let sum = xyz[0] + xyz[1] + xyz[2];
    if xyz.iter().any(|v| !v.is_finite() || *v <= 0.0) || sum < 1e-6 {
        return None;
    }
    Some(xyz)
}

/// Scene illuminant CCT from the camera's `wb_coeffs` (per-channel AWB
/// multipliers): their reciprocals are the camera-RGB white, the camera→XYZ
/// matrix takes it to XYZ, McCamy's formula to a CCT. The camera's AWB rarely
/// misses by more than ~200K.
///
/// On DNG rawler stores `wb_coeffs = 1/AsShotNeutral`, so this is the vendor
/// neutral. `(0, 0.0, 0.0)` on degenerate inputs (no embedded matrix, zero
/// coeffs); the render operator logs that fallback.
pub(crate) fn compute_camera_neutral_estimate(
    wb_coeffs: &[f32; 4],
    cam_to_xyz: &[[f32; 4]; 3],
) -> (u32, f32, f32) {
    let Some(xyz) = compute_camera_neutral_xyz(wb_coeffs, cam_to_xyz) else {
        return (0, 0.0, 0.0);
    };
    let sum = xyz.iter().sum::<f32>();
    let cx = xyz[0] / sum;
    let cy = xyz[1] / sum;
    let Some(cct) = wb_math::mccamy_cct(cx, cy) else {
        return (0, 0.0, 0.0);
    };
    let cct_clamped = cct.clamp(2000.0, 15000.0).round() as u32;

    // Tint: signed distance from the chromaticity to the Planckian locus on
    // the `crs:Tint` ±150 scale. Above the locus (Δv' > 0, a greenish source
    // such as fluorescent or LED) is positive, i.e. magenta correction.
    let tint = crs_tint_from_locus(cct_clamped as f32, cx, cy);

    (cct_clamped, tint, 0.92)
}

/// The As Shot `(kelvin, tint, confidence)` a frame shows and anchors its white
/// balance on: the capture white's `crs:Temperature`/`crs:Tint` reading when
/// the camera matrices give one, so As Shot and the same numbers typed as
/// Custom are the same white; otherwise the McCamy `estimate`.
pub(crate) fn as_shot_anchor(
    capture: Option<&super::CaptureWhite>,
    estimate: (u32, f32, f32),
) -> (u32, f32, f32) {
    match capture.map(super::CaptureWhite::temperature_tint) {
        Some((kelvin, tint)) if kelvin.is_finite() && tint.is_finite() => (
            kelvin.clamp(2000.0, 50000.0).round() as u32,
            tint.clamp(-150.0, 150.0) as f32,
            0.92,
        ),
        _ => estimate,
    }
}

/// Approximate the Planckian locus chromaticity (x_P, y_P) for a given CCT in
/// Kelvin with the Kim et al. (2002) cubic fits. Accurate to ±0.0005 over
/// 1667–25000K; callers clamp the CCT to [2000, 15000].
pub(crate) fn planckian_locus_xy(cct: f32) -> (f32, f32) {
    let t = cct as f64;
    let t2 = t * t;
    let t3 = t2 * t;
    let x = if t < 4000.0 {
        -0.266_123_9e9 / t3 - 0.234_358_0e6 / t2 + 0.877_695_6e3 / t + 0.179_910
    } else {
        -3.025_846_9e9 / t3 + 2.107_037_9e6 / t2 + 0.222_634_7e3 / t + 0.240_390
    };
    let x2 = x * x;
    let x3 = x2 * x;
    let y = if t < 2222.0 {
        -1.106_381_4 * x3 - 1.348_110_2 * x2 + 2.185_558_32 * x - 0.202_196_83
    } else if t < 4000.0 {
        -0.954_947_6 * x3 - 1.374_185_93 * x2 + 2.091_370_15 * x - 0.167_488_67
    } else {
        3.081_758_0 * x3 - 5.873_386_70 * x2 + 3.751_129_97 * x - 0.370_014_83
    };
    (x as f32, y as f32)
}

/// Convert CIE 1931 (x, y) chromaticity to CIE 1976 UCS (u', v'). The latter
/// is roughly perceptually uniform near the Planckian locus, so Euclidean
/// distance in u'v' is a sensible "off-locus" metric.
pub(crate) fn xy_to_uv_prime(x: f32, y: f32) -> (f32, f32) {
    let denom = -2.0 * x + 12.0 * y + 3.0;
    if denom.abs() < 1e-6 {
        return (0.0, 0.0);
    }
    (4.0 * x / denom, 9.0 * y / denom)
}

/// Project the chromaticity point (cx, cy) onto the Planckian locus at the
/// camera-derived CCT and report the signed Δv' as a `crs:Tint` value. The
/// scale 3300 is measured on 35 RAW + edited XMP pairs: it minimises absolute
/// error and zeroes the bias.
pub(crate) fn crs_tint_from_locus(cct: f32, cx: f32, cy: f32) -> f32 {
    let (x_p, y_p) = planckian_locus_xy(cct);
    let (u_cam, v_cam) = xy_to_uv_prime(cx, cy);
    let (u_p, v_p) = xy_to_uv_prime(x_p, y_p);
    if !(u_cam.is_finite() && v_cam.is_finite() && u_p.is_finite() && v_p.is_finite()) {
        return 0.0;
    }
    // Distance to the locally near-linear locus is dominated by Δv'; the
    // small Δu' term stays because the locus is not horizontal in u'v'.
    // Δv' > 0 (green source) maps to positive tint.
    let dv = v_cam - v_p;
    let du = u_cam - u_p;
    let signed = dv + 0.15 * du;
    (signed * 3300.0).clamp(-150.0, 150.0)
}

pub(crate) fn merge_raw_linear_wb_estimate(
    color: &mut ColorDistribution,
    estimate: RawLinearWbEstimate,
) {
    color.raw_linear_cct = estimate.estimated_cct;
    if estimate.legacy_model_cct > 0
        && (color.estimated_cct == 0
            || estimate.neutral_patch_confidence > 0.35
            || estimate.shades_of_gray_confidence > 0.45)
    {
        color.estimated_cct = estimate.legacy_model_cct;
    }

    if estimate.shades_of_gray_cct > 0
        && estimate.shades_of_gray_confidence > color.shades_of_gray_confidence
    {
        color.shades_of_gray_cct = estimate.shades_of_gray_cct;
        color.shades_of_gray_tint = estimate.shades_of_gray_tint;
        color.shades_of_gray_confidence = estimate.shades_of_gray_confidence;
    }

    if estimate.gray_edge_cct > 0 && estimate.gray_edge_confidence > color.gray_edge_confidence {
        color.gray_edge_cct = estimate.gray_edge_cct;
        color.gray_edge_tint = estimate.gray_edge_tint;
        color.gray_edge_confidence = estimate.gray_edge_confidence;
    }

    if estimate.neutral_patch_cct > 0
        && estimate.neutral_patch_confidence > color.neutral_patch_confidence
    {
        color.neutral_patch_cct = estimate.neutral_patch_cct;
        color.neutral_patch_tint = estimate.neutral_patch_tint;
        color.neutral_patch_confidence = estimate.neutral_patch_confidence;
        color.neutral_patch_count = estimate.neutral_patch_count;
    }

    if estimate.camera_neutral_cct > 0 {
        color.camera_neutral_cct = estimate.camera_neutral_cct;
        color.camera_neutral_tint = estimate.camera_neutral_tint;
        color.camera_neutral_confidence = estimate.camera_neutral_confidence;
    }
}

pub(crate) fn rgb_sample_luminance_percentile(samples: &[[f32; 3]], percentile: f32) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }

    let mut hist = [0u32; 256];
    for [r, g, b] in samples.iter().copied() {
        let lum = (0.2126 * clean_linear_channel(r)
            + 0.7152 * clean_linear_channel(g)
            + 0.0722 * clean_linear_channel(b))
        .clamp(0.0, 1.0);
        let idx = (lum * 255.0).round() as usize;
        hist[idx.min(255)] += 1;
    }

    let target = ((samples.len() as f32 - 1.0) * percentile.clamp(0.0, 1.0)).round() as u32;
    let mut seen = 0u32;
    for (idx, count) in hist.iter().enumerate() {
        seen += count;
        if seen > target {
            return idx as f32 / 255.0;
        }
    }
    1.0
}

pub(crate) fn compute_gray_edge_estimate(grid: &RgbSampleGrid, linear: bool) -> (u32, f32, f32) {
    if grid.width < 2
        || grid.height < 2
        || grid.pixels.len() < grid.width.saturating_mul(grid.height)
    {
        return (0, 0.0, 0.0);
    }

    let mut sum = [0.0f32; 3];
    let mut edge_count = 0.0f32;
    let mut edge_energy = 0.0f32;

    for y in 0..grid.height {
        for x in 0..grid.width {
            let idx = y * grid.width + x;
            let current = grid.pixels[idx];
            if x + 1 < grid.width {
                accumulate_gray_edge(
                    current,
                    grid.pixels[idx + 1],
                    &mut sum,
                    &mut edge_count,
                    &mut edge_energy,
                );
            }
            if y + 1 < grid.height {
                accumulate_gray_edge(
                    current,
                    grid.pixels[idx + grid.width],
                    &mut sum,
                    &mut edge_count,
                    &mut edge_energy,
                );
            }
        }
    }

    if edge_count < 32.0 || edge_energy <= 1e-6 {
        return (0, 0.0, 0.0);
    }

    let inv_p = 1.0 / 6.0;
    let r = (sum[0] / edge_count).powf(inv_p).clamp(0.0, 1.0);
    let g = (sum[1] / edge_count).powf(inv_p).clamp(0.0, 1.0);
    let b = (sum[2] / edge_count).powf(inv_p).clamp(0.0, 1.0);
    let cct = if linear {
        estimate_cct_from_linear_rgb(r, g, b)
    } else {
        estimate_cct_from_avg_rgb(r, g, b)
    };
    if cct == 0 {
        return (0, 0.0, 0.0);
    }

    let tint = wb_math::rgb_tint_estimate(r, g, b);
    let coverage =
        (edge_count / (grid.width.saturating_mul(grid.height) as f32).max(1.0)).clamp(0.0, 1.0);
    let confidence = (0.20 + coverage * 0.25 + (edge_energy / edge_count * 24.0).clamp(0.0, 0.35))
        .clamp(0.0, 0.72);

    (cct, tint, confidence)
}

pub(crate) fn accumulate_gray_edge(
    a: [f32; 3],
    b: [f32; 3],
    sum: &mut [f32; 3],
    edge_count: &mut f32,
    edge_energy: &mut f32,
) {
    let max_a = a[0].max(a[1].max(a[2]));
    let max_b = b[0].max(b[1].max(b[2]));
    let min_a = a[0].min(a[1].min(a[2]));
    let min_b = b[0].min(b[1].min(b[2]));
    if max_a >= RAW_LINEAR_CLIP_THRESHOLD
        || max_b >= RAW_LINEAR_CLIP_THRESHOLD
        || min_a <= RAW_LINEAR_DARK_THRESHOLD
        || min_b <= RAW_LINEAR_DARK_THRESHOLD
    {
        return;
    }

    let dr = (a[0] - b[0]).abs();
    let dg = (a[1] - b[1]).abs();
    let db = (a[2] - b[2]).abs();
    let energy = dr + dg + db;
    if energy < RAW_LINEAR_EDGE_MIN_ENERGY {
        return;
    }

    sum[0] += dr.powi(6);
    sum[1] += dg.powi(6);
    sum[2] += db.powi(6);
    *edge_count += 1.0;
    *edge_energy += energy;
}

pub(crate) fn rgb_grid_from_u8_pixels(
    pixels: &[u8],
    width: usize,
    height: usize,
    max_dimension: usize,
) -> RgbSampleGrid {
    if width == 0 || height == 0 || pixels.len() < width.saturating_mul(height).saturating_mul(3) {
        return RgbSampleGrid {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
    }

    let step = (width.max(height) / max_dimension.max(1)).max(1);
    let grid_width = width.div_ceil(step);
    let grid_height = height.div_ceil(step);
    let mut grid = RgbSampleGrid {
        width: grid_width,
        height: grid_height,
        pixels: Vec::with_capacity(grid_width.saturating_mul(grid_height)),
    };

    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let idx = y * width + x;
            let (r, g, b) = pixel_rgb01(pixels, idx);
            grid.pixels.push([r, g, b]);
        }
    }

    grid
}

pub(crate) fn raw_linear_neutral_score(
    r: f32,
    g: f32,
    b: f32,
    luminance: f32,
    saturation: f32,
    bright_floor: f32,
) -> Option<(f32, f32)> {
    let max_c = r.max(g.max(b));
    let min_c = r.min(g.min(b));
    if max_c >= RAW_LINEAR_CLIP_THRESHOLD
        || min_c <= RAW_LINEAR_DARK_THRESHOLD
        || luminance < bright_floor
    {
        return None;
    }
    if saturation > RAW_LINEAR_SATURATION_THRESHOLD {
        return None;
    }

    let sum = r + g + b + 1e-9;
    let rn = r / sum;
    let gn = g / sum;
    let bn = b / sum;
    let delta =
        ((rn - (1.0 / 3.0)).powi(2) + (gn - (1.0 / 3.0)).powi(2) + (bn - (1.0 / 3.0)).powi(2))
            .sqrt();
    if delta > RAW_LINEAR_NEUTRAL_DELTA_THRESHOLD {
        return None;
    }

    let hue = rgb_hue_degrees(r, g, b);
    if is_raw_linear_skin_hue(hue, saturation)
        || is_foliage_like(hue, saturation, r, g, b)
        || is_blue_sky_like(hue, saturation, r, g, b)
    {
        return None;
    }

    let weight = 1.0 / (delta + 0.003);
    Some((delta, weight))
}

pub(crate) fn is_raw_linear_skin_hue(hue: f32, saturation: f32) -> bool {
    saturation > 0.08 && ((0.0..=40.0).contains(&hue) || (340.0..=360.0).contains(&hue))
}

pub(crate) fn rgb_hue_degrees(r: f32, g: f32, b: f32) -> f32 {
    let max_c = r.max(g.max(b));
    let min_c = r.min(g.min(b));
    let delta = max_c - min_c;
    if delta <= 1e-6 {
        return 0.0;
    }

    let hue = if (max_c - r).abs() <= f32::EPSILON {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max_c - g).abs() <= f32::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    (hue + 360.0) % 360.0
}

#[cfg(test)]
#[path = "wb_color_as_shot_neutral_tests.rs"]
mod as_shot_neutral_tests;

#[cfg(test)]
#[path = "wb_color_d50_adapt_tests.rs"]
mod d50_adapt_tests;
