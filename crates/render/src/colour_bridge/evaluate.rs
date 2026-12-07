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
// A develop's colour rows on the sample colours, through the operators' own
// CPU code: the hsl row (Classic set, then Perceptual), calibration, then
// colorist, the order of `op_table`'s chain, where the three rows run back to
// back. Each sample is a flat area: the equalizers' guided filters see no
// edge on a one-pixel frame, which is what they see inside any flat region.

use rayon::prelude::*;
use redlnx_common::DevelopSettings;

use super::samples::Sample;
use crate::operators::colour::hsl_equalizer::{self, Plan};
use crate::operators::colour::{calibration, colorist, hsl, hsl_perceptual};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

/// The colour rows of a develop, resolved once as the render resolves them.
struct Rows {
    equalizers: Vec<Plan>,
    calibration: Option<calibration::Resolved>,
    colorist: Option<colorist::Resolved>,
}

impl Rows {
    fn of(develop: &DevelopSettings) -> Self {
        let scale = DetailScale::NATIVE;
        let equalizers = [
            (!hsl::is_identity(&develop.hsl)).then(|| Plan::new(&develop.hsl, scale)),
            (!hsl_perceptual::is_identity(&develop.hsl_perceptual))
                .then(|| hsl_perceptual::plan(&develop.hsl_perceptual, scale)),
        ]
        .into_iter()
        .flatten()
        .map(|plan| plan.after_exposure(develop.exposure))
        .collect();
        Self {
            equalizers,
            calibration: calibration::resolve(&develop.calibration),
            colorist: colorist::resolve(&develop.colorist, develop.exposure),
        }
    }

    fn apply(&self, pixel: [f32; 3]) -> [f32; 3] {
        let mut pixel = pixel;
        for plan in &self.equalizers {
            let mut frame = LinearImage {
                width: 1,
                height: 1,
                pixels: vec![pixel],
            };
            let _ = hsl_equalizer::apply_cancellable(&mut frame, plan, &|| false);
            pixel = frame.pixels[0];
        }
        if let Some(resolved) = &self.calibration {
            pixel = calibration::apply_pixel(pixel, resolved);
        }
        if let Some(resolved) = &self.colorist {
            pixel = colorist::apply_pixel(pixel, resolved);
        }
        pixel
    }
}

/// Each sample through the develop's colour rows, in scene-linear after
/// Exposure: the rows see the sample before the tone stage's Exposure gain.
pub(super) fn picture(develop: &DevelopSettings, samples: &[Sample]) -> Vec<[f32; 3]> {
    let rows = Rows::of(develop);
    let gain = develop.exposure.exp2();
    samples
        .par_iter()
        .map(|sample| rows.apply(sample.rgb.map(|c| c / gain)).map(|c| c * gain))
        .collect()
}
