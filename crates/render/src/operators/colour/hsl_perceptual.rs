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
// Derived from darktable colorequal.c, Copyright (C) darktable developers,
// GPL-3.0-or-later. See NOTICE.
//
// The Perceptual colour mode: darktable's colour equalizer as upstream computes
// it, run by the pixel math of `hsl_equalizer` with its `perceptual` switch.
// Eight nodes every 45 degrees of UCS hue from 20, carried round the wheel by
// upstream's periodic radial-basis fit; Hue in degrees, Saturation and
// Brightness in percent, node values 1 +- 1. The develop renders it after the
// Classic HSL, whatever the colour mode.

use std::f32::consts::PI;

use redlnx_common::HslPerceptual;

use super::hsl_equalizer::{self, LUT_SIZE, Plan};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

pub fn is_identity(params: &HslPerceptual) -> bool {
    params.bands().iter().all(|band| {
        [band.hue, band.saturation, band.brightness]
            .iter()
            .all(|value| !value.is_finite() || *value == 0.0)
    })
}

fn rbf(angle: f32) -> f32 {
    (0..6)
        .map(|l| {
            let l = l as f32;
            (-l * l / PI).exp() * (l * angle.abs()).cos()
        })
        .sum::<f32>()
        .exp()
}

/// The nodes carried round the wheel by the same normal equations and
/// Cholesky solve as upstream's `pseudo_solve`.
fn interpolate(nodes: [f32; 8], clip: bool) -> [f32; LUT_SIZE] {
    let angles: [f32; 8] = std::array::from_fn(|i| (i as f32 * 45.0 + 20.0) * PI / 180.0);
    let a: [[f32; 8]; 8] =
        std::array::from_fn(|i| std::array::from_fn(|j| rbf(angles[i] - angles[j])));
    let mut l = [[0.0_f32; 8]; 8];
    let mut y = [0.0_f32; 8];
    for i in 0..8 {
        y[i] = (0..8).map(|k| a[k][i] * nodes[k]).sum();
        for j in 0..=i {
            let value: f32 = (0..8).map(|k| a[k][i] * a[k][j]).sum();
            let residual = value - (0..j).map(|k| l[i][k] * l[j][k]).sum::<f32>();
            l[i][j] = if i == j {
                residual.sqrt()
            } else {
                residual / l[j][j]
            };
        }
    }
    for i in 0..8 {
        for k in 0..i {
            y[i] -= l[i][k] * y[k];
        }
        y[i] /= l[i][i];
    }
    for i in (0..8).rev() {
        for k in (i + 1..8).rev() {
            y[i] -= l[k][i] * y[k];
        }
        y[i] /= l[i][i];
    }
    std::array::from_fn(|i| {
        let hue = (i as f32 * 360.0 / LUT_SIZE as f32) * PI / 180.0 - PI;
        let value: f32 = (0..8).map(|k| y[k] * rbf(hue - angles[k])).sum();
        if clip { value.max(0.0) } else { value }
    })
}

/// The plan of the Perceptual set; `after_exposure` gives it the Exposure the
/// tone stage applies later, which it reads as upstream reads its input.
pub(crate) fn plan(params: &HslPerceptual, scale: DetailScale) -> Plan {
    let bands = params.bands();
    let bound = |value: f32, limit: f32| {
        if value.is_finite() {
            value.clamp(-limit, limit)
        } else {
            0.0
        }
    };
    let percent = |value: f32| bound(value, 100.0) / 100.0;
    let hue = interpolate(
        std::array::from_fn(|i| bound(bands[i].hue, 180.0).to_radians()),
        false,
    );
    let saturation = interpolate(
        std::array::from_fn(|i| 1.0 + percent(bands[i].saturation)),
        true,
    );
    let brightness: [f32; 8] = std::array::from_fn(|i| 1.0 + percent(bands[i].brightness));
    let max_brightness = brightness.into_iter().fold(1.0_f32, f32::max);
    let brightness = interpolate(brightness, true);
    let gamut = hsl_equalizer::gamut_lut();
    Plan {
        lut: (0..LUT_SIZE)
            .map(|i| [hue[i], saturation[i], brightness[i], gamut[i]])
            .collect(),
        scale: scale.factor(),
        max_brightness,
        desaturate_all: bands
            .iter()
            .all(|band| bound(band.saturation, 100.0) <= -100.0),
        exposure_gain: 1.0,
        perceptual: true,
    }
}

/// `exposure_ev` is the Exposure slider, which the tone stage applies later.
/// Cancellation can leave a partial work buffer; the caller must discard it.
pub(crate) fn apply_scaled_cancellable(
    image: &mut LinearImage,
    params: &HslPerceptual,
    scale: DetailScale,
    exposure_ev: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) {
    if is_identity(params) {
        return;
    }
    let plan = plan(params, scale).after_exposure(exposure_ev);
    let _ = hsl_equalizer::apply_cancellable(image, &plan, should_abort);
}
