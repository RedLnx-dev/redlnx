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
// CIELAB D50 chroma gives darktable's detector its perceptual, primary-independent metric.
// Only the detector crosses D65 -> D50; the working image stays unbounded Rec.2020.
// Squared edge energy and 3x3 growth follow darktable src/iop/defringe.c (GPL-3.0+).

use crate::{filters::gaussian_blur, pipeline::LinearImage};
use rayon::prelude::*;
use std::sync::OnceLock;

pub(crate) fn lab_matrix() -> &'static [[f32; 3]; 3] {
    static MATRIX: OnceLock<[[f32; 3]; 3]> = OnceLock::new();
    MATRIX.get_or_init(|| {
        use crate::color::{BRADFORD_D50_TO_D65, XYZ_D65_TO_LIN_REC2020, inv3, mat3_mul_mat3};
        let mut matrix = mat3_mul_mat3(
            &inv3(&BRADFORD_D50_TO_D65).expect("Bradford is invertible"),
            &inv3(&XYZ_D65_TO_LIN_REC2020).expect("Rec.2020 is invertible"),
        );
        // Normalize by the adapted reference white; rounded D50 constants tint neutral edges.
        for row in &mut matrix {
            let white = row.iter().sum::<f32>();
            for value in row {
                *value /= white;
            }
        }
        matrix
    })
}

pub(super) fn chroma_edges(image: &LinearImage, sigma: f32) -> Vec<f32> {
    let w = image.width as usize;
    let h = image.height as usize;
    let matrix = lab_matrix();
    let (blur_u, blur_v) = {
        let (u, v): (Vec<f32>, Vec<f32>) =
            image.pixels.par_iter().map(|&p| axes(p, matrix)).unzip();
        rayon::join(
            || gaussian_blur(&u, w, h, sigma),
            || gaussian_blur(&v, w, h, sigma),
        )
    };
    image
        .pixels
        .par_iter()
        .zip(blur_u)
        .zip(blur_v)
        .map(|((&p, u), v)| {
            let (a, b) = axes(p, matrix);
            (a - u).powi(2) + (b - v).powi(2)
        })
        .collect()
}

fn axes(pixel: [f32; 3], matrix: &[[f32; 3]; 3]) -> (f32, f32) {
    // CIE's linear toe also defines finite chroma for negative out-of-gamut XYZ.
    let f = crate::color::mat3_mul_vec3(matrix, pixel).map(|value| {
        if value > 216.0 / 24389.0 {
            value.cbrt()
        } else {
            (value * (24389.0 / 27.0) + 16.0) / 116.0
        }
    });
    (500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2]))
}

pub(super) fn neighborhood_max(edge: &[f32], w: usize, h: usize, i: usize) -> f32 {
    let (x, y) = (i % w, i / w);
    let mut maximum = 0.0_f32;
    for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for column in x.saturating_sub(1)..=(x + 1).min(w - 1) {
            maximum = maximum.max(edge[row * w + column]);
        }
    }
    maximum
}

#[cfg(test)]
#[path = "defringe_edges_tests.rs"]
mod tests;
