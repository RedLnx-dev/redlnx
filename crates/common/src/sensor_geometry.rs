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

//! `crs:` crop and local masks live in the normalized frame of the unrotated
//! sensor image; RedLnx keeps them on the EXIF-oriented canvas. Measured on a
//! real lrcat v13 catalog against its rendered previews: preview aspect
//! matches the sensor-frame crop, and portrait gradients run across the
//! sensor's long axis. Both directions share one remap, so a value read and
//! written back lands where it came from.
//!
//! The same remap turns an edit a quarter turn: the frame orientation is an
//! EXIF tag, and the geometry moves onto the turned canvas with the pixels.

use crate::{AspectRatio, CropSettings, DevelopSettings, Mask, PerspectiveSettings, RetouchPoint};

/// EXIF tag of a clockwise quarter turn of the display.
const TURN_CLOCKWISE: u16 = 6;
/// EXIF tag of a counter-clockwise quarter turn of the display.
const TURN_COUNTER_CLOCKWISE: u16 = 8;

/// A sensor-frame point on the EXIF-oriented canvas.
pub fn sensor_to_oriented(x: f32, y: f32, exif_orientation: u16) -> (f32, f32) {
    match exif_orientation {
        2 => (1.0 - x, y),
        3 => (1.0 - x, 1.0 - y),
        4 => (x, 1.0 - y),
        5 => (y, x),
        6 => (1.0 - y, x),
        7 => (1.0 - y, 1.0 - x),
        8 => (y, 1.0 - x),
        _ => (x, y),
    }
}

/// An oriented-canvas point back in the sensor frame.
pub fn oriented_to_sensor(x: f32, y: f32, exif_orientation: u16) -> (f32, f32) {
    let inverse = match exif_orientation {
        6 => 8,
        8 => 6,
        other => other,
    };
    sensor_to_oriented(x, y, inverse)
}

fn valid_tag(orientation: u16) -> u16 {
    if (1..=8).contains(&orientation) {
        orientation
    } else {
        1
    }
}

/// The tag of orienting by `first`, then orienting that canvas by `then`.
/// The eight tags are a group; corners land on exact 0/1 coordinates.
pub fn compose_orientation(first: u16, then: u16) -> u16 {
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    let landed = corners.map(|(x, y)| {
        let (x, y) = sensor_to_oriented(x, y, valid_tag(first));
        sensor_to_oriented(x, y, valid_tag(then))
    });
    (1..=8)
        .find(|&tag| corners.map(|(x, y)| sensor_to_oriented(x, y, tag)) == landed)
        .unwrap_or(1)
}

/// The tag that orients a canvas already oriented by `from` on to `to`.
pub fn relative_orientation(from: u16, to: u16) -> u16 {
    (1..=8)
        .find(|&tag| compose_orientation(from, tag) == valid_tag(to))
        .unwrap_or(1)
}

/// Turn an edit a quarter turn on the display. The frame orientation steps,
/// and crop, masks, spots and perspective move with the pixels so each stays
/// on its subject. `file_orientation` is the photo's own EXIF tag, the
/// frame of an edit that sets none. A turned edit keeps its tag even once it
/// comes back round, so a sidecar states the frame its geometry is in.
pub fn rotate_quarter_turn(
    adjustments: &mut DevelopSettings,
    file_orientation: Option<u16>,
    clockwise: bool,
) {
    let transform = &adjustments.transform;
    // The flips run right after the orientation: under one mirror the canvas
    // turns the other way for the display to turn as asked.
    let canvas_clockwise = clockwise != (transform.flip_horizontal != transform.flip_vertical);
    let turn = |clockwise: bool| {
        if clockwise {
            TURN_CLOCKWISE
        } else {
            TURN_COUNTER_CLOCKWISE
        }
    };
    let (canvas_turn, display_turn) = (turn(canvas_clockwise), turn(clockwise));
    let current = transform
        .orientation
        .or(file_orientation)
        .map_or(1, valid_tag);
    let next = compose_orientation(current, canvas_turn);
    let on_canvas = |x, y| sensor_to_oriented(x, y, canvas_turn);
    let on_display = |x, y| sensor_to_oriented(x, y, display_turn);

    // Masks and spots sit on the oriented canvas before the flips; crop and
    // perspective after them: those turn with the display.
    for mask in &mut adjustments.masks {
        remap_mask(mask, false, true, &on_canvas);
    }
    let transform = &mut adjustments.transform;
    transform.orientation = Some(next);
    remap_crop(&mut transform.crop, false, &on_display);
    turn_perspective(&mut transform.perspective, clockwise);
    let crop = &mut transform.crop;
    crop.aspect_ratio = turned_ratio(crop.aspect_ratio);
    std::mem::swap(&mut crop.custom_ratio_width, &mut crop.custom_ratio_height);
    let map = |point: &mut RetouchPoint| {
        (point.x, point.y) = on_canvas(point.x, point.y);
    };
    for spot in &mut adjustments.spots {
        map(&mut spot.center);
        map(&mut spot.source_point);
        spot.source_quad.iter_mut().flatten().for_each(map);
        for point in spot.stroke.iter_mut().flat_map(|stroke| &mut stroke.points) {
            (point.x, point.y) = on_canvas(point.x, point.y);
        }
    }
}

/// The perspective homography conjugated by the display turn, in its
/// centred-normalised frame: keystones and offsets trade axes, the aspect
/// stretch flips sign, rotation and scale stay.
fn turn_perspective(perspective: &mut PerspectiveSettings, clockwise: bool) {
    let (vertical, horizontal) = (perspective.vertical, perspective.horizontal);
    let (offset_x, offset_y) = (perspective.offset_x, perspective.offset_y);
    if clockwise {
        (perspective.horizontal, perspective.vertical) = (-vertical, horizontal);
        (perspective.offset_x, perspective.offset_y) = (-offset_y, offset_x);
    } else {
        (perspective.horizontal, perspective.vertical) = (vertical, -horizontal);
        (perspective.offset_x, perspective.offset_y) = (offset_y, -offset_x);
    }
    perspective.aspect = -perspective.aspect;
}

/// The preset a turned crop keeps: a portrait ratio becomes its landscape
/// pair. Presets without a pair stay.
fn turned_ratio(ratio: AspectRatio) -> AspectRatio {
    use AspectRatio::*;
    match ratio {
        Ratio2x3 => Ratio3x2,
        Ratio3x2 => Ratio2x3,
        Ratio4x5 => Ratio5x4,
        Ratio5x4 => Ratio4x5,
        Ratio5x7 => Ratio7x5,
        Ratio7x5 => Ratio5x7,
        Ratio9x16 => Ratio16x9,
        Ratio16x9 => Ratio9x16,
        Ratio3x4 => Ratio4x3,
        Ratio4x3 => Ratio3x4,
        other => other,
    }
}

/// Move crop and positioned masks from the sensor frame onto the oriented
/// canvas. Identity for EXIF 1 or an unknown orientation.
pub fn orient_sensor_geometry(adjustments: &mut DevelopSettings, exif_orientation: u16) {
    remap_geometry(adjustments, exif_orientation, &|x, y| {
        sensor_to_oriented(x, y, exif_orientation)
    });
}

/// The inverse of [`orient_sensor_geometry`], for writing the sensor frame `crs:` uses.
pub fn sensor_frame_geometry(adjustments: &mut DevelopSettings, exif_orientation: u16) {
    remap_geometry(adjustments, exif_orientation, &|x, y| {
        oriented_to_sensor(x, y, exif_orientation)
    });
}

fn remap_geometry(
    adjustments: &mut DevelopSettings,
    exif_orientation: u16,
    map: &dyn Fn(f32, f32) -> (f32, f32),
) {
    if !(2..=8).contains(&exif_orientation) {
        return;
    }
    let mirrored = matches!(exif_orientation, 2 | 4 | 5 | 7);
    let transposed = (5..=8).contains(&exif_orientation);
    remap_crop(&mut adjustments.transform.crop, mirrored, map);
    for mask in &mut adjustments.masks {
        remap_mask(mask, mirrored, transposed, map);
    }
}

fn remap_crop(crop: &mut CropSettings, mirrored: bool, map: &dyn Fn(f32, f32) -> (f32, f32)) {
    let (a, b) = (map(crop.left, crop.top), map(crop.right, crop.bottom));
    (crop.left, crop.right) = (a.0.min(b.0), a.0.max(b.0));
    (crop.top, crop.bottom) = (a.1.min(b.1), a.1.max(b.1));
    if mirrored {
        crop.angle = -crop.angle;
    }
}

fn remap_mask(
    mask: &mut Mask,
    mirrored: bool,
    transposed: bool,
    map: &dyn Fn(f32, f32) -> (f32, f32),
) {
    match mask {
        Mask::Linear(linear) => {
            (linear.start_x, linear.start_y) = map(linear.start_x, linear.start_y);
            (linear.end_x, linear.end_y) = map(linear.end_x, linear.end_y);
            let (dx, dy) = (linear.end_x - linear.start_x, linear.end_y - linear.start_y);
            linear.angle = dy.atan2(dx).to_degrees();
        }
        Mask::Radial(radial) => {
            (radial.center_x, radial.center_y) = map(radial.center_x, radial.center_y);
            if transposed && radial.aspect_ratio > f32::EPSILON {
                radial.aspect_ratio = 1.0 / radial.aspect_ratio;
            }
            if mirrored {
                radial.angle = -radial.angle;
            }
        }
        Mask::Brush(brush) => {
            for point in brush
                .strokes
                .iter_mut()
                .flat_map(|stroke| &mut stroke.points)
            {
                (point.x, point.y) = map(point.x, point.y);
            }
        }
        Mask::Combined(combined) => {
            for component in &mut combined.components {
                remap_mask(component, mirrored, transposed, map);
            }
        }
        Mask::Subject(subject) => {
            if let Some(reference) = &mut subject.people_options.reference {
                if let Some([x, y]) = &mut reference.point {
                    (*x, *y) = map(*x, *y);
                }
                if let Some([left, top, right, bottom]) = &mut reference.bounds {
                    let (a, b) = (map(*left, *top), map(*right, *bottom));
                    (*left, *right) = (a.0.min(b.0), a.0.max(b.0));
                    (*top, *bottom) = (a.1.min(b.1), a.1.max(b.1));
                }
            }
            if let crate::SubjectSelection::Object(prompt) = &mut subject.selection {
                for [x, y] in &mut prompt.points {
                    (*x, *y) = map(*x, *y);
                }
            }
        }
        _ => {}
    }
}
