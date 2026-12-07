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

use redlnx_common::TransformSettings;

use super::autofit::FitRect;
use super::transform::{
    Mat3, build_homography, crop_to_fill_rect, invert3, is_identity_homography,
};
use crate::operators::orientation;

pub struct ProjectedGrid {
    pub weights: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn project_grid(
    mut weights: Vec<u8>,
    mut width: u32,
    mut height: u32,
    settings: &TransformSettings,
) -> Option<ProjectedGrid> {
    if width == 0 || height == 0 || weights.len() != width as usize * height as usize {
        return None;
    }
    if settings.flip_horizontal {
        orientation::apply_to_grid(&mut weights, &mut width, &mut height, 2);
    }
    if settings.flip_vertical {
        orientation::apply_to_grid(&mut weights, &mut width, &mut height, 4);
    }
    let mut projected = ProjectedGrid {
        weights,
        width,
        height,
    };
    if !is_identity_homography(settings) {
        let inverse = invert3(&build_homography(settings))?;
        let fit = if settings.crop.enabled || !settings.crop.constrain_to_image {
            None
        } else {
            crop_to_fill_rect(width as usize, height as usize, &inverse, settings)
        };
        projected = warp_grid(projected, &inverse, fit);
    }
    if settings.crop.enabled {
        let constrained = TransformSettings {
            crop: super::transform::constrained_crop(width, height, settings),
            ..*settings
        };
        projected = crop_grid(projected, &constrained);
    }
    Some(projected)
}

fn warp_grid(grid: ProjectedGrid, inverse: &Mat3, fit: Option<FitRect>) -> ProjectedGrid {
    let (width, height) = (grid.width as usize, grid.height as usize);
    let cx = (width as f32 - 1.0) * 0.5;
    let cy = (height as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let fit = fit.unwrap_or(FitRect {
        x0: 0,
        y0: 0,
        x1: width,
        y1: height,
    });
    let mut weights = Vec::with_capacity(fit.width() * fit.height());
    for y in fit.y0..fit.y1 {
        for x in fit.x0..fit.x1 {
            let dx = (x as f32 - cx) / half;
            let dy = (y as f32 - cy) / half;
            let denominator = inverse[2][0] * dx + inverse[2][1] * dy + inverse[2][2];
            if denominator.abs() < 1e-12 {
                weights.push(0);
                continue;
            }
            let source_x =
                ((inverse[0][0] * dx + inverse[0][1] * dy + inverse[0][2]) / denominator) * half
                    + cx;
            let source_y =
                ((inverse[1][0] * dx + inverse[1][1] * dy + inverse[1][2]) / denominator) * half
                    + cy;
            weights.push(sample_bilinear(
                &grid.weights,
                width,
                height,
                source_x,
                source_y,
            ));
        }
    }
    ProjectedGrid {
        weights,
        width: fit.width() as u32,
        height: fit.height() as u32,
    }
}

fn sample_bilinear(weights: &[u8], width: usize, height: usize, x: f32, y: f32) -> u8 {
    if x < 0.0 || y < 0.0 || x > width as f32 - 1.0 || y > height as f32 - 1.0 {
        return 0;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let top = weights[y0 * width + x0] as f32 * (1.0 - tx) + weights[y0 * width + x1] as f32 * tx;
    let bottom =
        weights[y1 * width + x0] as f32 * (1.0 - tx) + weights[y1 * width + x1] as f32 * tx;
    (top * (1.0 - ty) + bottom * ty).round() as u8
}

fn crop_grid(grid: ProjectedGrid, settings: &TransformSettings) -> ProjectedGrid {
    let crop = settings.crop;
    let (width, height) = (grid.width as usize, grid.height as usize);
    let x0 = (crop.left.clamp(0.0, 1.0) * width as f32).round() as usize;
    let y0 = (crop.top.clamp(0.0, 1.0) * height as f32).round() as usize;
    let x1 = (crop.right.clamp(0.0, 1.0) * width as f32).round() as usize;
    let y1 = (crop.bottom.clamp(0.0, 1.0) * height as f32).round() as usize;
    let new_width = x1.saturating_sub(x0);
    let new_height = y1.saturating_sub(y0);
    if new_width == 0
        || new_height == 0
        || (new_width == width && new_height == height)
        || x1 > width
        || y1 > height
    {
        return grid;
    }
    let mut weights = Vec::with_capacity(new_width * new_height);
    for y in y0..y1 {
        let start = y * width + x0;
        weights.extend_from_slice(&grid.weights[start..start + new_width]);
    }
    ProjectedGrid {
        weights,
        width: new_width as u32,
        height: new_height as u32,
    }
}
