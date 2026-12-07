// File - calibration.rs - `crs:` Calibration (primary Hue/Sat as a matrix on the working primaries, ShadowTint as channel gains)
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
// Algorithm: `crs:` Calibration. The six primary sliders move the working
// primaries, so every colour moves in proportion to how much of that primary it
// holds: one 3x3 matrix on scene-linear Rec.2020, linear in each slider, with
// rows that sum to one (neutrals stay neutral). ShadowTint scales two channels
// down where the pixel is dark. Original RedLnx implementation; the matrices
// and the tint response are measured on reference renders.

use rayon::prelude::*;
use redlnx_common::CameraCalibration;

use crate::color::{LUMA_B, LUMA_G, LUMA_R, mat3_mul_vec3};
use crate::operators::basic::vibrance_saturation::bound_push_to_ap1;
use crate::pipeline::LinearImage;

/// Change of the matrix per full travel of each slider, in order: red hue,
/// red saturation, green hue, green saturation, blue hue, blue saturation.
/// Measured on reference renders: one fit per slider at -100 and +100, which
/// the half-travel renders follow within 0.005 (0.04 for blue hue).
// Fitted coefficients; one lies near pi/8 by chance.
#[allow(clippy::approx_constant)]
const PRIMARY_MATRICES: [[[f32; 3]; 3]; 6] = [
    [
        [0.0639, 0.0224, -0.0862],
        [0.2842, -0.2754, -0.0089],
        [-0.2486, 0.0354, 0.2132],
    ],
    [
        [0.1126, -0.0167, -0.0959],
        [-0.2683, 0.3634, -0.0952],
        [-0.2735, 0.0027, 0.2708],
    ],
    [
        [0.2501, -0.3927, 0.1426],
        [-0.0461, -0.0029, 0.0490],
        [0.0047, 0.2591, -0.2638],
    ],
    [
        [0.3153, -0.2544, -0.0610],
        [-0.0629, 0.1238, -0.0609],
        [-0.0671, -0.2336, 0.3007],
    ],
    [
        [-0.2614, -0.0474, 0.3089],
        [0.0559, 0.4085, -0.4643],
        [-0.0170, 0.0891, -0.0721],
    ],
    [
        [0.3282, 0.0079, -0.3360],
        [-0.0568, 0.4063, -0.3495],
        [-0.0993, 0.1364, -0.0371],
    ],
];

/// ShadowTint at full travel, as the exponent of a channel gain in the deepest
/// shadows: red on either side, and green (magenta side) or blue (green side).
/// Measured on reference renders.
const SHADOW_TINT_RED: f32 = 0.49;
const SHADOW_TINT_OPPOSITE: f32 = 0.79;
/// Scene luminance at which the tint is at half strength; past it the tint
/// falls with the luminance to the power 1.5.
pub(crate) const SHADOW_TINT_KNEE: f32 = 0.08;

/// The panel resolved for the pixel loop and for the GPU uniform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resolved {
    /// Rows of the matrix on linear Rec.2020.
    pub matrix: [[f32; 3]; 3],
    /// Per channel, the exponent of the ShadowTint gain in the deepest shadows.
    pub tint: [f32; 3],
}

/// The seven sliders normalised to [-1, 1]: the six primaries in the order of
/// [`PRIMARY_MATRICES`], then ShadowTint (green negative, magenta positive).
/// The struct's `shadows.hue/saturation` and `primaries` are not read.
fn sliders(cal: &CameraCalibration) -> ([f32; 6], f32) {
    let unit = |value: f32| value.clamp(-100.0, 100.0) / 100.0;
    (
        [
            unit(cal.red_hue),
            unit(cal.red_saturation),
            unit(cal.green_hue),
            unit(cal.green_saturation),
            unit(cal.blue_hue),
            unit(cal.blue_saturation),
        ],
        unit(cal.shadows.tint),
    )
}

/// The identity gate of [`apply`], shared with callers that must know whether
/// this row writes.
pub fn is_identity(cal: &CameraCalibration) -> bool {
    let (primaries, tint) = sliders(cal);
    tint.abs() <= 1e-4 && primaries.iter().all(|value| value.abs() <= 1e-4)
}

/// The matrix and the tint exponents of this panel, or `None` at identity.
pub(crate) fn resolve(cal: &CameraCalibration) -> Option<Resolved> {
    if is_identity(cal) {
        return None;
    }
    let (primaries, tint) = sliders(cal);
    // The measured rows sum to zero within 0.01: the remainder is spread so a
    // neutral pixel comes back neutral to the bit.
    let change = |slider: usize| -> [[f32; 3]; 3] {
        PRIMARY_MATRICES[slider].map(|row| {
            let excess = row.iter().sum::<f32>() / 3.0;
            row.map(|step| primaries[slider] * (step - excess))
        })
    };
    let mut matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // Hue and Saturation of one primary move the same primary, so they
    // compose (the symmetric product of I + hue and I + saturation); the
    // three primaries add. Measured on reference renders that move two
    // sliders of one primary together.
    for primary in 0..3 {
        let (hue, saturation) = (change(2 * primary), change(2 * primary + 1));
        for (row, out) in matrix.iter_mut().enumerate() {
            for (column, value) in out.iter_mut().enumerate() {
                let cross: f32 = (0..3)
                    .map(|k| {
                        hue[row][k] * saturation[k][column] + saturation[row][k] * hue[k][column]
                    })
                    .sum();
                *value += hue[row][column] + saturation[row][column] + cross / 2.0;
            }
        }
    }
    let opposite = tint.abs() * SHADOW_TINT_OPPOSITE;
    let tint = [
        tint.abs() * SHADOW_TINT_RED,
        if tint > 0.0 { opposite } else { 0.0 },
        if tint < 0.0 { opposite } else { 0.0 },
    ];
    Some(Resolved { matrix, tint })
}

/// One pixel: the matrix, the ShadowTint gains weighted by the darkness of the
/// result, and the move eased toward AP1 where it would leave it. Mirrored in
/// `apply_calibration` of `shaders/colour_ops.wgsl`.
pub(crate) fn apply_pixel(pixel: [f32; 3], resolved: &Resolved) -> [f32; 3] {
    let mixed = mat3_mul_vec3(&resolved.matrix, pixel);
    let luminance = (LUMA_R * mixed[0] + LUMA_G * mixed[1] + LUMA_B * mixed[2]).max(0.0);
    let ratio = luminance / SHADOW_TINT_KNEE;
    let weight = 1.0 / (1.0 + ratio * ratio.sqrt());
    let tinted = std::array::from_fn(|c| mixed[c] * (-resolved.tint[c] * weight).exp());
    bound_push_to_ap1(pixel, tinted)
}

/// Apply Calibration on scene-linear Rec.2020.
pub fn apply(image: &mut LinearImage, cal: &CameraCalibration) {
    let Some(resolved) = resolve(cal) else {
        return;
    };
    image
        .pixels
        .par_iter_mut()
        .for_each(|pixel| *pixel = apply_pixel(*pixel, &resolved));
}
