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

use rawler::{RawImage, RawImageData};
use rayon::prelude::*;

use super::{DngFixVignetteRadial, DngOpcodeKind, DngOpcodeLists, DngWarpRectilinear};

pub(super) fn apply_opcode_list1(raw: &mut RawImage, lists: &DngOpcodeLists) {
    if lists.list1.is_empty() || raw.width == 0 || raw.height == 0 || raw.cpp == 0 {
        return;
    }
    let width = raw.width;
    let height = raw.height;
    let cpp = raw.cpp;
    match &mut raw.data {
        RawImageData::Integer(data) => {
            for opcode in &lists.list1 {
                match &opcode.kind {
                    DngOpcodeKind::GainMap(map) => {
                        apply_gain_map(data, width, height, cpp, map, |value| {
                            value.round().clamp(0.0, u16::MAX as f32) as u16
                        });
                    }
                    DngOpcodeKind::WarpRectilinear(warp) => {
                        apply_warp(data, width, height, cpp, warp, |value| {
                            value.round().clamp(0.0, u16::MAX as f32) as u16
                        });
                    }
                    DngOpcodeKind::FixVignetteRadial(vignette) => {
                        apply_vignette(data, width, height, cpp, vignette, |value| {
                            value.round().clamp(0.0, u16::MAX as f32) as u16
                        });
                    }
                    _ => {}
                }
            }
        }
        RawImageData::Float(data) => {
            for opcode in &lists.list1 {
                match &opcode.kind {
                    DngOpcodeKind::GainMap(map) => {
                        apply_gain_map(data, width, height, cpp, map, |value| {
                            value.clamp(0.0, u16::MAX as f32)
                        });
                    }
                    DngOpcodeKind::WarpRectilinear(warp) => {
                        apply_warp(data, width, height, cpp, warp, |value| {
                            value.clamp(0.0, u16::MAX as f32)
                        });
                    }
                    DngOpcodeKind::FixVignetteRadial(vignette) => {
                        apply_vignette(data, width, height, cpp, vignette, |value| {
                            value.clamp(0.0, u16::MAX as f32)
                        });
                    }
                    _ => {}
                }
            }
        }
    }
}

fn apply_gain_map<T: Copy + Into<f32>>(
    data: &mut [T],
    width: usize,
    height: usize,
    cpp: usize,
    map: &super::DngGainMap,
    convert: impl Fn(f32) -> T,
) {
    let top = map.top.min(height as u32);
    let bottom = map.bottom.min(height as u32);
    let left = map.left.min(width as u32);
    let right = map.right.min(width as u32);
    for y in top..bottom {
        for x in left..right {
            for plane in map.plane..map.plane.saturating_add(map.planes) {
                if plane as usize >= cpp || !map.applies_to(x, y, plane) {
                    continue;
                }
                let index = (y as usize * width + x as usize) * cpp + plane as usize;
                if let Some(value) = data.get_mut(index) {
                    let corrected =
                        (*value).into() * map.gain_at(x, y, width as u32, height as u32, plane);
                    *value = convert(corrected);
                }
            }
        }
    }
}

fn apply_vignette<T>(
    data: &mut [T],
    width: usize,
    height: usize,
    cpp: usize,
    vignette: &DngFixVignetteRadial,
    convert: impl Fn(f32) -> T + Sync,
) where
    T: Copy + Into<f32> + Send + Sync,
{
    data.par_chunks_mut(width * cpp)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..width {
                let gain = vignette.gain_at(x as u32, y as u32, width as u32, height as u32);
                for plane in 0..cpp {
                    let index = x * cpp + plane;
                    row[index] = convert(row[index].into() * gain);
                }
            }
        });
}

fn apply_warp<T>(
    data: &mut [T],
    width: usize,
    height: usize,
    cpp: usize,
    warp: &DngWarpRectilinear,
    convert: impl Fn(f32) -> T + Sync,
) where
    T: Copy + Into<f32> + Send + Sync,
{
    if width == 0 || height == 0 || cpp == 0 {
        return;
    }
    let source = data.to_vec();
    let stride = width * cpp;
    data.par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..width {
                for plane in 0..cpp {
                    let (source_x, source_y) = warp.source_position(
                        x as f64,
                        y as f64,
                        width as u32,
                        height as u32,
                        plane as u32,
                    );
                    let value =
                        sample_plane(&source, width, height, cpp, source_x, source_y, plane);
                    row[x * cpp + plane] = convert(value);
                }
            }
        });
}

fn sample_plane<T: Copy + Into<f32>>(
    source: &[T],
    width: usize,
    height: usize,
    cpp: usize,
    x: f64,
    y: f64,
    plane: usize,
) -> f32 {
    let x = x.clamp(0.0, width.saturating_sub(1) as f64);
    let y = y.clamp(0.0, height.saturating_sub(1) as f64);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = (x - x0 as f64) as f32;
    let ty = (y - y0 as f64) as f32;
    let at = |x: usize, y: usize| source[(y * width + x) * cpp + plane].into();
    let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
    let bottom = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
    top * (1.0 - ty) + bottom * ty
}
