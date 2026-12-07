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
// RawTherapee false-colour structure (`rawimagesource.cc`, commit 46b92d8e411,
// GPL-3.0-or-later), adapted to unclamped linear Rec.2020 with fixed 3x3 kernels.
use crate::color::{LUMA_B, LUMA_G, LUMA_R};
use crate::pipeline::LinearImage;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct MoireParams {
    pub strength: f32,
    pub luma: [f32; 3],
}
pub fn resolve(strength: f32) -> Option<MoireParams> {
    let strength = (strength / 100.0).clamp(0.0, 1.0);
    (strength > 0.0).then_some(MoireParams {
        strength,
        luma: [LUMA_R, LUMA_G, LUMA_B],
    })
}
pub fn apply(image: &mut LinearImage, p: MoireParams) {
    if image.width == 0 || image.height == 0 {
        return;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let chroma = image
        .pixels
        .par_iter()
        .map(|rgb| {
            let y = luma(*rgb, p.luma);
            [rgb[0] - y, rgb[2] - y]
        })
        .collect::<Vec<_>>();
    let median = (0..w * h)
        .into_par_iter()
        .map(|i| median9(&chroma, w, h, i % w, i / w))
        .collect::<Vec<_>>();
    image
        .pixels
        .par_iter_mut()
        .enumerate()
        .for_each(|(i, rgb)| {
            let c = mean9(&median, w, h, i % w, i / w);
            let source = *rgb;
            let y = luma(source, p.luma);
            let r = y + c[0];
            let b = y + c[1];
            let g = (y - p.luma[0] * r - p.luma[2] * b) / p.luma[1];
            let dst = [r, g, b];
            for channel in 0..3 {
                rgb[channel] = source[channel] + p.strength * (dst[channel] - source[channel]);
            }
        });
}
fn luma(rgb: [f32; 3], c: [f32; 3]) -> f32 {
    c[0] * rgb[0] + c[1] * rgb[1] + c[2] * rgb[2]
}
fn median9(plane: &[[f32; 2]], w: usize, h: usize, x: usize, y: usize) -> [f32; 2] {
    let mut v = [[0.0; 2]; 9];
    let mut n = 0;
    for dy in -1_i32..=1 {
        for dx in -1_i32..=1 {
            let sx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
            let sy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
            v[n] = plane[sy * w + sx];
            n += 1;
        }
    }
    let mut cr = v.map(|x| x[0]);
    let mut cb = v.map(|x| x[1]);
    cr.sort_by(f32::total_cmp);
    cb.sort_by(f32::total_cmp);
    [cr[4], cb[4]]
}
fn mean9(plane: &[[f32; 2]], w: usize, h: usize, x: usize, y: usize) -> [f32; 2] {
    let mut s = [0.0, 0.0];
    for dy in -1_i32..=1 {
        for dx in -1_i32..=1 {
            let sx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
            let sy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
            let v = plane[sy * w + sx];
            s[0] += v[0];
            s[1] += v[1];
        }
    }
    [s[0] / 9.0, s[1] / 9.0]
}
