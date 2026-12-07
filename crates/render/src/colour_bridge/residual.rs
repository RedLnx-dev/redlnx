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
// How far the converted picture is from the source picture over the samples.

use super::metric::{distance, lab};
use super::samples::{Family, Sample};

/// An effect the target mode has no control for, left active where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Calibration's ShadowTint, a tint of the shadows greys included: the
    /// Colorist keeps every grey still.
    ShadowTint,
}

/// The conversion's error over the samples, in ΔE94 (`metric`).
#[derive(Clone, Debug, PartialEq)]
pub struct Residual {
    /// The target reproduces the source by construction.
    pub exact: bool,
    /// The target set had values of its own: they were the solve's start and
    /// the source folded into them.
    pub combined: bool,
    pub kept: Vec<Kept>,
    /// Over the photo's colours when the solve had them, else the fixed set.
    pub mean: f32,
    pub p95: f32,
    pub max: f32,
    /// 95th percentile per kind of colour, the photo's included.
    pub families: Vec<(Family, f32)>,
    /// Largest channel difference in scene-linear after Exposure, over the
    /// same colours as `mean`.
    pub max_linear: f32,
}

fn percentile(mut values: Vec<f32>, share: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let at = ((values.len() - 1) as f32 * share).round() as usize;
    values[at]
}

impl Residual {
    pub(super) fn measure(source: &[[f32; 3]], converted: &[[f32; 3]], samples: &[Sample]) -> Self {
        let all: Vec<f32> = lab(source)
            .into_iter()
            .zip(lab(converted))
            .map(|(a, b)| distance(a, b))
            .collect();
        let has_photo = samples.iter().any(|sample| sample.family == Family::Photo);
        let counted = |sample: &Sample| !has_photo || sample.family == Family::Photo;
        let distances: Vec<f32> = all
            .iter()
            .zip(samples)
            .filter(|(_, sample)| counted(sample))
            .map(|(&d, _)| d)
            .collect();
        let max_linear = source
            .iter()
            .zip(converted)
            .zip(samples)
            .filter(|(_, sample)| counted(sample))
            .flat_map(|((a, b), _)| (0..3).map(move |c| (a[c] - b[c]).abs()))
            .fold(0.0, f32::max);
        let mut families: Vec<(Family, f32)> = Vec::new();
        for sample in samples {
            if !families.iter().any(|(family, _)| *family == sample.family) {
                families.push((sample.family, 0.0));
            }
        }
        for (family, p95) in &mut families {
            let own = all
                .iter()
                .zip(samples)
                .filter(|(_, sample)| sample.family == *family)
                .map(|(&d, _)| d)
                .collect();
            *p95 = percentile(own, 0.95);
        }
        Self {
            exact: false,
            combined: false,
            kept: Vec::new(),
            mean: distances.iter().sum::<f32>() / distances.len().max(1) as f32,
            p95: percentile(distances.clone(), 0.95),
            max: distances.iter().copied().fold(0.0, f32::max),
            families,
            max_linear,
        }
    }

    pub(super) fn is_finite(&self) -> bool {
        [self.mean, self.p95, self.max, self.max_linear]
            .iter()
            .all(|v| v.is_finite())
    }
}
