// File - white_balance.rs - Basic White Balance (Temperature + Tint), continuous D65-relative chromatic adaptation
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
// Algorithm: White Balance Temperature (Kelvin) + Tint (-150..150)
// (`crs:Temperature` / `crs:Tint`), resolved as the DNG SDK resolves them:
// the pair names a white chromaticity (`redlnx_core::dng_temperature`),
// the body's ColorMatrices turn it into a camera neutral, and the frame is
// re-balanced to that neutral (`redlnx_core::CaptureWhite`) as one 3×3 on the
// decoded working buffer. Frames without camera matrices fall back to a Von
// Kries / CAT16 adaptation in CONE (LMS) space between the two whites — never
// a diagonal in the working primaries, which rotates hue. The cone matrices
// are re-impl'd from darktable src/common/chromatic_adaptation.h (CAT16,
// GPL-3.0+). RedLnx code: AGPL-3.0.
//
// The adaptation is continuous and D65-relative over the whole range (6500 K,
// tint 0 ≈ identity on the neutral base). Tint is a green-magenta offset along
// the isotherm.
//
// X-Trans-safe: one global linear 3×3, no spatial or hue selectivity, so it
// cannot create structure; at extreme Kelvin it scales all chroma uniformly.

use rayon::prelude::*;
use redlnx_core::CaptureWhite;
use redlnx_core::dng_temperature::xy_to_temperature_tint;

use crate::color::{
    BRADFORD_D50_TO_D65, CAT16_LMS_TO_XYZ, XYZ_D65_TO_LIN_REC2020, XYZ_TO_CAT16_LMS,
    cat16_adapt_rgb, illuminant_white_xyz, inv3, mat3_mul_mat3, mat3_mul_vec3,
};
use crate::pipeline::LinearImage;

/// The "As Shot" sentinel (untouched sliders): the operator returns on it as an
/// exact identity, and the GPU chain planner treats the WB row as transparent
/// by the same predicate.
pub(crate) fn is_as_shot(temperature_k: i32, tint: i32) -> bool {
    temperature_k <= 0 && tint == 0
}

/// Decoded XYZ (D50) → working RGB, as `color::build_cam_to_working` lands a
/// capture.
fn working_from_d50() -> [[f32; 3]; 3] {
    mat3_mul_mat3(&XYZ_D65_TO_LIN_REC2020, &BRADFORD_D50_TO_D65)
}

fn chromaticity(xyz: [f32; 3]) -> (f64, f64) {
    let sum = f64::from(xyz[0] + xyz[1] + xyz[2]);
    (f64::from(xyz[0]) / sum, f64::from(xyz[1]) / sum)
}

/// As-shot Kelvin to anchor on: the frame's reading, else a 6500 K baseline.
fn anchor_kelvin(as_shot_cct: f32, warn: impl FnOnce()) -> f32 {
    if as_shot_cct.is_finite() && as_shot_cct > 0.0 {
        as_shot_cct
    } else {
        warn();
        6500.0
    }
}

/// Resolve the sliders into the working-space 3×3 that re-balances the
/// decoded frame. `None` = the As Shot sentinel (exact identity). The single
/// owner of the slider semantics: the CPU operator and the GPU payload use the
/// same matrix.
///
/// With the capture's camera matrices (`capture`) the frame is re-balanced to
/// the camera neutral of the named white, so a
/// surface the camera sees as that neutral comes out grey, and the As Shot
/// reading typed back as Custom is the identity. Without them (rendered
/// sources, matrix-less files) the white is adapted in CAT16 cone space from
/// the named light to the as-shot one.
pub fn resolve_matrix_with_white(
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture: Option<CaptureWhite>,
) -> Option<[[f32; 3]; 3]> {
    if is_as_shot(temperature_k, tint) {
        return None;
    }
    let anchor_k = anchor_kelvin(as_shot_cct, || {
        tracing::warn!(
            slider_k = temperature_k,
            tint,
            capture_white_available = capture.is_some(),
            "white_balance: as-shot CCT estimate unavailable; using 6500K slider baseline"
        )
    });
    // Slider Kelvin: the explicit value when set, else the anchor (As-Shot temp
    // with a tint-only edit → no temperature shift).
    let slider_k = if temperature_k > 0 {
        temperature_k as f32
    } else {
        anchor_k
    };
    let slider_white = illuminant_white_xyz(slider_k, -(tint as f32));
    if let Some(rebalance) = capture.and_then(|c| c.rebalance_d50(chromaticity(slider_white))) {
        let to_working = working_from_d50();
        let from_working = inv3(&to_working)?;
        return Some(mat3_mul_mat3(
            &mat3_mul_mat3(&to_working, &rebalance),
            &from_working,
        ));
    }
    // Higher slider K ⇒ a cooler named light ⇒ a warmer image.
    Some(cat16_adapt_rgb(
        slider_white,
        illuminant_white_xyz(anchor_k, -as_shot_tint),
    ))
}

/// A mask's relative Temp and Tint step (-100..100 each) in mireds and in
/// the Basic panel's tint units: the ends sit where the global sliders would
/// move a daylight frame by about the same amount.
const LOCAL_MIRED_PER_STEP: f32 = 0.5;
const LOCAL_TINT_PER_STEP: f32 = 0.5;

/// A mask's relative Temp and Tint as the Basic panel's own balance: the
/// light they name around D65 is adapted in CAT16 cone space, so a local
/// warm-up or tint reads as the global one does (higher Temp warms, positive
/// Tint adds magenta). `None` when both are at rest. One matrix per mask: the
/// CPU consumer and the GPU payload apply the same one.
pub(crate) fn local_matrix(temperature: f32, tint: f32) -> Option<[[f32; 3]; 3]> {
    if temperature.abs() <= 0.5 && tint.abs() <= 0.5 {
        return None;
    }
    let kelvin = 1.0e6 / (1.0e6 / 6500.0 - temperature * LOCAL_MIRED_PER_STEP);
    Some(cat16_adapt_rgb(
        illuminant_white_xyz(kelvin, -tint * LOCAL_TINT_PER_STEP),
        illuminant_white_xyz(6500.0, 0.0),
    ))
}

/// Apply White Balance. `temperature_k <= 0 && tint == 0` is the "As Shot"
/// sentinel (untouched sliders): identity no-op, the image stays at its native
/// WB. Otherwise see [`resolve_matrix_with_white`]: higher Kelvin warms the
/// image, positive Tint adds magenta, and an XMP `crs:Temperature=3200` on a
/// 5500K-metered frame renders cooler.
pub fn apply(
    image: &mut LinearImage,
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
) {
    apply_with_white(image, temperature_k, tint, as_shot_cct, as_shot_tint, None);
}

pub fn apply_with_white(
    image: &mut LinearImage,
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture: Option<CaptureWhite>,
) {
    // A capture white means a RAW decode, which ends with the compression.
    let under_compression = capture.is_some();
    let Some(m) =
        resolve_matrix_with_white(temperature_k, tint, as_shot_cct, as_shot_tint, capture)
    else {
        return; // As Shot — image stays at its native WB (identity).
    };
    // Full non-diagonal 3×3 (no forced G=1). A RAW's re-balance belongs to the
    // decode, before its closing reference gamut compression, so it runs on the
    // decompressed colour.
    image.pixels.par_iter_mut().for_each(|px| {
        *px = if under_compression {
            use crate::operators::demosaic::{
                reference_gamut_compression, reference_gamut_decompression,
            };
            reference_gamut_compression(mat3_mul_vec3(&m, reference_gamut_decompression(*px)))
        } else {
            mat3_mul_vec3(&m, *px)
        };
    });
}

/// WB eyedropper: the exact inverse of [`apply`] for a neutral sample.
///
/// Given the mean RGB of a picked patch in the PRE-develop base (lin Rec.2020,
/// the buffer [`apply`] runs on), solve the `(temperature_k, tint)` slider pair
/// whose re-balance maps that patch onto the working neutral: with the camera
/// matrices, the white whose camera neutral the patch is (DNG `NeutralToXY`);
/// without them, the CAT16 closed form `lms(slider) ∝ lms(p) · lms(as_shot) /
/// lms(D65)`. Either way the white is read back as slider values. Returns
/// `(kelvin, tint)` clamped to the slider range (2000..50000 K, ±150); callers
/// must check the forward residual to reject unreachable fits. `None` on a
/// degenerate (black / non-finite) sample.
pub fn fit_neutralizing_wb_with_white(
    sample_rgb: [f32; 3],
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture: Option<CaptureWhite>,
) -> Option<(f32, f32)> {
    if sample_rgb.iter().any(|c| !c.is_finite() || *c <= 0.0) {
        return None;
    }
    let (x, y) = match capture {
        Some(capture) => {
            let to_d50 = inv3(&working_from_d50())?;
            capture.white_neutralizing(mat3_mul_vec3(&to_d50, sample_rgb))?
        }
        None => {
            let anchor_k = anchor_kelvin(as_shot_cct, || {});
            let rgb_to_xyz = inv3(&XYZ_D65_TO_LIN_REC2020)?;
            let lms_p = mat3_mul_vec3(&XYZ_TO_CAT16_LMS, mat3_mul_vec3(&rgb_to_xyz, sample_rgb));
            let lms_as = mat3_mul_vec3(
                &XYZ_TO_CAT16_LMS,
                illuminant_white_xyz(anchor_k, -as_shot_tint),
            );
            // Invert the actual working matrix's [1,1,1], including its
            // coefficient precision. A separately rounded D65 xy biases Kelvin.
            let lms_d65 = mat3_mul_vec3(&XYZ_TO_CAT16_LMS, mat3_mul_vec3(&rgb_to_xyz, [1.0; 3]));
            let lms_slider: [f32; 3] =
                std::array::from_fn(|i| lms_p[i] * lms_as[i] / lms_d65[i].max(1e-6));
            if lms_slider.iter().any(|c| !c.is_finite() || *c <= 0.0) {
                return None;
            }
            let xyz = mat3_mul_vec3(&CAT16_LMS_TO_XYZ, lms_slider);
            if xyz.iter().any(|c| !c.is_finite() || *c <= 0.0) {
                return None;
            }
            chromaticity(xyz)
        }
    };
    let (kelvin, tint) = xy_to_temperature_tint(x, y);
    (kelvin.is_finite() && tint.is_finite()).then(|| {
        (
            kelvin.clamp(2000.0, 50000.0) as f32,
            tint.clamp(-150.0, 150.0) as f32,
        )
    })
}

#[cfg(test)]
#[path = "white_balance_tests.rs"]
mod tests;
