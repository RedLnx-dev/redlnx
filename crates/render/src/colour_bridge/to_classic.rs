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
// Classic as a solve target: the 24 HSL sliders, whole numbers within
// -100..+100, band by band hue, saturation, luminance.

use redlnx_common::{DevelopSettings, HSLAdjustments, HSLChannel};

use super::fit::Space;

const COUNT: usize = 24;

fn channels_mut(hsl: &mut HSLAdjustments) -> [&mut HSLChannel; 8] {
    [
        &mut hsl.red,
        &mut hsl.orange,
        &mut hsl.yellow,
        &mut hsl.green,
        &mut hsl.aqua,
        &mut hsl.blue,
        &mut hsl.purple,
        &mut hsl.magenta,
    ]
}

fn read(develop: &DevelopSettings) -> Vec<f32> {
    crate::operators::colour::hsl::channels(&develop.hsl)
        .iter()
        .flat_map(|c| [c.hue, c.saturation, c.luminance])
        .map(|v| v as f32)
        .collect()
}

fn write(develop: &mut DevelopSettings, values: &[f32]) -> Vec<f32> {
    let whole = |v: f32| {
        if v.is_finite() {
            v.round().clamp(-100.0, 100.0) as i32
        } else {
            0
        }
    };
    for (channel, v) in channels_mut(&mut develop.hsl)
        .into_iter()
        .zip(values.chunks(3))
    {
        channel.hue = whole(v[0]);
        channel.saturation = whole(v[1]);
        channel.luminance = whole(v[2]);
    }
    read(develop)
}

pub(super) fn space(develop: &DevelopSettings) -> Space<'static> {
    Space {
        start: read(develop),
        step: vec![1.0; COUNT],
        whole: vec![true; COUNT],
        late: vec![false; COUNT],
        write: &write,
    }
}
