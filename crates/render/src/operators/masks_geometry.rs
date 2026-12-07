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
// Geometry resolves once for both execution backends. Pixel kernels consume
// these values without reinterpreting slider units or minimum radii.

use redlnx_common::sensor_geometry::oriented_to_sensor;
use redlnx_common::{LinearMask, RadialMask};

/// The frame the masks row runs on is the un-oriented sensor image; the mask
/// holds its geometry on the EXIF-oriented canvas (`sensor_geometry`).
fn to_sensor(x: f32, y: f32, orientation: Option<u16>) -> (f32, f32) {
    oriented_to_sensor(x, y, orientation.unwrap_or(1))
}

fn transposed(orientation: Option<u16>) -> bool {
    matches!(orientation, Some(5..=8))
}

/// The orientations that flip the frame: a rotation drawn on them turns the
/// other way on the sensor.
fn mirrored(orientation: Option<u16>) -> bool {
    matches!(orientation, Some(2 | 4 | 5 | 7))
}

/// `[cx, cy, ry, rx / ry, ry * (1 - feather), angle]` in pixels and radians:
/// an ellipse whose semi-axes are fractions of the canvas width and height, as
/// the XMP `Left`/`Right` and `Top`/`Bottom` are, so its circle stays a
/// circle on any frame, turned by `angle` (degrees on the displayed frame,
/// clockwise there; on the sensor the same turn, reversed by a mirroring
/// orientation). Kernels turn the offset back by the angle, scale x by the
/// aspect and compare against `ry`.
pub(crate) fn radial(
    width: u32,
    height: u32,
    mask: &RadialMask,
    orientation: Option<u16>,
) -> [f32; 6] {
    let w = width as f32;
    let h = height as f32;
    let aspect = mask.aspect_ratio.max(0.01);
    let (ax, ay) = if aspect >= 1.0 {
        (mask.radius, mask.radius / aspect)
    } else {
        (mask.radius * aspect, mask.radius)
    };
    let (ax, ay) = if transposed(orientation) {
        (ay, ax)
    } else {
        (ax, ay)
    };
    let (cx, cy) = to_sensor(mask.center_x, mask.center_y, orientation);
    let rx = (ax * w).max(1.0);
    let ry = (ay * h).max(1.0);
    [
        cx * w,
        cy * h,
        ry,
        rx / ry,
        ry * (1.0 - mask.feather.clamp(0.0, 1.0)),
        if mirrored(orientation) {
            -mask.angle
        } else {
            mask.angle
        }
        .to_radians(),
    ]
}

/// `[sx, sy, dx, dy, band]` in pixels: full selection at `start`, none past
/// `band` along the unit direction to `end`. `width` is a length in the same
/// per-axis fractions as the points, so the band spans the pixels of the XMP
/// `Full`..`Zero` segment.
pub(crate) fn linear(
    width: u32,
    height: u32,
    mask: &LinearMask,
    orientation: Option<u16>,
) -> [f32; 5] {
    let w = width as f32;
    let h = height as f32;
    let (sx, sy) = to_sensor(mask.start_x, mask.start_y, orientation);
    let (ex, ey) = to_sensor(mask.end_x, mask.end_y, orientation);
    let (sx, sy) = (sx * w, sy * h);
    let (dx, dy) = (ex * w - sx, ey * h - sy);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let fraction = (mask.end_x - mask.start_x).hypot(mask.end_y - mask.start_y);
    let width = mask.width.clamp(0.05, 1.0);
    let band = if fraction > 1e-6 {
        width * len / fraction
    } else {
        width * w.min(h)
    };
    [sx, sy, dx / len, dy / len, band.max(1.0)]
}
