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

//! Robust roll extraction from GeoCalib up-vector fields.
//!
//! Field semantics follow cvg/GeoCalib (Apache-2.0); this is an original
//! weighted circular fit and does not port the upstream LM optimizer.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GravityEstimate {
    pub correction_degrees: f32,
    pub inliers: usize,
    pub mean_confidence: f32,
}

#[derive(Clone, Copy)]
struct Sample {
    angle: f32,
    confidence: f32,
    weight: f32,
}

pub fn fit_roll(
    up: &[[f32; 2]],
    confidence: &[f32],
    width: usize,
    height: usize,
) -> Option<GravityEstimate> {
    if width < 4 || height < 4 || up.len() != width * height || confidence.len() != up.len() {
        return None;
    }
    let mut samples = Vec::with_capacity(up.len());
    for y in 0..height {
        let ny = 2.0 * ((y as f32 + 0.5) / height as f32 - 0.5);
        if ny.abs() > 0.8 {
            continue;
        }
        for x in 0..width {
            let nx = 2.0 * ((x as f32 + 0.5) / width as f32 - 0.5);
            if nx.abs() > 0.8 {
                continue;
            }
            let index = y * width + x;
            let [up_x, up_y] = up[index];
            let confidence = confidence[index].clamp(0.0, 1.0);
            if confidence < 0.05 || !up_x.is_finite() || !up_y.is_finite() {
                continue;
            }
            let norm = up_x.hypot(up_y);
            if norm < 0.5 {
                continue;
            }
            samples.push(Sample {
                angle: (-up_x).atan2(-up_y),
                confidence,
                weight: confidence,
            });
        }
    }
    if samples.len() < 16 {
        return None;
    }

    let mut fit = circular_mean(&samples)?;
    for _ in 0..2 {
        let mut residuals = samples
            .iter()
            .filter(|sample| sample.weight > 0.0)
            .map(|sample| (wrap_angle(sample.angle - fit).abs(), sample.weight))
            .collect::<Vec<_>>();
        let scale = weighted_median(&mut residuals)?;
        let cutoff = (3.0 * scale).max(5.0_f32.to_radians());
        for sample in &mut samples {
            let residual = wrap_angle(sample.angle - fit).abs();
            sample.weight = if residual <= cutoff {
                sample.confidence
            } else {
                0.0
            };
        }
        fit = circular_mean(&samples)?;
    }
    let inliers = samples.iter().filter(|sample| sample.weight > 0.0).count();
    if inliers < 16 || inliers * 2 < samples.len() {
        return None;
    }
    let confidence_sum: f32 = samples
        .iter()
        .filter(|sample| sample.weight > 0.0)
        .map(|sample| sample.confidence)
        .sum();
    Some(GravityEstimate {
        correction_degrees: -fit.to_degrees(),
        inliers,
        mean_confidence: confidence_sum / inliers as f32,
    })
}

fn circular_mean(samples: &[Sample]) -> Option<f32> {
    let (sin_sum, cos_sum, weight_sum) = samples.iter().fold(
        (0.0_f32, 0.0_f32, 0.0_f32),
        |(sin_sum, cos_sum, weight_sum), sample| {
            (
                sin_sum + sample.weight * sample.angle.sin(),
                cos_sum + sample.weight * sample.angle.cos(),
                weight_sum + sample.weight,
            )
        },
    );
    (weight_sum > 0.0 && (sin_sum != 0.0 || cos_sum != 0.0)).then(|| sin_sum.atan2(cos_sum))
}

fn weighted_median(values: &mut [(f32, f32)]) -> Option<f32> {
    values.sort_unstable_by(|left, right| left.0.total_cmp(&right.0));
    let total: f32 = values.iter().map(|(_, weight)| weight).sum();
    if total <= 0.0 {
        return None;
    }
    let mut cumulative = 0.0;
    for (value, weight) in values {
        cumulative += *weight;
        if cumulative >= total * 0.5 {
            return Some(*value);
        }
    }
    None
}

fn wrap_angle(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(2.0 * std::f32::consts::PI) - std::f32::consts::PI
}
