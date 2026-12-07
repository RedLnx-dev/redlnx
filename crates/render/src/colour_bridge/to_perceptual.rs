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
// Perceptual as a solve target: the eight bands' hue (degrees, -180..+180),
// saturation and brightness (percent, -100..+100).

use redlnx_common::DevelopSettings;

use super::fit::Space;

const COUNT: usize = 24;

fn read(develop: &DevelopSettings) -> Vec<f32> {
    develop
        .hsl_perceptual
        .bands()
        .iter()
        .flat_map(|band| [band.hue, band.saturation, band.brightness])
        .collect()
}

fn write(develop: &mut DevelopSettings, values: &[f32]) -> Vec<f32> {
    let bound = |v: f32, limit: f32| {
        if v.is_finite() {
            v.clamp(-limit, limit)
        } else {
            0.0
        }
    };
    for (band, v) in develop
        .hsl_perceptual
        .bands_mut()
        .into_iter()
        .zip(values.chunks(3))
    {
        band.hue = bound(v[0], 180.0);
        band.saturation = bound(v[1], 100.0);
        band.brightness = bound(v[2], 100.0);
    }
    read(develop)
}

pub(super) fn space(develop: &DevelopSettings) -> Space<'static> {
    Space {
        start: read(develop),
        step: vec![1.0; COUNT],
        whole: vec![false; COUNT],
        late: vec![false; COUNT],
        write: &write,
    }
}
