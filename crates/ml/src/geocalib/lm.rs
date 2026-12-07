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

//! Pinhole LM from cvg/GeoCalib, revision 97b8968e7798a66bf04fcf791fb535624241bda7.
//! Apache-2.0, Copyright 2024 GeoCalib authors; see NOTICE.
//! Gravity has two degrees of freedom (roll/pitch), updated on the upstream
//! spherical manifold; the third parameter is log focal length in field pixels.

use super::PerspectiveFields;
use rayon::prelude::*;

#[derive(Debug, Clone, Copy)]
pub struct Calibration {
    pub roll_degrees: f64,
    pub pitch_degrees: f64,
    pub focal_pixels: f64,
    pub iterations: usize,
}

impl Calibration {
    /// Unit up vector in the field camera frame (x right, y down, z forward).
    pub fn up(&self) -> [f64; 3] {
        let (roll, pitch) = (
            self.roll_degrees.to_radians(),
            self.pitch_degrees.to_radians(),
        );
        [
            -roll.sin() * pitch.cos(),
            -roll.cos() * pitch.cos(),
            pitch.sin(),
        ]
    }
}

/// Convert a 35 mm equivalent focal length to the resized, pre-crop field's
/// pixel units.
pub fn focal_prior(equivalent_35mm: f64, width: u32, height: u32) -> Option<f64> {
    if width == 0 || height == 0 || !equivalent_35mm.is_finite() || equivalent_35mm <= 0.0 {
        return None;
    }
    let scale = super::SHORT_EDGE as f64 / width.min(height) as f64;
    Some(equivalent_35mm * (width as f64).hypot(height as f64) * scale / 36.0_f64.hypot(24.0))
}

/// Fit all perspective fields. As upstream, a focal prior fixes that parameter.
/// Invalid fields, a singular system, or exhaustion of 30 steps return no solution.
pub fn solve(fields: &PerspectiveFields, prior_focal: Option<f64>) -> Option<Calibration> {
    let pixels = fields.width.checked_mul(fields.height)?;
    if fields.width < 4
        || fields.height < 4
        || fields.up.len() != pixels
        || fields.latitude.len() != pixels
        || fields.up_confidence.len() != pixels
        || fields.latitude_confidence.len() != pixels
        || prior_focal.is_some_and(|f| !f.is_finite() || f <= 0.0)
        || (0..pixels).any(|i| {
            fields.up[i].iter().any(|v| !v.is_finite())
                || !fields.latitude[i].is_finite()
                || !fields.up_confidence[i].is_finite()
                || fields.up_confidence[i] < 0.0
                || !fields.latitude_confidence[i].is_finite()
                || fields.latitude_confidence[i] < 0.0
        })
    {
        return None;
    }
    let dims = if prior_focal.is_some() { 2 } else { 3 };
    let mut gravity = [0.0, -1.0, 0.0];
    let mut focal = prior_focal.unwrap_or(0.7 * fields.width.max(fields.height) as f64);
    let mut lambda = 0.1;
    let mut system = accumulate(fields, gravity, focal)?;
    for iteration in 1..=30 {
        let delta = cholesky_step(&system, dims, lambda)?;
        gravity = update_gravity(gravity, [delta[0], delta[1]])?;
        // Same 5..150 degree vertical FOV bounds as BaseCamera.update_focal.
        focal = (focal.ln() + delta[2]).exp().clamp(
            fields.height as f64 / (2.0 * 75.0_f64.to_radians().tan()),
            fields.height as f64 / (2.0 * 2.5_f64.to_radians().tan()),
        );
        let next = accumulate(fields, gravity, focal)?;
        lambda = (lambda * if next.cost > system.cost { 10.0 } else { 0.1 }).clamp(1e-6, 1e2);
        // Upstream compares mean robust costs, not sums or the parameter step.
        if (next.cost - system.cost).abs() <= 1e-8 + 1e-8 * system.cost.abs() {
            return Some(Calibration {
                roll_degrees: (-gravity[0]).atan2(-gravity[1]).to_degrees(),
                pitch_degrees: gravity[2].clamp(-1.0, 1.0).asin().to_degrees(),
                focal_pixels: focal,
                iterations: iteration,
            });
        }
        system = next;
    }
    None
}

#[derive(Default)]
struct System {
    cost: f64,
    gradient: [f64; 3],
    hessian: [[f64; 3]; 3],
}

impl System {
    fn residual(&mut self, residual: &[f64], jacobian: &[[f64; 3]], confidence: f64) {
        let squared = residual.iter().map(|v| v * v).sum::<f64>();
        let (cost, weight) = if squared <= 1e-4 {
            (squared, 1.0)
        } else {
            let scaled_norm = (squared / 1e-4 + 1e-8).sqrt();
            (
                (2.0 * scaled_norm - 1.0) * 1e-4,
                (1.0 / scaled_norm).max(f32::EPSILON as f64),
            )
        };
        self.cost += confidence * cost;
        for (r, j) in residual.iter().zip(jacobian) {
            for a in 0..3 {
                self.gradient[a] += confidence * weight * j[a] * r;
                for b in 0..3 {
                    self.hessian[a][b] += confidence * weight * j[a] * j[b];
                }
            }
        }
    }
}

fn accumulate(fields: &PerspectiveFields, g: [f64; 3], focal: f64) -> Option<System> {
    let basis = householder(g)?;
    let mut system = (0..fields.height)
        .into_par_iter()
        .map(|y| {
            let mut row = System::default();
            for x in 0..fields.width {
                let i = y * fields.width + x;
                let uv = [
                    (x as f64 - fields.width as f64 / 2.0) / focal,
                    (y as f64 - fields.height as f64 / 2.0) / focal,
                ];
                let projected = [g[0] - g[2] * uv[0], g[1] - g[2] * uv[1]];
                let norm = projected[0].hypot(projected[1]).max(1e-12);
                let up = projected.map(|v| v / norm);
                let mut j_up = [[0.0; 3]; 2];
                for parameter in 0..3 {
                    let derivative = if parameter < 2 {
                        [
                            basis[0][parameter] - uv[0] * basis[2][parameter],
                            basis[1][parameter] - uv[1] * basis[2][parameter],
                        ]
                    } else {
                        [g[2] * uv[0], g[2] * uv[1]]
                    };
                    let along = up[0] * derivative[0] + up[1] * derivative[1];
                    for axis in 0..2 {
                        j_up[axis][parameter] = (derivative[axis] - up[axis] * along) / norm;
                    }
                }
                row.residual(
                    &[
                        fields.up[i][0] as f64 - up[0],
                        fields.up[i][1] as f64 - up[1],
                    ],
                    &j_up,
                    fields.up_confidence[i] as f64,
                );
                let ray_norm = (uv[0] * uv[0] + uv[1] * uv[1] + 1.0).sqrt();
                let latitude = (g[0] * uv[0] + g[1] * uv[1] + g[2]) / ray_norm;
                let mut j_lat = [0.0; 3];
                for parameter in 0..2 {
                    j_lat[parameter] = (uv[0] * basis[0][parameter]
                        + uv[1] * basis[1][parameter]
                        + basis[2][parameter])
                        / ray_norm;
                }
                j_lat[2] = -(g[0] * uv[0] + g[1] * uv[1]) / ray_norm
                    + latitude * (uv[0] * uv[0] + uv[1] * uv[1]) / (ray_norm * ray_norm);
                row.residual(
                    &[(fields.latitude[i] as f64).sin() - latitude.clamp(-1.0 + 1e-6, 1.0 - 1e-6)],
                    &[j_lat],
                    fields.latitude_confidence[i] as f64,
                );
            }
            row
        })
        .reduce(System::default, |mut a, b| {
            a.cost += b.cost;
            for i in 0..3 {
                a.gradient[i] += b.gradient[i];
                for j in 0..3 {
                    a.hessian[i][j] += b.hessian[i][j];
                }
            }
            a
        });
    system.cost /= (fields.width * fields.height) as f64;
    (system.cost.is_finite()
        && system.gradient.iter().all(|v| v.is_finite())
        && system.hessian.iter().flatten().all(|v| v.is_finite()))
    .then_some(system)
}

fn householder(g: [f64; 3]) -> Option<[[f64; 3]; 3]> {
    let sigma = g[0] * g[0] + g[1] * g[1];
    // The chart at a pole cannot identify roll.
    if sigma < 1e-7 {
        return None;
    }
    let pivot = if g[2] < 0.0 {
        g[2] - 1.0
    } else {
        -sigma / (g[2] + 1.0)
    };
    let beta = 2.0 * pivot * pivot / (sigma + pivot * pivot);
    let v = [g[0] / pivot, g[1] / pivot, 1.0];
    Some(std::array::from_fn(|i| {
        std::array::from_fn(|j| f64::from(i == j) - beta * v[i] * v[j])
    }))
}

fn update_gravity(g: [f64; 3], delta: [f64; 2]) -> Option<[f64; 3]> {
    let basis = householder(g)?;
    let norm = delta[0].hypot(delta[1]);
    let sinc = if norm < 1e-7 { 1.0 } else { norm.sin() / norm };
    let exponential = [sinc * delta[0], sinc * delta[1], norm.cos()];
    let mut updated = basis.map(|row| row.iter().zip(exponential).map(|(a, b)| a * b).sum::<f64>());
    let length = updated.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    updated.iter_mut().for_each(|v| *v /= length);
    Some(updated)
}

fn cholesky_step(system: &System, dims: usize, lambda: f64) -> Option<[f64; 3]> {
    let mut lower = [[0.0; 3]; 3];
    for i in 0..dims {
        if system.hessian[i][i] <= 0.0 {
            return None;
        }
        for j in 0..=i {
            let mut value = system.hessian[i][j];
            if i == j {
                value += (lambda * value).max(1e-6);
            }
            value -= lower[i][..j]
                .iter()
                .zip(&lower[j][..j])
                .map(|(a, b)| a * b)
                .sum::<f64>();
            lower[i][j] = if i == j {
                if !value.is_finite() || value <= 0.0 {
                    return None;
                }
                value.sqrt()
            } else {
                value / lower[j][j]
            };
        }
    }
    let mut result = [0.0; 3];
    for i in 0..dims {
        result[i] = (system.gradient[i] - (0..i).map(|j| lower[i][j] * result[j]).sum::<f64>())
            / lower[i][i];
    }
    for i in (0..dims).rev() {
        result[i] =
            (result[i] - (i + 1..dims).map(|j| lower[j][i] * result[j]).sum::<f64>()) / lower[i][i];
    }
    result.iter().all(|v| v.is_finite()).then_some(result)
}
