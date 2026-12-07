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
// The six Calibration primaries as solve values, in the order red hue, red
// saturation, green hue, green saturation, blue hue, blue saturation, within
// their -100..+100 travel. The struct mirrors them in `primaries`, as the
// sidecar reader fills both.

use redlnx_common::{CameraCalibration, DevelopSettings};

use super::fit::Space;

pub(super) const COUNT: usize = 6;

fn read(calibration: &CameraCalibration) -> Vec<f32> {
    vec![
        calibration.red_hue,
        calibration.red_saturation,
        calibration.green_hue,
        calibration.green_saturation,
        calibration.blue_hue,
        calibration.blue_saturation,
    ]
}

/// Stores the sliders within their travel.
pub(super) fn write(calibration: &mut CameraCalibration, values: &[f32]) {
    let v: [f32; COUNT] = std::array::from_fn(|i| {
        if values[i].is_finite() {
            values[i].clamp(-100.0, 100.0)
        } else {
            0.0
        }
    });
    calibration.red_hue = v[0];
    calibration.red_saturation = v[1];
    calibration.green_hue = v[2];
    calibration.green_saturation = v[3];
    calibration.blue_hue = v[4];
    calibration.blue_saturation = v[5];
    let mirror = &mut calibration.primaries;
    mirror.red_hue = v[0];
    mirror.red_saturation = v[1];
    mirror.green_hue = v[2];
    mirror.green_saturation = v[3];
    mirror.blue_hue = v[4];
    mirror.blue_saturation = v[5];
}

/// Whether the primaries move a colour, as the operator reads them.
pub(super) fn active(calibration: &CameraCalibration) -> bool {
    let mut primaries_only = *calibration;
    primaries_only.shadows.tint = 0.0;
    !crate::operators::colour::calibration::is_identity(&primaries_only)
}

fn write_develop(develop: &mut DevelopSettings, values: &[f32]) -> Vec<f32> {
    write(&mut develop.calibration, values);
    read(&develop.calibration)
}

/// The primaries alone as a solve target.
pub(super) fn space(develop: &DevelopSettings) -> Space<'static> {
    Space {
        start: read(&develop.calibration),
        step: vec![1.0; COUNT],
        whole: vec![false; COUNT],
        // A primary reaches every colour.
        late: vec![true; COUNT],
        write: &write_develop,
    }
}
