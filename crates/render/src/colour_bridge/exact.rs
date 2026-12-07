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
// The Calibration matrix as Colorist vertices, exact by construction. The
// matrix M is one linear map on linear Rec.2020 that keeps neutrals; the
// Colorist at its default ranges is tetrahedral interpolation of its six
// moved AP1 vertices, black and white fixed. A pixel of a sextant is a
// positive mix of black, white and the sextant's two vertices, so moving each
// vertex v to A M A^-1 v, with A the AP1 conversion the Colorist works in,
// gives A M A^-1 on every pixel: M itself. Both rows then end at the same AP1
// bound from the same input. Each vertex's hue, saturation and density are
// found by Newton's method on the Colorist's own displacement, so a change to
// how the operator moves a vertex is followed here.

use redlnx_common::{CameraCalibration, ColoristSettings};

use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1, mat3_mul_vec3};
use crate::operators::colour::{calibration, colorist};
use crate::operators::pipeline_core::bayer_ca::solve_linear;

/// Newton stops when every channel of the vertex is this close, AP1 units.
const TOLERANCE: f32 = 1e-6;
const MAX_STEPS: usize = 40;

/// Displacement of vertex `index` for the colour's hue, saturation, density.
fn displacement(index: usize, values: [f32; 3]) -> [f32; 3] {
    let mut settings = ColoristSettings::default();
    if let Some(colour) = settings.colours_mut().into_iter().nth(index) {
        [colour.hue, colour.saturation, colour.density] = values;
    }
    colorist::resolve(&settings, 0.0).map_or([0.0; 3], |resolved| resolved.displacement[index])
}

fn vertex(index: usize, target: [f32; 3]) -> Option<[f32; 3]> {
    let mut values = [0.0_f32; 3];
    for _ in 0..MAX_STEPS {
        let current = displacement(index, values);
        let miss: [f32; 3] = std::array::from_fn(|c| current[c] - target[c]);
        if miss.iter().all(|m| m.abs() <= TOLERANCE) {
            return Some(values);
        }
        // Central differences, one column per control.
        let h = 0.05_f32;
        let columns: [[f32; 3]; 3] = std::array::from_fn(|p| {
            let (mut up, mut down) = (values, values);
            up[p] += h;
            down[p] -= h;
            let (a, b) = (displacement(index, up), displacement(index, down));
            std::array::from_fn(|c| (a[c] - b[c]) / (2.0 * h))
        });
        let jacobian = (0..9).map(|i| f64::from(columns[i % 3][i / 3])).collect();
        let step = solve_linear(jacobian, miss.iter().map(|&m| f64::from(-m)).collect(), 3)?;
        values = std::array::from_fn(|p| values[p] + step[p] as f32);
    }
    None
}

/// The Colorist set that renders as `calibration`'s matrix, or `None` when a
/// vertex lies beyond the controls' reach. ShadowTint is not read.
pub(super) fn calibration_as_colorist(calibration: &CameraCalibration) -> Option<ColoristSettings> {
    let mut primaries = *calibration;
    primaries.shadows.tint = 0.0;
    let matrix = calibration::resolve(&primaries)?.matrix;
    let mut settings = ColoristSettings::default();
    for (index, colour) in settings.colours_mut().into_iter().enumerate() {
        let v = colorist::AP1_VERTICES[index];
        let moved = mat3_mul_vec3(
            &LIN_REC2020_TO_AP1,
            mat3_mul_vec3(&matrix, mat3_mul_vec3(&AP1_TO_LIN_REC2020, v)),
        );
        let [hue, saturation, density] = vertex(index, std::array::from_fn(|c| moved[c] - v[c]))?;
        colour.hue = hue;
        colour.saturation = saturation;
        colour.density = density;
    }
    (colorist::sanitized(&settings) == settings).then_some(settings)
}
