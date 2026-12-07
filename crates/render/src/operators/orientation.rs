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
// EXIF Orientation tag application. Mirrors the convention in
// `redlnx_core::raw_processor::apply_exif_orientation` so the raster export
// matches what the UI shows for previews. Valid tag values 1..=8 per
// EXIF 2.32; anything else is treated as 1 (no-op).

use rayon::prelude::*;

use crate::pipeline::LinearImage;

/// The tag a render applies once an edit sets the frame orientation
/// (`TransformSettings::orientation`, on the EXIF `tiff:Orientation` scale).
/// `applied` is the tag without one; `presented` is the file tag a decoder
/// already applied (HEIF), so only the difference remains.
pub fn for_edit(applied: Option<u16>, presented: Option<u16>, edit: Option<u16>) -> Option<u16> {
    match edit {
        None => applied,
        Some(edit) => Some(redlnx_common::sensor_geometry::relative_orientation(
            presented.unwrap_or(1),
            edit,
        )),
    }
}

pub fn display_dimensions(width: u32, height: u32, exif_orientation: u16) -> (u32, u32) {
    if matches!(exif_orientation, 5..=8) {
        (height, width)
    } else {
        (width, height)
    }
}

pub fn apply(image: &mut LinearImage, exif_orientation: u16) {
    apply_to_grid(
        &mut image.pixels,
        &mut image.width,
        &mut image.height,
        exif_orientation,
    );
}

pub fn apply_to_grid<T>(
    pixels: &mut Vec<T>,
    width: &mut u32,
    height: &mut u32,
    exif_orientation: u16,
) where
    T: Copy + Default + Send + Sync,
{
    match exif_orientation {
        2 => flip_horizontal(pixels, *width),
        3 => rotate_180(pixels),
        4 => flip_vertical(pixels, *width, *height),
        5 => {
            rotate_90_cw(pixels, width, height);
            flip_horizontal(pixels, *width);
        }
        6 => rotate_90_cw(pixels, width, height),
        7 => {
            rotate_270_cw(pixels, width, height);
            flip_horizontal(pixels, *width);
        }
        8 => rotate_270_cw(pixels, width, height),
        _ => {}
    }
}

pub fn display_to_source_normalized(x: f32, y: f32, exif_orientation: u16) -> (f32, f32) {
    match exif_orientation {
        2 => (1.0 - x, y),
        3 => (1.0 - x, 1.0 - y),
        4 => (x, 1.0 - y),
        5 => (y, x),
        6 => (y, 1.0 - x),
        7 => (1.0 - y, 1.0 - x),
        8 => (1.0 - y, x),
        _ => (x, y),
    }
}

fn flip_horizontal<T: Send>(pixels: &mut [T], width: u32) {
    let w = width as usize;
    pixels.par_chunks_mut(w).for_each(|row| {
        row.reverse();
    });
}

fn flip_vertical<T>(pixels: &mut [T], width: u32, height: u32) {
    let w = width as usize;
    let h = height as usize;
    // Swap rows top<->bottom.
    let row_len = w;
    let half = h / 2;
    for y in 0..half {
        let top = y * row_len;
        let bot = (h - 1 - y) * row_len;
        for x in 0..row_len {
            pixels.swap(top + x, bot + x);
        }
    }
}

fn rotate_180<T>(pixels: &mut [T]) {
    pixels.reverse();
}

fn rotate_90_cw<T>(pixels: &mut Vec<T>, width: &mut u32, height: &mut u32)
where
    T: Copy + Default + Send + Sync,
{
    let w = *width as usize;
    let h = *height as usize;
    let mut rotated = vec![T::default(); w * h];
    rotated
        .par_chunks_mut(h)
        .enumerate()
        .for_each(|(new_y, row)| {
            // After 90 CW: (x, y) -> (h - 1 - y, x); inverse: new(y, x) = old(x, h-1-y).
            // Iterate new_y over old width, new_x over old height.
            for (new_x, slot) in row.iter_mut().enumerate() {
                let old_x = new_y;
                let old_y = h - 1 - new_x;
                *slot = pixels[old_y * w + old_x];
            }
        });
    *width = h as u32;
    *height = w as u32;
    *pixels = rotated;
}

fn rotate_270_cw<T>(pixels: &mut Vec<T>, width: &mut u32, height: &mut u32)
where
    T: Copy + Default + Send + Sync,
{
    let w = *width as usize;
    let h = *height as usize;
    let mut rotated = vec![T::default(); w * h];
    rotated
        .par_chunks_mut(h)
        .enumerate()
        .for_each(|(new_y, row)| {
            // After 270 CW (90 CCW): (x, y) -> (y, w - 1 - x); inverse: new(y, x) = old(w-1-y, x).
            for (new_x, slot) in row.iter_mut().enumerate() {
                let old_x = w - 1 - new_y;
                let old_y = new_x;
                *slot = pixels[old_y * w + old_x];
            }
        });
    *width = h as u32;
    *height = w as u32;
    *pixels = rotated;
}
