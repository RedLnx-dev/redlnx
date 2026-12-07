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
// Colorist as a solve target: per colour hue, saturation, density and range,
// then the global saturation and Depth, bounded as the operator bounds them.
// The skin control stays as the target set has it: it says where the effect
// goes, not what it is.

use redlnx_common::DevelopSettings;

use super::fit::Space;
use crate::operators::colour::colorist;

fn read(develop: &DevelopSettings) -> Vec<f32> {
    let settings = &develop.colorist;
    let mut values: Vec<f32> = settings
        .colours()
        .iter()
        .flat_map(|c| [c.hue, c.saturation, c.density, c.range])
        .collect();
    values.extend([settings.saturation, settings.depth]);
    values
}

fn write(develop: &mut DevelopSettings, values: &[f32]) -> Vec<f32> {
    let settings = &mut develop.colorist;
    for (colour, v) in settings.colours_mut().into_iter().zip(values.chunks(4)) {
        colour.hue = v[0];
        colour.saturation = v[1];
        colour.density = v[2];
        colour.range = v[3];
    }
    settings.saturation = values[24];
    settings.depth = values[25];
    *settings = colorist::sanitized(settings);
    read(develop)
}

pub(super) fn space(develop: &DevelopSettings) -> Space<'static> {
    let start = read(develop);
    Space {
        step: vec![1.0; start.len()],
        whole: vec![false; start.len()],
        // Range, then the global Saturation and Depth.
        late: (0..start.len()).map(|i| i % 4 == 3 || i >= 24).collect(),
        start,
        write: &write,
    }
}
